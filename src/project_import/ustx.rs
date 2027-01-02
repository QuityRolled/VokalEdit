//! OpenUtau `.ustx` YAML reader.
//!
//! OpenUtau writes YAML with YamlDotNet's underscored naming and, by default,
//! block sequences aligned with their parent key (`voice_parts:\n- name: ...`).
//! Older files and hand-written files may indent those dashes by two spaces.
//! This reader accepts both forms, parses the USTX fields we need, and reports
//! malformed or unsupported files instead of silently returning an empty project.

use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

const MAX_USTX_MINOR: u64 = 10;

#[derive(Clone, Debug)]
struct Line {
    indent: usize,
    text: String,
    number: usize,
}

fn error(bg: &str, en: &str) -> String {
    format!("{bg} / {en}")
}

fn invalid(detail: &str) -> String {
    error(
        &format!("OpenUtau projesi okunamadı: {detail}"),
        &format!("Could not read OpenUtau project: {detail}"),
    )
}

fn strip_comment(line: &str) -> &str {
    let mut quote = None;
    let mut escaped = false;
    let mut previous_space = true;
    for (index, ch) in line.char_indices() {
        if let Some(q) = quote {
            if q == '"' && escaped {
                escaped = false;
                continue;
            }
            if q == '"' && ch == '\\' {
                escaped = true;
                continue;
            }
            if ch == q {
                if q == '\'' && line[index + ch.len_utf8()..].starts_with('\'') {
                    continue;
                }
                quote = None;
            }
            previous_space = false;
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '#' if previous_space => return &line[..index],
            _ => {}
        }
        previous_space = ch.is_whitespace();
    }
    line
}

fn yaml_lines(text: &str) -> Result<Vec<Line>, String> {
    let mut lines = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let number = index + 1;
        let raw = raw.trim_end_matches('\r');
        if raw.contains('\t') && raw[..raw.len() - raw.trim_start().len()].contains('\t') {
            return Err(format!("sekme karakteri girinti olarak kullanılamaz (satır {number})"));
        }
        let without_comment = strip_comment(raw).trim_end();
        if without_comment.trim().is_empty() {
            continue;
        }
        let indent = without_comment.len() - without_comment.trim_start_matches(' ').len();
        let text = without_comment[indent..].trim_end().to_string();
        if indent == 0 && (text == "---" || text == "...") {
            continue;
        }
        lines.push(Line { indent, text, number });
    }
    Ok(lines)
}

fn is_sequence(text: &str) -> bool {
    text == "-" || text.starts_with("- ")
}

fn split_mapping(text: &str) -> Option<(String, String)> {
    let mut quote = None;
    let mut escaped = false;
    let mut depth = 0usize;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for (slot, &(index, ch)) in chars.iter().enumerate() {
        if let Some(q) = quote {
            if q == '"' && escaped {
                escaped = false;
            } else if q == '"' && ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '[' | '{' | '(' => depth += 1,
            ']' | '}' | ')' => depth = depth.saturating_sub(1),
            ':' if depth == 0 => {
                let next = chars.get(slot + 1).map(|(_, c)| *c);
                if next.is_none_or(|c| c.is_whitespace()) {
                    let key = text[..index].trim();
                    if key.is_empty() {
                        return None;
                    }
                    return Some((key.to_string(), text[index + 1..].trim().to_string()));
                }
            }
            _ => {}
        }
    }
    None
}

