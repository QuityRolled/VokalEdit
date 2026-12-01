use super::Editor;
use crate::{
    model::{EntityId, Note, QUARTER, TimeAxis},
    synthesis::{
        inference::{ModelRuntime, Sequence, ops::attention_relative::AttentionOptions},
        voice::{PreparedModule, PreparedTree},
    },
};
use std::{collections::BTreeSet, fs, path::PathBuf, sync::OnceLock};

/// Controls how readily `Ornament Selected Notes` splits prefixes and suffixes.
#[derive(Clone, Copy, Debug)]
pub struct OrnamentOptions {
    pub attack_tendency: f32,
    pub release_tendency: f32,
}

impl Default for OrnamentOptions {
    fn default() -> Self {
        Self {
            attack_tendency: 80.0,
            release_tendency: 80.0,
        }
    }
}

struct OrnamentModel {
    tree: PreparedTree,
    normalizer: usize,
    encoder: usize,
    bigru: usize,
    decoder: usize,
    attention: usize,
    head: usize,
}

static ORNAMENT_MODEL: OnceLock<Option<OrnamentModel>> = OnceLock::new();

impl OrnamentModel {
    fn get() -> Option<&'static Self> {
        ORNAMENT_MODEL
            .get_or_init(|| Self::load_default().ok())
            .as_ref()
    }

    fn load_default() -> Result<Self, String> {
        let path = locate_ornamentation_dnni()?;
        let bytes = fs::read(&path).map_err(|e| format!("无法读取 {}: {e}", path.display()))?;
        let tree =
            PreparedTree::prepare_embedded(&bytes).map_err(|e| format!("解析 ornamentation.dnni 失败: {e}"))?;
        let root_children = &tree.node(tree.root_index()).map_err(|e| e.to_string())?.children;
        if root_children.len() < 6 {
            return Err("ornamentation.dnni 根节点结构不完整".into());
        }
        let normalizer = unwrap_child(&tree, root_children[0], |m| {
            matches!(m, PreparedModule::StandardNormalizer(_))
        })?;
        let attention = unwrap_child(&tree, root_children[4], |m| {
            matches!(m, PreparedModule::RelativeAttention(_))
        })?;
        Ok(Self {
            normalizer,
            encoder: root_children[1],
            bigru: root_children[2],
            decoder: root_children[3],
            attention,
            head: root_children[5],
            tree,
        })
    }

    fn predict(&self, features: &[f32]) -> Result<Vec<[f32; 2]>, String> {
        let frames = features.len() / 4;
        if frames == 0 {
            return Ok(Vec::new());
        }
        let norm = self
            .tree
            .standard_normalizer(self.normalizer)
            .map_err(|e| e.to_string())?;
        let mut normalized = vec![0.0_f32; features.len()];
        norm.normalize(features, &mut normalized)
            .map_err(|e| e.to_string())?;
        let seq = Sequence::new(frames, 4, normalized).map_err(|e| e.to_string())?;
        let mut runtime = ModelRuntime::new(&self.tree);
        let h1 = runtime.execute(self.encoder, &seq, true).map_err(|e| e.to_string())?;
        let h2 = runtime.execute(self.bigru, &h1, true).map_err(|e| e.to_string())?;
        let h3 = runtime.execute(self.decoder, &h2, true).map_err(|e| e.to_string())?;
        let attn = match &self.tree.node(self.attention).map_err(|e| e.to_string())?.module {
            PreparedModule::RelativeAttention(op) => op,
            _ => return Err("ornamentation.dnni 注意力模块类型无效".into()),
        };
        let channels = h3.channels;
        // Try standard multi-head splits dividing `channels` (preferring 4 heads matching key/value_channels in cmpg1).
        let attn_out = [8, 4, 2, 1]
            .into_iter()
            .filter(|&heads| channels.is_multiple_of(heads))
            .find_map(|heads| {
                let kc = channels / heads;
                attn.execute(&h3.values, &h3.values, &h3.values, heads, kc, kc, AttentionOptions::default())
                    .ok()
            })
            .map(|values| {
                let mut combined = values;
                for (dst, src) in combined.iter_mut().zip(h3.values.iter()) {
                    *dst += *src;
                }
                combined
            })
            .unwrap_or_else(|| h3.values.clone());
        let h4 = Sequence::new(frames, channels, attn_out).map_err(|e| e.to_string())?;
        let out = runtime.execute(self.head, &h4, true).map_err(|e| e.to_string())?;
        Ok(out
            .values
            .chunks_exact(2)
            .map(|pair| [pair[0], pair[1]])
            .collect())
    }
}

