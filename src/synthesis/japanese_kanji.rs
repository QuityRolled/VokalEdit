use crate::synthesis::voice::{Result, VoiceError};
use std::{collections::HashMap, fs, path::Path};

const BOUNDARY_MARKER: &str = "#";
const START_END_ID: u32 = 0;
const KEY_DELIMITER: char = ',';
const UNSEEN_BIGRAM_LOG_PROB: f64 = -27.631021115928547; // (1e-12_f64).ln()
const MIN_PROB: f64 = 1.0e-30;
const MAX_JSM_FILE_BYTES: usize = 32 * 1024 * 1024;

/// Binary joint-sequence model for Japanese kanji-to-kana conversion (`japanese-kanji-jsm.data`).
pub(crate) struct KanjiJsm {
    max_token_chars: usize,
    emissions: HashMap<Box<str>, Box<[(Box<str>, Option<u32>)]>>,
    transitions: Vec<Box<[(u32, f64)]>>,
    fallback_ids: HashMap<Box<str>, u32>,
}

struct DpState<'a> {
    token_id: Option<u32>,
    log_prob: f64,
    prev_layer: usize,
    prev_idx: usize,
    reading: &'a str,
}

impl KanjiJsm {
    /// Loads and parses a binary joint-sequence model from `path`.
    pub(crate) fn load(path: &Path) -> Result<Self> {
        let bytes = fs::read(path).map_err(|error| {
            VoiceError::new(format!("无法读取汉字发音模型 {}：{error}", path.display()))
        })?;
        Self::parse(&bytes)
    }

    /// Parses an uncompressed binary joint-sequence table into emission and bigram tables.
    pub(crate) fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.is_empty() || bytes.len() > MAX_JSM_FILE_BYTES {
            return Err(VoiceError::new("汉字发音模型文件大小无效"));
        }
        let mut cursor = 0usize;
        let _allow_unknown = read_u8(bytes, &mut cursor)? != 0;
        let _reverse = read_u8(bytes, &mut cursor)? != 0;
        let max_token_chars = (read_u32(bytes, &mut cursor)? as usize).max(1);
        let _max_target_parts = read_u32(bytes, &mut cursor)?;
        let emission_items = u64::from(read_u32(bytes, &mut cursor)?);
        let transition_items = u64::from(read_u32(bytes, &mut cursor)?);

        let raw_emissions = read_table(bytes, &mut cursor, emission_items)?;
        let raw_transitions = read_table(bytes, &mut cursor, transition_items)?;
        if cursor != bytes.len() {
            return Err(VoiceError::new("汉字发音模型尾部存在未解析数据"));
        }

        let mut token_ids = HashMap::with_capacity(raw_transitions.len() * 2 + 1);
        token_ids.insert(BOUNDARY_MARKER.to_owned(), START_END_ID);
        let mut temp_rows: Vec<Vec<(u32, f64)>> = vec![Vec::new()];

        for (prev_key, targets) in raw_transitions {
            let prev_id = intern_token(&mut token_ids, &mut temp_rows, prev_key);
            let mut row = Vec::with_capacity(targets.len());
            for (next_key, prob) in targets {
                let next_id = intern_token(&mut token_ids, &mut temp_rows, next_key);
                row.push((next_id, prob_to_log(prob)));
            }
            row.sort_unstable_by_key(|&(id, _)| id);
            temp_rows[prev_id as usize] = row;
        }

        let transitions = temp_rows.into_iter().map(Vec::into_boxed_slice).collect();
        let fallback_ids = token_ids
            .iter()
            .filter_map(|(key, &id)| {
                key.strip_suffix(",#")
                    .map(|prefix| (prefix.to_owned().into_boxed_str(), id))
            })
            .collect();

        let mut emissions = HashMap::with_capacity(raw_emissions.len());
        for (source, candidates) in raw_emissions {
            let mut mapped = Vec::with_capacity(candidates.len());
            for (reading, _) in candidates {
                let pair_key = format!("{source}{KEY_DELIMITER}{reading}");
                let token_id = token_ids.get(&pair_key).copied();
                let normalized = reading.replace('_', "").into_boxed_str();
                mapped.push((normalized, token_id));
            }
            emissions.insert(source.into_boxed_str(), mapped.into_boxed_slice());
        }