fn split_flow_items(text: &str) -> Result<Vec<&str>, String> {
    let mut items = Vec::new();
    let mut quote = None;
    let mut escaped = false;
    let mut depth = 0usize;
    let mut start = 0usize;
    for (index, ch) in text.char_indices() {
        if let Some(q) = quote {
            if q == '"' && escaped {
                escaped = false;
            } else if q == '"' && ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '[' | '{' | '(' => depth += 1,
            ']' | '}' | ')' => {
                if depth == 0 {
                    return Err("eşleşmeyen kapanış karakteri".into());
                }
                depth -= 1;
            }
            ',' if depth == 0 => {
                items.push(text[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    if quote.is_some() || depth != 0 {
        return Err("kapanmamış tırnak veya parantez".into());
    }
    let tail = text[start..].trim();
    if !tail.is_empty() {
        items.push(tail);
    }
    Ok(items)
}

fn parse_quoted(text: &str) -> Result<(String, &str), String> {
    let quote = text.chars().next().ok_or("boş tırnaklı değer")?;
    if quote != '\'' && quote != '"' {
        return Err("değer tırnakla başlamıyor".into());
    }
    let mut out = String::new();
    let mut chars = text[quote.len_utf8()..].char_indices().peekable();
    while let Some((index, ch)) = chars.next() {
        if ch == quote {
            if quote == '\'' && chars.peek().is_some_and(|(_, next)| *next == '\'') {
                out.push('\'');
                chars.next();
                continue;
            }
            let consumed = quote.len_utf8() + index + ch.len_utf8();
            return Ok((out, &text[consumed..]));
        }
        if quote == '"' && ch == '\\' {
            let Some((_, escaped)) = chars.next() else {
                return Err("kaçış karakteri eksik".into());
            };
            match escaped {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '0' => out.push('\0'),
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                '/' => out.push('/'),
                'u' | 'U' | 'x' => {
                    let digits = match escaped {
                        'x' => 2,
                        'u' => 4,
                        _ => 8,
                    };
                    let mut hex = String::new();
                    for _ in 0..digits {
                        let Some((_, digit)) = chars.next() else {
                            return Err("Unicode kaçışı eksik".into());
                        };
                        hex.push(digit);
                    }
                    let code = u32::from_str_radix(&hex, 16).map_err(|_| "geçersiz Unicode kaçışı".to_string())?;
                    let Some(value) = char::from_u32(code) else {
                        return Err("geçersiz Unicode değeri".into());
                    };
                    out.push(value);
                }
                other => out.push(other),
            }
            continue;
        }
        out.push(ch);
    }
    Err("kapanmamış tırnak".into())
}

fn parse_key(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.starts_with('\'') || text.starts_with('"') {
        let (key, rest) = parse_quoted(text)?;
        if !rest.trim().is_empty() {
            return Err("anahtar sonrası beklenmeyen metin".into());
        }
        Ok(key)
    } else {
        Ok(text.to_string())
    }
}

fn parse_scalar(text: &str) -> Result<Value, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Value::Null);
    }
    if text.starts_with('\'') || text.starts_with('"') {
        let (value, rest) = parse_quoted(text)?;
        if !rest.trim().is_empty() {
            return Err("tırnaklı değer sonrası beklenmeyen metin".into());
        }
        return Ok(Value::String(value));
    }
    if let Some(inner) = text.strip_prefix('[') {
        let inner = inner.strip_suffix(']').ok_or("kapanmamış akış dizisi")?;
        if inner.trim().is_empty() {
            return Ok(Value::Array(Vec::new()));
        }
        let mut values = Vec::new();
        for item in split_flow_items(inner)? {
            values.push(parse_scalar(item)?);
        }
        return Ok(Value::Array(values));
    }
    if let Some(inner) = text.strip_prefix('{') {
        let inner = inner.strip_suffix('}').ok_or("kapanmamış akış eşlemesi")?;
        if inner.trim().is_empty() {
            return Ok(Value::Object(Map::new()));
        }
        let mut map = Map::new();
        for item in split_flow_items(inner)? {
            let (key, value) = split_mapping(item).ok_or("akış eşlemesinde anahtar ve değer eksik")?;
            map.insert(parse_key(&key)?, parse_scalar(&value)?);
        }
        return Ok(Value::Object(map));
    }
    match text.to_ascii_lowercase().as_str() {
        "null" | "~" => return Ok(Value::Null),
        "true" => return Ok(Value::Bool(true)),
        "false" => return Ok(Value::Bool(false)),
        _ => {}
    }
    if let Ok(value) = text.parse::<i64>() {
        return Ok(json!(value));
    }
    if let Ok(value) = text.parse::<f64>() {
        if value.is_finite() {
            return Ok(json!(value));
        }
    }
    Ok(Value::String(text.to_string()))
}

struct Parser {
    lines: Vec<Line>,
    pos: usize,
}

impl Parser {
    fn parse_document(mut self) -> Result<Value, String> {
        let Some(first) = self.lines.first().cloned() else {
            return Err("belge boş".into());
        };
        let value = self.parse_node(first.indent)?;
        if let Some(line) = self.lines.get(self.pos) {
            return Err(format!("satır {} beklenmeyen girinti içeriyor", line.number));
        }
        Ok(value)
    }

    fn parse_node(&mut self, indent: usize) -> Result<Value, String> {
        let line = self.lines.get(self.pos).ok_or("beklenmeyen belge sonu")?;
        if line.indent != indent {
            return Err(format!("satır {}: beklenmeyen girinti", line.number));
        }
        if is_sequence(&line.text) {
            self.parse_sequence(indent)
        } else {
            self.parse_mapping(indent)
        }
    }

    fn parse_child(&mut self, parent_indent: usize) -> Result<Value, String> {
        let Some(next) = self.lines.get(self.pos) else {
            return Ok(Value::Null);
        };
        if next.indent > parent_indent {
            let indent = next.indent;
            self.parse_node(indent)
        } else if next.indent == parent_indent && is_sequence(&next.text) {
            self.parse_sequence(parent_indent)
        } else {
            Ok(Value::Null)
        }
    }

    fn parse_mapping(&mut self, indent: usize) -> Result<Value, String> {
        let mut map = Map::new();
        while let Some(line) = self.lines.get(self.pos).cloned() {
            if line.indent < indent {
                break;
            }
            if line.indent > indent {
                return Err(format!("satır {}: beklenmeyen girinti", line.number));
            }
            if is_sequence(&line.text) {
                break;
            }
            let (key, value_text) = split_mapping(&line.text)
                .ok_or_else(|| format!("satır {}: 'anahtar: değer' bekleniyordu", line.number))?;
            self.pos += 1;
            let key = parse_key(&key).map_err(|e| format!("satır {}: {e}", line.number))?;
            let value = if value_text.is_empty() {
                self.parse_child(indent)
                    .map_err(|e| format!("satır {}: {e}", line.number))?
            } else {
                parse_scalar(&value_text).map_err(|e| format!("satır {}: {e}", line.number))?
            };
            map.insert(key, value);
        }
        Ok(Value::Object(map))
    }

    fn parse_sequence(&mut self, indent: usize) -> Result<Value, String> {
        let mut values = Vec::new();
        while let Some(line) = self.lines.get(self.pos).cloned() {
            if line.indent != indent || !is_sequence(&line.text) {
                break;
            }
            self.pos += 1;
            let rest = line.text[1..].trim_start();
            if rest.is_empty() {
                let child = self
                    .parse_child(indent)
                    .map_err(|e| format!("satır {}: {e}", line.number))?;
                values.push(child);
            } else if rest.starts_with('{') || rest.starts_with('[') || rest.starts_with('\'') || rest.starts_with('"') {
                values.push(parse_scalar(rest).map_err(|e| format!("satır {}: {e}", line.number))?);
            } else if let Some((key, value_text)) = split_mapping(rest) {
                let map_indent = indent + 2;
                let mut map = Map::new();
                let key = parse_key(&key).map_err(|e| format!("satır {}: {e}", line.number))?;
                let value = if value_text.is_empty() {
                    self.parse_child(map_indent)
                        .map_err(|e| format!("satır {}: {e}", line.number))?
                } else {
                    parse_scalar(&value_text).map_err(|e| format!("satır {}: {e}", line.number))?
                };
                map.insert(key, value);
                if let Some(next) = self.lines.get(self.pos)
                    && next.indent == map_indent
                    && !is_sequence(&next.text)
                {
                    let Value::Object(tail) = self.parse_mapping(map_indent)? else {
                        return Err(format!("satır {}: eşleme bekleniyordu", line.number));
                    };
                    map.extend(tail);
                }
                values.push(Value::Object(map));
            } else {
                values.push(parse_scalar(rest).map_err(|e| format!("satır {}: {e}", line.number))?);
            }
        }
        Ok(Value::Array(values))
    }
}

fn parse_yaml(text: &str) -> Result<Value, String> {
    let lines = yaml_lines(text)?;
    Parser { lines, pos: 0 }.parse_document()
}

fn int(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().filter(|value| value.is_finite()).map(|value| value.round() as i64)),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn float(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64().filter(|value| value.is_finite()),
        Value::String(text) => text.trim().parse::<f64>().ok().filter(|value| value.is_finite()),
        _ => None,
    }
}

fn text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(value) => Some(value.to_string()),
        _ => None,
    }
}