fn unwrap_child(
    tree: &PreparedTree,
    index: usize,
    matches_fn: impl Fn(&PreparedModule) -> bool,
) -> Result<usize, String> {
    let mut current = index;
    for _ in 0..8 {
        let node = tree.node(current).map_err(|e| e.to_string())?;
        if matches_fn(&node.module) {
            return Ok(current);
        }
        let Some(&next) = node.children.first() else {
            break;
        };
        current = next;
    }
    Err("ornamentation.dnni 子模块结构不支持".into())
}

fn locate_ornamentation_dnni() -> Result<PathBuf, String> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        dirs.push(parent.to_path_buf());
        if let Some(grand) = parent.parent() {
            dirs.push(grand.to_path_buf());
        }
    }
    dirs.push(PathBuf::from(r"C:\Program Files\Synthesizer V Studio 2 Pro"));
    dirs.push(PathBuf::from(r"C:\Program Files\Synthesizer V Studio Pro"));
    for dir in dirs {
        let path = dir.join("ornamentation.dnni");
        if path.is_file() {
            return Ok(path);
        }
    }
    Err("未找到 ornamentation.dnni 模型文件".into())
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

impl Editor {
    /// Splits melodic ornamentation prefixes/suffixes on selected vocal notes using `ornamentation.dnni` when present.
    pub fn ornament_selected_notes(&mut self, options: OrnamentOptions) -> Result<usize, String> {
        let Some(reference) = self.active_ref().cloned() else {
            return Ok(0);
        };
        let Some(group) = self.group() else {
            return Ok(0);
        };
        let time = self.project.time.clone();
        let mut ordered: Vec<(usize, Note)> = group
            .notes
            .iter()
            .enumerate()
            .filter(|(_, n)| reference.note_range(n).is_some())
            .map(|(idx, n)| (idx, n.clone()))
            .collect();
        ordered.sort_by_key(|(_, n)| (n.onset, n.id));
        if ordered.is_empty() {
            return Ok(0);
        }

        let scores = compute_scores(&ordered, &time, reference.blick_offset);
        let attack_scale = (options.attack_tendency / 100.0).clamp(0.25, 2.0);
        let release_scale = (options.release_tendency / 100.0).clamp(0.25, 2.0);
        let min_unit = QUARTER / 8; // 1/32 beat minimum ornament note
        let min_split_total = QUARTER / 2;

        let mut split_actions = Vec::new();
        for (pos, (_, note)) in ordered.iter().enumerate() {
            if !self.selected.contains(&note.id) || note.muted() || note.duration < min_split_total {
                continue;
            }
            let prev = pos.checked_sub(1).map(|i| &ordered[i].1);
            let next = ordered.get(pos + 1).map(|(_, n)| n);
            let [left_logit, right_logit] = scores[pos];
            let do_left = prev.is_some_and(|p| p.pitch != note.pitch)
                && sigmoid(left_logit) * attack_scale >= 0.56;
            let do_right = next.is_some_and(|n| n.pitch != note.pitch)
                && sigmoid(right_logit) * release_scale >= 0.56;

            let left_dur = if do_left {
                ((note.duration / 5) / min_unit).max(1) * min_unit
            } else {
                0
            }
            .min(QUARTER / 2);
            let right_dur = if do_right {
                ((note.duration / 5) / min_unit).max(1) * min_unit
            } else {
                0
            }
            .min(QUARTER / 2);

            let body_dur = note.duration - left_dur - right_dur;
            if body_dur < QUARTER / 4 || (left_dur == 0 && right_dur == 0) {
                continue;
            }
            split_actions.push((pos, left_dur, right_dur, body_dur));
        }
        if split_actions.is_empty() {
            return Ok(0);
        }

        let mut next_notes = group.notes.clone();
        let mut new_selection: BTreeSet<EntityId> = self.selected.clone();
        let mut splits_created = 0;

        for (pos, left_dur, right_dur, body_dur) in split_actions {
            let (orig_idx, orig_note) = &ordered[pos];
            let prev_pitch = pos.checked_sub(1).map(|i| ordered[i].1.pitch);
            let next_pitch = ordered.get(pos + 1).map(|(_, n)| n.pitch);

            let body_onset = orig_note.onset + left_dur;
            // Replace original note in place as main body, keeping lyrics when no left ornament is carved.
            {
                let body = &mut next_notes[*orig_idx];
                body.onset = body_onset;
                body.duration = body_dur;
                if left_dur > 0 {
                    // Main body carries the sustained slur after the attack ornament prefix.
                    body.lyrics = "-".into();
                    body.phonemes.clear();
                    body.attributes.remove("phonemes");
                    body.extra.remove("rynthvLegacyPhonemes");
                }
            }
            if left_dur > 0 {
                let mut prefix = orig_note.clone();
                prefix.renew_identity();
                prefix.duration = left_dur;
                prefix.pitch = approach_pitch(orig_note.pitch, prev_pitch);
                prefix.phonemes.clear();
                prefix.attributes.remove("phonemes");
                prefix.extra.remove("rynthvLegacyPhonemes");
                new_selection.insert(prefix.id);
                next_notes.push(prefix);
                splits_created += 1;
            }
            if right_dur > 0 {
                let mut suffix = orig_note.clone();
                suffix.renew_identity();
                suffix.onset = body_onset + body_dur;
                suffix.duration = right_dur;
                suffix.pitch = approach_pitch(orig_note.pitch, next_pitch);
                suffix.lyrics = "-".into();
                suffix.phonemes.clear();
                suffix.attributes.remove("phonemes");
                suffix.extra.remove("rynthvLegacyPhonemes");
                new_selection.insert(suffix.id);
                next_notes.push(suffix);
                splits_created += 1;
            }
        }

        self.begin("装饰所选音符");
        if let Some(group) = self.group_mut() {
            group.notes = next_notes;
        }
        self.selected = new_selection;
        self.finish();
        Ok(splits_created)
    }
}