        Ok(Self {
            max_token_chars,
            emissions,
            transitions,
            fallback_ids,
        })
    }

    /// Converts a token containing Japanese kanji (and optional inline kana) into kana via Viterbi decoding.
    pub(crate) fn transliterate(&self, text: &str) -> Option<String> {
        let mut char_bounds: Vec<usize> = text.char_indices().map(|(idx, _)| idx).collect();
        let len = char_bounds.len();
        if len == 0 {
            return None;
        }
        char_bounds.push(text.len());

        let mut layers: Vec<Vec<DpState<'_>>> = Vec::with_capacity(len + 1);
        layers.resize_with(len + 1, Vec::new);
        layers[0].push(DpState {
            token_id: Some(START_END_ID),
            log_prob: 0.0,
            prev_layer: 0,
            prev_idx: 0,
            reading: "",
        });
        let mut state_slots: Vec<HashMap<Option<u32>, usize>> = vec![HashMap::new(); len + 1];

        for i in 0..len {
            if layers[i].is_empty() {
                continue;
            }
            let max_span = self.max_token_chars.min(len - i);
            let mut matched = false;
            for span in 1..=max_span {
                let sub = &text[char_bounds[i]..char_bounds[i + span]];
                let Some(candidates) = self.emissions.get(sub) else {
                    continue;
                };
                matched = true;
                for (reading, next_id) in candidates {
                    self.relax_transition(&mut layers, &mut state_slots, i, i + span, *next_id, reading);
                }
            }
            if !matched {
                let ch_slice = &text[char_bounds[i]..char_bounds[i + 1]];
                let next_id = self.fallback_ids.get(ch_slice).copied();
                self.relax_transition(&mut layers, &mut state_slots, i, i + 1, next_id, ch_slice);
            }
        }

        let (mut layer, mut idx) = (len, self.best_final_index(&layers[len])?);
        let mut pieces: Vec<&str> = Vec::with_capacity(len);
        while layer > 0 {
            let state = &layers[layer][idx];
            if !state.reading.is_empty() {
                pieces.push(state.reading);
            }
            layer = state.prev_layer;
            idx = state.prev_idx;
        }
        pieces.reverse();
        Some(pieces.concat())
    }

    fn relax_transition<'a>(
        &self,
        layers: &mut [Vec<DpState<'a>>],
        state_slots: &mut [HashMap<Option<u32>, usize>],
        from_layer: usize,
        to_layer: usize,
        next_id: Option<u32>,
        reading: &'a str,
    ) {
        let mut best = (f64::NEG_INFINITY, 0usize);
        for (prev_idx, prev_state) in layers[from_layer].iter().enumerate() {
            let score =
                prev_state.log_prob + self.transition_log_prob(prev_state.token_id, next_id);
            if score > best.0 {
                best = (score, prev_idx);
            }
        }
        if !best.0.is_finite() {
            return;
        }
        if let Some(&slot) = state_slots[to_layer].get(&next_id) {
            if best.0 > layers[to_layer][slot].log_prob {
                layers[to_layer][slot] = DpState {
                    token_id: next_id,
                    log_prob: best.0,
                    prev_layer: from_layer,
                    prev_idx: best.1,
                    reading,
                };
            }
        } else {
            let slot = layers[to_layer].len();
            layers[to_layer].push(DpState {
                token_id: next_id,
                log_prob: best.0,
                prev_layer: from_layer,
                prev_idx: best.1,
                reading,
            });
            state_slots[to_layer].insert(next_id, slot);
        }
    }

    fn best_final_index(&self, final_layer: &[DpState<'_>]) -> Option<usize> {
        let mut best: Option<(usize, f64)> = None;
        for (idx, state) in final_layer.iter().enumerate() {
            let total =
                state.log_prob + self.transition_log_prob(state.token_id, Some(START_END_ID));
            if best.is_none_or(|(_, best_score)| total > best_score) {
                best = Some((idx, total));
            }
        }
        best.map(|(idx, _)| idx)
    }

    fn transition_log_prob(&self, prev_id: Option<u32>, next_id: Option<u32>) -> f64 {
        let (Some(prev), Some(next)) = (prev_id, next_id) else {
            return UNSEEN_BIGRAM_LOG_PROB;
        };
        let row = &self.transitions[prev as usize];
        match row.binary_search_by_key(&next, |&(target, _)| target) {
            Ok(pos) => row[pos].1,
            Err(_) => UNSEEN_BIGRAM_LOG_PROB,
        }
    }
}

fn prob_to_log(prob: f32) -> f64 {
    f64::from(prob).max(MIN_PROB).ln()
}

fn intern_token(
    token_ids: &mut HashMap<String, u32>,
    rows: &mut Vec<Vec<(u32, f64)>>,
    key: String,
) -> u32 {
    if let Some(&id) = token_ids.get(&key) {
        return id;
    }
    let id = rows.len() as u32;
    rows.push(Vec::new());
    token_ids.insert(key, id);
    id
}

fn read_table(
    bytes: &[u8],
    cursor: &mut usize,
    total_items: u64,
) -> Result<Vec<(String, Vec<(String, f32)>)>> {
    let mut entries = Vec::new();
    let mut seen = 0u64;
    while seen < total_items {
        let key = read_cstr(bytes, cursor)?;
        let count = usize::from(read_u16(bytes, cursor)?);
        let mut values = Vec::with_capacity(count);
        for _ in 0..count {
            let target = read_cstr(bytes, cursor)?;
            let prob = read_f32(bytes, cursor)?;
            values.push((target, prob));
        }
        seen = seen.saturating_add(1 + count as u64);
        entries.push((key, values));
    }
    if seen != total_items {
        return Err(VoiceError::new("汉字发音模型条目计数不匹配"));
    }
    Ok(entries)
}

fn read_u8(bytes: &[u8], cursor: &mut usize) -> Result<u8> {
    let value = *bytes
        .get(*cursor)
        .ok_or_else(|| VoiceError::new("汉字发音模型文件意外结束"))?;
    *cursor += 1;
    Ok(value)
}