fn ms_at_tick(tick: i64, tempos: &[(i64, f64)], fallback_bpm: f64) -> f64 {
    let target = tick.max(0);
    let mut last_tick = 0i64;
    let mut bpm = fallback_bpm;
    let mut ms = 0.0;
    for &(position, value) in tempos {
        if position > target {
            break;
        }
        if position > last_tick {
            ms += (position - last_tick) as f64 * 60_000.0 / (bpm * 480.0);
            last_tick = position;
        }
        bpm = value;
    }
    ms + (target - last_tick) as f64 * 60_000.0 / (bpm * 480.0)
}

fn tick_at_ms(ms: f64, tempos: &[(i64, f64)], fallback_bpm: f64) -> f64 {
    let mut last_tick = 0i64;
    let mut bpm = fallback_bpm;
    let mut elapsed = 0.0;
    for &(position, value) in tempos {
        if position < last_tick {
            continue;
        }
        let segment = (position - last_tick) as f64 * 60_000.0 / (bpm * 480.0);
        if elapsed + segment >= ms {
            return last_tick as f64 + (ms - elapsed) * bpm * 480.0 / 60_000.0;
        }
        elapsed += segment;
        last_tick = position;
        bpm = value;
    }
    last_tick as f64 + (ms - elapsed) * bpm * 480.0 / 60_000.0
}