fn compute_scores(ordered: &[(usize, Note)], time: &TimeAxis, offset: i64) -> Vec<[f32; 2]> {
    let mut features = Vec::with_capacity(ordered.len() * 4);
    for (index, (_, note)) in ordered.iter().enumerate() {
        let start_s = time.seconds_at(offset + note.onset);
        let end_s = time.seconds_at(offset + note.onset + note.duration);
        let dur_s = (end_s - start_s).max(0.005) as f32;
        let prev = index.checked_sub(1).map(|i| &ordered[i].1);
        let next = ordered.get(index + 1).map(|(_, n)| n);
        let pitch_delta = prev.map_or(0.0, |p| (note.pitch - p.pitch) as f32);
        let gap_before = prev.is_some_and(|p| note.onset > p.onset.saturating_add(p.duration) + QUARTER / 16);
        let gap_after = next.is_some_and(|n| n.onset > note.onset.saturating_add(note.duration) + QUARTER / 16);
        features.extend_from_slice(&[
            pitch_delta,
            dur_s.ln(),
            if gap_before { 1.0 } else { 0.0 },
            if gap_after { 1.0 } else { 0.0 },
        ]);
    }
    if let Some(model) = OrnamentModel::get()
        && let Ok(logits) = model.predict(&features)
        && logits.len() == ordered.len()
    {
        return logits;
    }
    ordered
        .iter()
        .enumerate()
        .map(|(index, (_, note))| {
            let prev = index.checked_sub(1).map(|i| &ordered[i].1);
            let next = ordered.get(index + 1).map(|(_, n)| n);
            let left = prev
                .filter(|p| (note.pitch - p.pitch).abs() >= 2 && note.duration >= QUARTER)
                .map_or(-2.0, |_| 0.55);
            let right = next
                .filter(|n| (n.pitch - note.pitch).abs() >= 2 && note.duration >= QUARTER)
                .map_or(-2.0, |_| 0.55);
            [left, right]
        })
        .collect()
}

fn approach_pitch(base: i32, neighbor: Option<i32>) -> i32 {
    let Some(target) = neighbor else {
        return base;
    };
    let diff = target - base;
    let step = if diff.abs() <= 2 {
        diff
    } else {
        diff.signum() * 2
    };
    (base + step).clamp(0, 127)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Project;

    #[test]
    fn ornamentation_dnni_loads_if_installed_and_splits_selected_notes() {
        let mut project = Project::default();
        let group = &mut project.tracks[0].main_group;
        let n1 = Note::new(0, QUARTER * 2, 60);
        let n2 = Note::new(QUARTER * 2, QUARTER * 2, 67);
        let n3 = Note::new(QUARTER * 4, QUARTER * 2, 64);
        let ids = BTreeSet::from([n1.id, n2.id, n3.id]);
        group.notes = vec![n1, n2, n3];

        let mut editor = Editor::new(project);
        editor.selected = ids;
        let splits = editor
            .ornament_selected_notes(OrnamentOptions {
                attack_tendency: 150.0,
                release_tendency: 150.0,
            })
            .expect("ornamentation succeeds");
        assert!(splits > 0, "aggressive ornament tendency should split eligible notes");
        assert!(editor.notes().len() > 3);
        assert!(editor.notes().iter().any(|n| n.lyrics == "-"));
    }
}