fn read_u16(bytes: &[u8], cursor: &mut usize) -> Result<u16> {
    let slice = bytes
        .get(*cursor..*cursor + 2)
        .ok_or_else(|| VoiceError::new("汉字发音模型文件意外结束"))?;
    *cursor += 2;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], cursor: &mut usize) -> Result<u32> {
    let slice = bytes
        .get(*cursor..*cursor + 4)
        .ok_or_else(|| VoiceError::new("汉字发音模型文件意外结束"))?;
    *cursor += 4;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_f32(bytes: &[u8], cursor: &mut usize) -> Result<f32> {
    let slice = bytes
        .get(*cursor..*cursor + 4)
        .ok_or_else(|| VoiceError::new("汉字发音模型文件意外结束"))?;
    *cursor += 4;
    let value = f32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
    if !value.is_finite() {
        return Err(VoiceError::new("汉字发音模型存在非法概率值"));
    }
    Ok(value)
}

fn read_cstr(bytes: &[u8], cursor: &mut usize) -> Result<String> {
    let rel_end = bytes[*cursor..]
        .iter()
        .position(|&b| b == 0)
        .ok_or_else(|| VoiceError::new("汉字发音模型字符串缺少终止符"))?;
    let text = std::str::from_utf8(&bytes[*cursor..*cursor + rel_end])
        .map_err(|_| VoiceError::new("汉字发音模型包含非 UTF-8 字符串"))?;
    *cursor += rel_end + 1;
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_jsm(
        max_token_chars: u32,
        emissions: &[(&str, &[(&str, f32)])],
        transitions: &[(&str, &[(&str, f32)])],
    ) -> Vec<u8> {
        let mut buf = vec![0u8, 0u8];
        buf.extend_from_slice(&max_token_chars.to_le_bytes());
        buf.extend_from_slice(&3u32.to_le_bytes());
        let n1: u32 = emissions.iter().map(|(_, v)| 1 + v.len() as u32).sum();
        let n2: u32 = transitions.iter().map(|(_, v)| 1 + v.len() as u32).sum();
        buf.extend_from_slice(&n1.to_le_bytes());
        buf.extend_from_slice(&n2.to_le_bytes());
        for &(key, vals) in emissions.iter().chain(transitions.iter()) {
            buf.extend_from_slice(key.as_bytes());
            buf.push(0);
            buf.extend_from_slice(&(vals.len() as u16).to_le_bytes());
            for &(target, prob) in vals {
                buf.extend_from_slice(target.as_bytes());
                buf.push(0);
                buf.extend_from_slice(&prob.to_le_bytes());
            }
        }
        buf
    }

    #[test]
    fn viterbi_prefers_high_prob_path_over_unseen_bigram_default() {
        let data = encode_jsm(
            1,
            &[
                ("今", &[("い_ま", 0.5), ("き_ょ_う", 0.4)]),
                ("日", &[("ひ", 0.5), ("", 0.5), ("に_ち", 0.5)]),
            ],
            &[
                ("#", &[("今,き_ょ_う", 0.2), ("今,い_ま", 0.9)]),
                ("今,き_ょ_う", &[("日,", 0.8)]),
                ("日,", &[("#", 0.9)]),
            ],
        );
        let model = KanjiJsm::parse(&data).unwrap();
        assert_eq!(model.transliterate("今日").as_deref(), Some("きょう"));
    }

    #[test]
    fn viterbi_handles_unknown_passthrough_and_multi_char_tokens() {
        let data = encode_jsm(
            2,
            &[
                ("大", &[("お_お", 0.5)]),
                ("人", &[("ひ_と", 0.5)]),
                ("大人", &[("お_と_な", 0.9)]),
                ("で", &[("で", 0.9)]),
            ],
            &[
                ("#", &[("大人,お_と_な", 0.6), ("大,お_お", 0.4)]),
                ("大人,お_と_な", &[("で,で", 0.7)]),
                ("で,で", &[("#", 0.8)]),
            ],
        );
        let model = KanjiJsm::parse(&data).unwrap();
        assert_eq!(model.transliterate("大人で").as_deref(), Some("おとなで"));
        assert_eq!(model.transliterate("大彁で").as_deref(), Some("おお彁で"));
    }

    #[test]
    fn optional_fixture_parses_and_converts_common_kanji() {
        let Some(dir) = std::env::var_os("RYNTHV_CLF_DATA2").map(std::path::PathBuf::from) else {
            return;
        };
        let path = dir.join("japanese-kanji-jsm.data");
        if !path.is_file() {
            return;
        }
        let model = KanjiJsm::load(&path).unwrap();
        assert_eq!(model.transliterate("未来").as_deref(), Some("みらい"));
        assert_eq!(model.transliterate("紫陽花").as_deref(), Some("あじさい"));
        assert_eq!(model.transliterate("捨てて").as_deref(), Some("すてて"));
        assert_eq!(model.transliterate("恋をして").as_deref(), Some("こいをして"));
    }
}