fn native_note(key: i32, on: i64, off: i64, lyric: &str) -> Value {
    json!({
        "key": key,
        "tickOn": on.max(0),
        "tickOff": off.max(on + 1),
        "lyric": lyric,
    })
}

fn native_track(name: &str, notes: Vec<Value>, voicebank: Option<String>, pitch: Option<Value>) -> Value {
    let mut track = Map::new();
    track.insert("name".into(), json!(name));
    track.insert("notes".into(), Value::Array(notes));
    track.insert("pitch".into(), pitch.unwrap_or(Value::Null));
    if let Some(voicebank) = voicebank.filter(|value| !value.trim().is_empty()) {
        track.insert("voicebank".into(), json!(voicebank));
    }
    Value::Object(track)
}

fn native_document(name: &str, tracks: Vec<Value>, tempos: Vec<Value>, meters: Vec<Value>) -> Value {
    json!({
        "formatVersion": 1,
        "project": {
            "name": name,
            "measurePrefix": 0,
            "tracks": tracks,
            "tempos": tempos,
            "timeSignatures": meters,
        }
    })
}

struct Lane {
    name: String,
    voicebank: Option<String>,
    notes: Vec<Value>,
    pitch: BTreeMap<i64, f64>,
}

pub(super) fn parse_ustx(bytes: &[u8], path_name: &str) -> Result<Value, String> {
    let raw = std::str::from_utf8(bytes)
        .map_err(|_| invalid("dosya UTF-8 değil (UTF-8 expected)"))?;
    let source = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    if source.trim().is_empty() {
        return Err(error(
            "OpenUtau projesi boş.",
            "OpenUtau project is empty.",
        ));
    }
    let root = parse_yaml(source).map_err(|detail| invalid(&format!("geçersiz YAML: {detail} (invalid YAML)")))?;
    let object = root.as_object().ok_or_else(|| invalid("kök bir YAML eşlemesi değil (root is not a mapping)"))?;

    let version_value = object.get("ustx_version").ok_or_else(|| {
        error(
            "OpenUtau projesi desteklenmiyor: ustx_version alanı yok.",
            "Unsupported OpenUtau project: missing ustx_version.",
        )
    })?;
    let version_text = text(Some(version_value)).unwrap_or_default();
    let mut parts = version_text.trim().split('.');
    let version_valid = match (parts.next(), parts.next(), parts.next()) {
        (Some(major), Some(minor), None) => {
            let major = major.parse::<u64>().ok();
            let minor = minor.parse::<u64>().ok();
            matches!((major, minor), (Some(0), Some(minor)) if minor <= MAX_USTX_MINOR)
        }
        _ => false,
    };
    if !version_valid {
        return Err(error(
            &format!("OpenUtau projesi desteklenmiyor: ustx_version {version_text} (desteklenen en yüksek 0.{MAX_USTX_MINOR})."),
            &format!("Unsupported OpenUtau project: ustx_version {version_text} (highest supported 0.{MAX_USTX_MINOR})."),
        ));
    }

    let name = text(object.get("name"))
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| path_name.to_string());
    let fallback_bpm = float(object.get("bpm")).filter(|value| *value > 0.0).unwrap_or(120.0);
    let fallback_numerator = int(object.get("beat_per_bar")).filter(|value| *value > 0).unwrap_or(4) as u32;
    let fallback_denominator = int(object.get("beat_unit")).filter(|value| *value > 0).unwrap_or(4) as u32;

    let mut tempo_values: Vec<(i64, f64)> = Vec::new();
    if let Some(entries) = object.get("tempos").and_then(Value::as_array) {
        for entry in entries {
            let Some(entry) = entry.as_object() else {
                return Err(invalid("tempos içindeki öğe bir eşleme değil (tempo entry is not a mapping)"));
            };
            let position = int(entry.get("position")).unwrap_or(0).max(0);
            let bpm = float(entry.get("bpm")).filter(|value| *value > 0.0).ok_or_else(|| {
                error("OpenUtau projesi geçersiz: tempo değeri geçersiz.", "Invalid OpenUtau project: invalid tempo bpm.")
            })?;
            tempo_values.push((position, bpm));
        }
    }
    if tempo_values.is_empty() {
        tempo_values.push((0, fallback_bpm));
    }
    tempo_values.sort_by_key(|entry| entry.0);
    tempo_values.dedup_by(|later, earlier| {
        if later.0 == earlier.0 {
            earlier.1 = later.1;
            true
        } else {
            false
        }
    });
    if tempo_values.first().is_none_or(|entry| entry.0 > 0) {
        tempo_values.insert(0, (0, fallback_bpm));
    }
    let tempos: Vec<Value> = tempo_values
        .iter()
        .map(|(position, bpm)| json!({"tickPosition": position, "bpm": bpm}))
        .collect();

    let mut meter_values: Vec<(i32, u32, u32)> = Vec::new();
    if let Some(entries) = object.get("time_signatures").and_then(Value::as_array) {
        for entry in entries {
            let Some(entry) = entry.as_object() else {
                return Err(invalid("time_signatures içindeki öğe bir eşleme değil (time signature entry is not a mapping)"));
            };
            let bar = int(entry.get("bar_position")).unwrap_or(0) as i32;
            let numerator = int(entry.get("beat_per_bar")).filter(|value| *value > 0).unwrap_or(fallback_numerator as i64) as u32;
            let denominator = int(entry.get("beat_unit")).filter(|value| *value > 0).unwrap_or(fallback_denominator as i64) as u32;
            meter_values.push((bar, numerator, denominator));
        }
    }
    if meter_values.is_empty() {
        meter_values.push((0, fallback_numerator, fallback_denominator));
    }
    meter_values.sort_by_key(|entry| entry.0);
    let meters: Vec<Value> = meter_values
        .iter()
        .map(|(bar, numerator, denominator)| json!({
            "measurePosition": bar,
            "numerator": numerator,
            "denominator": denominator,
        }))
        .collect();

    let track_values = object.get("tracks").and_then(Value::as_array).cloned().unwrap_or_default();
    let has_top_parts = object.get("voice_parts").and_then(Value::as_array).is_some();
    let has_nested_parts = track_values.iter().any(|track| track.get("voice_parts").and_then(Value::as_array).is_some());
    if track_values.is_empty() && !has_top_parts && !has_nested_parts {
        return Err(error(
            "OpenUtau projesi geçersiz veya boş: iz (tracks) yok.",
            "Invalid or empty OpenUtau project: no tracks.",
        ));
    }

    let mut lanes: Vec<Lane> = track_values
        .iter()
        .enumerate()
        .map(|(index, track)| Lane {
            name: text(track.get("track_name")).unwrap_or_else(|| format!("Track {}", index + 1)),
            voicebank: text(track.get("singer")).filter(|value| !value.trim().is_empty()),
            notes: Vec::new(),
            pitch: BTreeMap::new(),
        })
        .collect();

    let mut parts: Vec<(usize, Value)> = Vec::new();
    if let Some(entries) = object.get("voice_parts").and_then(Value::as_array) {
        for part in entries {
            parts.push((0, part.clone()));
        }
    }
    for (track_index, track) in track_values.iter().enumerate() {
        if let Some(entries) = track.get("voice_parts").and_then(Value::as_array) {
            for part in entries {
                parts.push((track_index, part.clone()));
            }
        }
    }

    for (default_track, part) in parts {
        let part = part.as_object().ok_or_else(|| invalid("voice_parts içindeki parça bir eşleme değil (part is not a mapping)"))?;
        let track_no = int(part.get("track_no")).map(|value| value.max(0) as usize).unwrap_or(default_track);
        while lanes.len() <= track_no {
            lanes.push(Lane {
                name: String::new(),
                voicebank: None,
                notes: Vec::new(),
                pitch: BTreeMap::new(),
            });
        }
        let part_name = text(part.get("name")).unwrap_or_default();
        if lanes[track_no].name.trim().is_empty() {
            lanes[track_no].name = if part_name.trim().is_empty() {
                format!("Track {}", track_no + 1)
            } else {
                part_name
            };
        }
        let part_position = int(part.get("position")).unwrap_or(0).max(0);

        if let Some(notes) = part.get("notes") {
            let notes = notes.as_array().ok_or_else(|| invalid("notes bir dizi değil (notes is not a list)"))?;
            for note in notes {
                let note = note.as_object().ok_or_else(|| invalid("nota bir eşleme değil (note is not a mapping)"))?;
                let position = int(note.get("position")).unwrap_or(0);
                let duration = int(note.get("duration")).unwrap_or(480);
                if duration <= 0 {
                    return Err(error(
                        "OpenUtau projesi geçersiz: nota süresi sıfır veya negatif.",
                        "Invalid OpenUtau project: note duration is zero or negative.",
                    ));
                }
                let tone = int(note.get("tone")).unwrap_or(60);
                if !(0..=127).contains(&tone) {
                    return Err(error(
                        &format!("OpenUtau projesi geçersiz: nota perdesi {tone} aralık dışında."),
                        &format!("Invalid OpenUtau project: note tone {tone} is out of range."),
                    ));
                }
                let lyric = text(note.get("lyric")).filter(|value| !value.is_empty()).unwrap_or_else(|| "a".into());
                let on = part_position.checked_add(position).ok_or_else(|| invalid("nota başlangıcı taşma yapıyor (note position overflow)"))?;
                let off = on.checked_add(duration).ok_or_else(|| invalid("nota bitişi taşma yapıyor (note end overflow)"))?;
                let mut value = native_note(tone as i32, on, off, &lyric);

                if let Some(data) = note.get("pitch").and_then(|pitch| pitch.get("data")).and_then(Value::as_array) {
                    let note_start_ms = ms_at_tick(on, &tempo_values, fallback_bpm);
                    let mut points: BTreeMap<i64, f64> = BTreeMap::new();
                    for point in data {
                        let point = point.as_object().ok_or_else(|| invalid("pitch.data içindeki öğe bir eşleme değil (pitch point is not a mapping)"))?;
                        let x = float(point.get("x")).ok_or_else(|| invalid("pitch.data x değeri sayı değil (pitch x is not a number)"))?;
                        let y = float(point.get("y")).ok_or_else(|| invalid("pitch.data y değeri sayı değil (pitch y is not a number)"))?;
                        let absolute_ms = note_start_ms + x;
                        let absolute_tick = tick_at_ms(absolute_ms, &tempo_values, fallback_bpm);
                        let relative_tick = (absolute_tick - on as f64).round().max(0.0) as i64;
                        points.insert(relative_tick, y / 10.0);
                    }
                    if !points.is_empty() {
                        let bends: Vec<(i64, f64)> = points.into_iter().collect();
                        if let Some(object) = value.as_object_mut() {
                            object.insert("pitchBend".into(), json!(bends));
                        }
                    }
                }
                lanes[track_no].notes.push(value);
            }
        }

        if let Some(curves) = part.get("curves").and_then(Value::as_array) {
            for curve in curves {
                let Some(curve) = curve.as_object() else { continue };
                if text(curve.get("abbr")).as_deref() != Some("pitd") {
                    continue;
                }
                let Some(xs) = curve.get("xs").and_then(Value::as_array) else { continue };
                let Some(ys) = curve.get("ys").and_then(Value::as_array) else { continue };
                if xs.len() != ys.len() {
                    return Err(invalid("pitd eğrisinin xs ve ys uzunlukları farklı (pitd curve length mismatch)"));
                }
                for (x, y) in xs.iter().zip(ys) {
                    let Some(x) = int(Some(x)) else { continue };
                    let Some(y) = float(Some(y)) else { continue };
                    let tick = part_position.saturating_add(x.max(0));
                    lanes[track_no].pitch.insert(tick, y / 100.0);
                }
            }
        }
    }

    let tracks: Vec<Value> = lanes
        .into_iter()
        .map(|lane| {
            let pitch = (!lane.pitch.is_empty()).then(|| {
                let ticks: Vec<i64> = lane.pitch.keys().copied().collect();
                let values: Vec<f64> = lane.pitch.values().copied().collect();
                json!({"ticks": ticks, "values": values, "isAbsolute": false})
            });
            native_track(&lane.name, lane.notes, lane.voicebank, pitch)
        })
        .collect();

    Ok(native_document(&name, tracks, tempos, meters))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaml_parser_accepts_aligned_and_indented_sequences() {
        let aligned = parse_yaml(
            "name: Demo\ntracks:\n- track_name: Lead\n  singer: Voice\nvoice_parts:\n- name: Part\n  track_no: 0\n  notes:\n  - position: 0\n    duration: 480\n    tone: 60\n    lyric: la\n    pitch:\n      data:\n      - {x: 0, y: 0, shape: io}\n      snap_first: true\n",
        )
        .unwrap();
        assert_eq!(aligned["tracks"][0]["track_name"], "Lead");
        assert_eq!(aligned["voice_parts"][0]["notes"][0]["lyric"], "la");
        assert_eq!(aligned["voice_parts"][0]["notes"][0]["pitch"]["data"][0]["x"], 0.0);

        let indented = parse_yaml(
            "tracks:\n  - track_name: Lead\nvoice_parts:\n  - track_no: 0\n    notes:\n      - position: 0\n        duration: 480\n        tone: 60\n        lyric: 'a: b'\n",
        )
        .unwrap();
        assert_eq!(indented["tracks"][0]["track_name"], "Lead");
        assert_eq!(indented["voice_parts"][0]["notes"][0]["lyric"], "a: b");
    }

    #[test]
    fn yaml_parser_rejects_broken_documents() {
        assert!(parse_yaml("name: [unclosed\n").is_err());
        assert!(parse_yaml("name: 'unclosed\n").is_err());
        assert!(parse_yaml("voice_parts:\n  - notes:\n      - lyric: a\n\t\tbad: 1\n").is_err());
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vokaledit-ustx-{tag}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn opens_typical_openutau_ustx_with_tracks_parts_notes_pitch_and_singer() {
        let yaml = r#"name: Typical
comment: ''
output_dir: Vocal
cache_dir: UCache
ustx_version: 0.10
bpm: 120
beat_per_bar: 4
beat_unit: 4
resolution: 480
time_signatures:
- bar_position: 0
  beat_per_bar: 3
  beat_unit: 4
tempos:
- position: 0
  bpm: 132
tracks:
- track_name: Lead
  singer: Miku
  phonemizer: OpenUtau.Core.DefaultPhonemizer
- track_name: Harmony
  singer: Rin
  phonemizer: OpenUtau.Core.DefaultPhonemizer
voice_parts:
- name: Lead Part
  track_no: 0
  position: 0
  notes:
  - position: 0
    duration: 480
    tone: 60
    lyric: la
    pitch:
      data:
      - {x: 0, y: 0, shape: io}
      - {x: 250, y: 10, shape: l}
      - {x: 500, y: 0, shape: io}
      snap_first: true
  - position: 480
    duration: 480
    tone: 62
    lyric: li
  curves: []
- name: Lead Part 2
  track_no: 0
  position: 960
  notes:
  - position: 0
    duration: 480
    tone: 64
    lyric: "ka: ke"
  curves: []
- name: Harmony Part
  track_no: 1
  position: 480
  notes:
  - position: 0
    duration: 480
    tone: 55
    lyric: あ
  curves: []
"#;
        let dir = temp_dir("typical");
        let path = dir.join("typical.ustx");
        std::fs::write(&path, yaml).unwrap();
        let project = crate::storage::load(&path).expect("open typical OpenUtau ustx");
        assert_eq!(project.tracks.len(), 2);
        assert_eq!(project.tracks[0].name, "Lead");
        assert_eq!(project.tracks[1].name, "Harmony");
        assert_eq!(
            project.tracks[0].main_ref.database.get("name").and_then(Value::as_str),
            Some("Miku")
        );
        assert_eq!(
            project.tracks[1].main_ref.database.get("name").and_then(Value::as_str),
            Some("Rin")
        );
        let lead = &project.tracks[0].main_group.notes;
        assert_eq!(lead.len(), 3);
        assert_eq!(lead[0].lyrics, "la");
        assert_eq!(lead[0].pitch, 60);
        assert_eq!(lead[1].lyrics, "li");
        assert_eq!(lead[1].onset, crate::model::QUARTER);
        assert_eq!(lead[2].lyrics, "ka: ke");
        assert_eq!(lead[2].onset, 2 * crate::model::QUARTER);
        let harmony = &project.tracks[1].main_group.notes;
        assert_eq!(harmony.len(), 1);
        assert_eq!(harmony[0].lyrics, "あ");
        assert_eq!(harmony[0].pitch, 55);
        assert_eq!(harmony[0].onset, crate::model::QUARTER);
        assert!((project.time.tempo[0].bpm - 132.0).abs() < 0.01);
        assert_eq!(project.time.meter[0].numerator, 3);
        assert_eq!(project.time.meter[0].denominator, 4);
        let curve = project.tracks[0].main_group.pitch_controls.iter().find_map(|control| {
            match control {
                crate::model::PitchControl::Curve(curve) => Some(curve),
                _ => None,
            }
        }).expect("pitch curve from note.pitch.data");
        assert!(curve.points.len() >= 3);
        assert!(curve.points.iter().any(|(_, pitch)| (*pitch - 61.0).abs() < 0.01));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_empty_corrupt_and_unknown_version_ustx() {
        let dir = temp_dir("errors");

        let empty = dir.join("empty.ustx");
        std::fs::write(&empty, "").unwrap();
        let empty_error = crate::project_import::convert(&empty).err().expect("empty must fail");
        assert!(empty_error.contains("boş") && empty_error.contains("empty"), "{empty_error}");

        let broken = dir.join("broken.ustx");
        std::fs::write(
            &broken,
            "ustx_version: 0.10\ntracks:\n- track_name: Lead\nvoice_parts:\n- name: [broken\n",
        )
        .unwrap();
        let broken_error = crate::project_import::convert(&broken).err().expect("broken YAML must fail");
        assert!(broken_error.contains("OpenUtau") && broken_error.contains("YAML"), "{broken_error}");

        let newer = dir.join("newer.ustx");
        std::fs::write(
            &newer,
            "ustx_version: 0.11\ntracks:\n- track_name: Lead\n",
        )
        .unwrap();
        let newer_error = crate::project_import::convert(&newer).err().expect("newer version must fail");
        assert!(newer_error.contains("ustx_version") && newer_error.contains("0.11"), "{newer_error}");

        let no_tracks = dir.join("no-tracks.ustx");
        std::fs::write(&no_tracks, "name: Empty\nustx_version: 0.10\n").unwrap();
        let no_tracks_error = crate::project_import::convert(&no_tracks).err().expect("no tracks must fail");
        assert!(no_tracks_error.contains("OpenUtau") && no_tracks_error.contains("tracks"), "{no_tracks_error}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exported_multi_track_ustx_round_trips_with_notes_and_pitch() {
        use crate::model::{Note, PitchControl, PitchCurve, Project, QUARTER, Track};

        let mut project = Project::default();
        project.time.tempo[0].bpm = 96.0;
        project.tracks[0].name = "Lead".into();
        let mut first = Note::new(0, QUARTER, 62);
        first.lyrics = "la".into();
        let mut second = Note::new(QUARTER, QUARTER, 65);
        second.lyrics = "li".into();
        project.tracks[0].main_group.notes = vec![first, second];
        project.tracks[0].main_group.pitch_controls.push(PitchControl::Curve(PitchCurve {
            pos: 0,
            pitch: 0.0,
            id: "1".into(),
            points: vec![(0, 62.0), (QUARTER, 63.0), (2 * QUARTER, 62.0)],
            extra: Default::default(),
        }));
        project.tracks.push(Track::new(1));
        project.tracks[1].name = "Harmony".into();
        let mut harmony = Note::new(0, 2 * QUARTER, 57);
        harmony.lyrics = "a".into();
        project.tracks[1].main_group.notes.push(harmony);

        let dir = temp_dir("roundtrip");
        let path = dir.join("roundtrip.ustx");
        crate::project_import::vocals::export(project, &path, "ustx").expect("export ustx");
        assert!(!std::fs::read_to_string(&path).unwrap().contains("notes: null"));
        let loaded = crate::storage::load(&path).expect("reimport exported ustx");
        assert_eq!(loaded.tracks.len(), 2);
        assert_eq!(loaded.tracks[0].name, "Lead");
        assert_eq!(loaded.tracks[1].name, "Harmony");
        assert_eq!(loaded.tracks[0].main_group.notes.len(), 2);
        assert_eq!(loaded.tracks[0].main_group.notes[0].lyrics, "la");
        assert_eq!(loaded.tracks[0].main_group.notes[1].pitch, 65);
        assert_eq!(loaded.tracks[1].main_group.notes.len(), 1);
        assert_eq!(loaded.tracks[1].main_group.notes[0].lyrics, "a");
        assert!((loaded.time.tempo[0].bpm - 96.0).abs() < 0.01);
        assert!(!loaded.tracks[0].main_group.pitch_controls.is_empty(), "pitch curve must survive round trip");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
