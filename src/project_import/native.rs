//! Native project converters. No external process or runtime is used.
use super::Asset;
use crate::model::QUARTER;
#[cfg(test)]
use crate::model::Project;
use crate::midi;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_FILE: usize = 256 * 1024 * 1024;
const MAX_ARCHIVE: usize = 512 * 1024 * 1024;

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("Could not open project file: {e}"))?;
    if meta.len() as usize > MAX_FILE { return Err("Project file is too large".into()); }
    std::fs::read(path).map_err(|e| format!("Could not read project file: {e}"))
}
fn tick(blick: i64) -> i64 { (blick as f64 * 480.0 / QUARTER as f64).round() as i64 }
fn ext(path: &Path) -> String { path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase() }
fn stem(path: &Path) -> String { path.file_name().and_then(|n| n.to_str()).unwrap_or("Song").rsplit_once('.').map(|x| x.0).unwrap_or("Song").to_string() }
#[allow(dead_code)]
fn blick(t: i64) -> i64 { t.saturating_mul(QUARTER / 480) }

// ---------- zip ----------
pub struct ZipEntry { pub name: String, pub data: Vec<u8> }
fn u16le(b: &[u8], o: usize) -> Result<u16, String> { b.get(o..o+2).map(|x| u16::from_le_bytes([x[0],x[1]])).ok_or("Truncated ZIP archive".into()) }
fn u32le(b: &[u8], o: usize) -> Result<u32, String> { b.get(o..o+4).map(|x| u32::from_le_bytes([x[0],x[1],x[2],x[3]])).ok_or("Truncated ZIP archive".into()) }
fn safe_entry(name: &str) -> bool {
    let n = name.replace('\\', "/");
    !n.starts_with('/') && !n.contains(':') && !n.split('/').any(|p| p == "..")
}
pub fn unzip(bytes: &[u8]) -> Result<Vec<ZipEntry>, String> {
    if bytes.len() < 22 { return Err("Invalid ZIP archive".into()); }
    let mut eocd = None;
    let start = bytes.len().saturating_sub(65557);
    for i in (start..=bytes.len()-22).rev() {
        if &bytes[i..i+4] == b"PK\x05\x06" { eocd = Some(i); break; }
    }
    let e = eocd.ok_or("Invalid ZIP archive: end record not found")?;
    let count = u16le(bytes, e+10)? as usize;
    let mut off = u32le(bytes, e+16)? as usize;
    if count > 10000 { return Err("Archive contains too many files".into()); }
    let mut out = Vec::with_capacity(count);
    let mut total = 0usize;
    for _ in 0..count {
        if u32le(bytes, off)? != 0x02014b50 { return Err("Invalid ZIP central directory".into()); }
        let method = u16le(bytes, off+10)?;
        let csize = u32le(bytes, off+20)? as usize;
        let usize_ = u32le(bytes, off+24)? as usize;
        let nlen = u16le(bytes, off+28)? as usize;
        let elen = u16le(bytes, off+30)? as usize;
        let clen = u16le(bytes, off+32)? as usize;
        let local = u32le(bytes, off+42)? as usize;
        let name = String::from_utf8_lossy(bytes.get(off+46..off+46+nlen).ok_or("Truncated ZIP")?).replace('\\', "/");
        off += 46 + nlen + elen + clen;
        if name.ends_with('/') || !safe_entry(&name) { return Err("Archive path is invalid".into()); }
        total = total.saturating_add(usize_);
        if total > MAX_ARCHIVE { return Err("Archive is too large after extraction".into()); }
        if u32le(bytes, local)? != 0x04034b50 { return Err("Invalid ZIP local header".into()); }
        let ln = u16le(bytes, local+26)? as usize;
        let le = u16le(bytes, local+28)? as usize;
        let ds = local + 30 + ln + le;
        let raw = bytes.get(ds..ds+csize).ok_or("Truncated ZIP data")?;
        let data = match method {
            0 => raw.to_vec(),
            8 => { let mut d = flate2::read::DeflateDecoder::new(raw); let mut v = Vec::new(); d.read_to_end(&mut v).map_err(|e| format!("Could not decompress ZIP entry: {e}"))?; v }
            _ => return Err(format!("Unsupported ZIP compression method {method}")),
        };
        if data.len() > 64 * 1024 * 1024 { return Err("Archived project is too large".into()); }
        out.push(ZipEntry { name, data });
    }
    Ok(out)
}
fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &b in data { c ^= b as u32; for _ in 0..8 { c = if c & 1 != 0 { (c >> 1) ^ 0xedb8_8320 } else { c >> 1 }; } }
    !c
}
pub fn zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new(); let mut central = Vec::new();
    for (name, data) in entries {
        let off = out.len() as u32; let crc = crc32(data); let n = name.as_bytes();
        out.extend_from_slice(&[0x50,0x4b,0x03,0x04]); out.extend_from_slice(&20u16.to_le_bytes()); out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); out.extend_from_slice(&0u16.to_le_bytes()); out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes()); out.extend_from_slice(&(data.len() as u32).to_le_bytes()); out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(n.len() as u16).to_le_bytes()); out.extend_from_slice(&0u16.to_le_bytes()); out.extend_from_slice(n); out.extend_from_slice(data);
        central.extend_from_slice(&[0x50,0x4b,0x01,0x02]); central.extend_from_slice(&20u16.to_le_bytes()); central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); central.extend_from_slice(&0u16.to_le_bytes()); central.extend_from_slice(&0u16.to_le_bytes()); central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes()); central.extend_from_slice(&(data.len() as u32).to_le_bytes()); central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(n.len() as u16).to_le_bytes()); central.extend_from_slice(&0u16.to_le_bytes()); central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); central.extend_from_slice(&0u16.to_le_bytes()); central.extend_from_slice(&0u32.to_le_bytes()); central.extend_from_slice(&off.to_le_bytes()); central.extend_from_slice(n);
    }
    let coff = out.len() as u32; let n = entries.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(&[0x50,0x4b,0x05,0x06]); out.extend_from_slice(&0u16.to_le_bytes()); out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&n.to_le_bytes()); out.extend_from_slice(&n.to_le_bytes()); out.extend_from_slice(&(central.len() as u32).to_le_bytes()); out.extend_from_slice(&coff.to_le_bytes()); out.extend_from_slice(&0u16.to_le_bytes());
    out
}

// ---------- XML ----------
#[derive(Clone, Debug, Default)]
pub struct Xml { pub name: String, pub attrs: Vec<(String,String)>, pub text: String, pub children: Vec<Xml> }
impl Xml {
    fn attr(&self, key: &str) -> Option<&str> { self.attrs.iter().find(|(k,_)| k == key || k.rsplit(':').next() == Some(key)).map(|(_,v)| v.as_str()) }
    fn child(&self, key: &str) -> Option<&Xml> { self.children.iter().find(|c| c.name == key) }
    fn child_text(&self, key: &str) -> Option<String> { self.child(key).map(|c| c.text.trim().to_string()) }
    fn kids<'a>(&'a self, key: &str) -> Vec<&'a Xml> { self.children.iter().filter(|c| c.name == key).collect() }
    fn descendants<'a>(&'a self, key: &str, out: &mut Vec<&'a Xml>) { if self.name == key { out.push(self); } for c in &self.children { c.descendants(key, out); } }
}
fn decode_entities(s: &str) -> String {
    let mut out = String::new(); let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]); rest = &rest[i+1..];
        if let Some(j) = rest.find(';') {
            let e = &rest[..j];
            match e { "amp" => out.push('&'), "lt" => out.push('<'), "gt" => out.push('>'), "quot" => out.push('"'), "apos" => out.push('\''), _ => {
                if let Some(h) = e.strip_prefix("#x").or_else(|| e.strip_prefix("#X")) { if let Ok(c) = u32::from_str_radix(h, 16) { if let Some(c) = char::from_u32(c) { out.push(c); } } }
                else if let Some(d) = e.strip_prefix('#') { if let Ok(c) = d.parse::<u32>() { if let Some(c) = char::from_u32(c) { out.push(c); } } }
                else { out.push('&'); out.push_str(e); out.push(';'); }
            } }
            rest = &rest[j+1..];
        } else { out.push('&'); }
    }
    out.push_str(rest); out
}
pub fn parse_xml(input: &str) -> Result<Xml, String> {
    let s = input.trim_start_matches('\u{feff}');
    let mut stack: Vec<Xml> = Vec::new(); let mut root = None;
    let mut i = 0usize;
    while i < s.len() {
        let Some(rel) = s[i..].find('<') else { if let Some(top) = stack.last_mut() { top.text.push_str(&decode_entities(&s[i..])); } break; };
        let pos = i + rel;
        if pos > i { if let Some(top) = stack.last_mut() { top.text.push_str(&decode_entities(&s[i..pos])); } }
        if s[pos..].starts_with("<!--") { let end = s[pos+4..].find("-->").ok_or("Invalid XML comment")?; i = pos + 4 + end + 3; continue; }
        if s[pos..].starts_with("<![CDATA[") { let end = s[pos+9..].find("]]>").ok_or("Invalid XML CDATA")?; if let Some(top) = stack.last_mut() { top.text.push_str(&s[pos+9..pos+9+end]); } i = pos + 9 + end + 3; continue; }
        if s[pos..].starts_with("<?") { let end = s[pos+2..].find("?>").ok_or("Invalid XML declaration")?; i = pos + 2 + end + 2; continue; }
        if s[pos..].starts_with("<!") { let end = s[pos+2..].find('>').ok_or("Invalid XML declaration")?; i = pos + 2 + end + 1; continue; }
        let end = s[pos..].find('>').ok_or("Invalid XML tag")? + pos;
        let inside = s[pos+1..end].trim();
        if let Some(close) = inside.strip_prefix('/') {
            let name = close.trim();
            let node = stack.pop().ok_or("Unexpected XML closing tag")?;
            if node.name != name { return Err(format!("Mismatched XML tag: {name}")); }
            if let Some(parent) = stack.last_mut() { parent.children.push(node); } else { root = Some(node); }
        } else if !inside.is_empty() {
            let self_close = inside.ends_with('/');
            let body = inside.trim_end_matches('/').trim();
            let mut name_end = body.len();
            for (k, c) in body.char_indices() { if c.is_whitespace() { name_end = k; break; } }
            let name = body[..name_end].to_string();
            let mut attrs = Vec::new(); let mut rest = body[name_end..].trim_start();
            while !rest.is_empty() {
                let Some(eq) = rest.find('=') else { break; };
                let key = rest[..eq].trim().to_string(); rest = rest[eq+1..].trim_start();
                let Some(q) = rest.chars().next() else { break; };
                if q != '"' && q != '\'' { break; }
                rest = &rest[1..]; let Some(e) = rest.find(q) else { break; };
                attrs.push((key, decode_entities(&rest[..e]))); rest = rest[e+1..].trim_start();
            }
            let node = Xml { name: name.clone(), attrs, text: String::new(), children: Vec::new() };
            if self_close { if let Some(parent) = stack.last_mut() { parent.children.push(node); } else { root = Some(node); } }
            else { stack.push(node); }
        }
        i = end + 1;
    }
    if !stack.is_empty() { return Err("Incomplete XML document".into()); }
    root.ok_or("Empty XML document".into())
}
fn xml_escape(s: &str) -> String { s.replace('&',"&amp;").replace('<',"&lt;").replace('>',"&gt;").replace('"',"&quot;") }

// ---------- shared UfData builders ----------
fn note(key: i32, on: i64, off: i64, lyric: &str, phoneme: Option<&str>) -> Value {
    let mut m = Map::new();
    m.insert("key".into(), json!(key)); m.insert("tickOn".into(), json!(on.max(0)));
    m.insert("tickOff".into(), json!(off.max(on+1))); m.insert("lyric".into(), json!(lyric));
    if let Some(p) = phoneme { m.insert("phoneme".into(), json!(p)); }
    Value::Object(m)
}
fn track(name: &str, notes: Vec<Value>, voicebank: Option<String>) -> Value {
    let mut t = Map::new(); t.insert("name".into(), json!(name)); t.insert("notes".into(), Value::Array(notes));
    t.insert("pitch".into(), Value::Null);
    if let Some(v) = voicebank.filter(|v| !v.trim().is_empty()) { t.insert("voicebank".into(), json!(v)); }
    Value::Object(t)
}
fn tempo(t: i64, bpm: f64) -> Value { json!({"tickPosition": t.max(0), "bpm": bpm}) }
fn meter(m: i32, n: u32, d: u32) -> Value { json!({"measurePosition": m, "numerator": n.max(1), "denominator": d.max(1)}) }
fn document(name: &str, tracks: Vec<Value>, tempos: Vec<Value>, meters: Vec<Value>) -> Value {
    json!({"formatVersion": 1, "project": {"name": name, "measurePrefix": 0, "tracks": tracks, "tempos": tempos, "timeSignatures": meters}})
}
fn default_meter() -> Vec<Value> { vec![meter(0,4,4)] }
fn default_tempo() -> Vec<Value> { vec![tempo(0,120.0)] }

// ---------- UST ----------
fn ust_number(value: &str) -> Option<f64> {
    let value = value.trim();
    if value.is_empty() || value.eq_ignore_ascii_case("null") { return None; }
    value.parse::<f64>().ok().filter(|number| number.is_finite())
}

fn ust_list(value: &str) -> Vec<Option<f64>> {
    value.split(',').map(ust_number).collect()
}

fn ust_ease(fraction: f64, mode: char) -> f64 {
    let t = fraction.clamp(0.0, 1.0);
    match mode {
        's' => t,
        'j' => 1.0 - (t * std::f64::consts::FRAC_PI_2).cos(),
        'r' => (t * std::f64::consts::FRAC_PI_2).sin(),
        _ => (1.0 - (t * std::f64::consts::PI).cos()) * 0.5,
    }
}

/// Parse UST pitch bend data (Mode2 `PBS`/`PBW`/`PBY`/`PBM` or Mode1
/// `PitchBend`) into points relative to the note start, in UST ticks (480 per
/// quarter note) and semitone offsets from the note pitch.
fn ust_pitch_points(fields: &BTreeMap<String, String>, bpm: f64) -> Option<Vec<(i64, f64)>> {
    let ms_to_ticks = |ms: f64| -> i64 { (ms * bpm / 125.0).round() as i64 };
    let mut mode2: Vec<(i64, f64)> = Vec::new();
    let pbs = fields.get("PBS").map(|value| value.split([';', ',']).map(str::trim).collect::<Vec<_>>());
    let widths: Vec<Option<f64>> = fields.get("PBW").map(|value| ust_list(value)).unwrap_or_default();
    let shifts: Vec<Option<f64>> = fields.get("PBY").map(|value| ust_list(value)).unwrap_or_default();
    let has_widths = widths.iter().any(Option::is_some);
    let has_shifts = shifts.iter().any(Option::is_some);
    if has_widths || has_shifts {
        let start_ms = pbs.as_ref().and_then(|cells| cells.first()).and_then(|cell| ust_number(cell)).unwrap_or(0.0);
        let start_shift = pbs.as_ref().and_then(|cells| cells.get(1)).and_then(|cell| ust_number(cell)).unwrap_or(0.0) / 10.0;
        let mut ms = start_ms;
        let mut points = vec![(ms_to_ticks(ms), start_shift)];
        let modes: Vec<char> = fields.get("PBM").map(|value| {
            value.split(',').map(|cell| cell.trim().chars().next().unwrap_or(' ')).collect()
        }).unwrap_or_default();
        let count = widths.len().max(shifts.len());
        for index in 0..count {
            let width = widths.get(index).and_then(|value| *value).unwrap_or(0.0);
            let shift = shifts.get(index).and_then(|value| *value).unwrap_or(0.0) / 10.0;
            ms += width;
            let tick = ms_to_ticks(ms);
            let mode = modes.get(index).copied().unwrap_or(' ');
            let (last_tick, last_shift) = *points.last().unwrap();
            if tick > last_tick && mode != ' ' && (shift - last_shift).abs() > 1e-9 {
                let steps = ((tick - last_tick) / 5).max(1);
                for step in 1..steps {
                    let fraction = step as f64 / steps as f64;
                    let eased = ust_ease(fraction, mode);
                    points.push((last_tick + ((tick - last_tick) * step) / steps, last_shift + (shift - last_shift) * eased));
                }
            }
            points.push((tick, shift));
        }
        mode2 = points;
    }
    let usable = |points: &[(i64, f64)]| {
        points.len() >= 2 && points.iter().any(|(_, shift)| shift.abs() > 1e-9)
    };
    if usable(&mode2) {
        return Some(dedupe_ust_pitch(mode2));
    }
    let mode1_value = fields.get("PitchBend").or_else(|| fields.get("Pitches")).or_else(|| fields.get("Piches"))?;
    let start_tick = fields.get("PBStart").and_then(|value| ust_number(value)).unwrap_or(0.0).round() as i64;
    let mode1: Vec<(i64, f64)> = ust_list(mode1_value).into_iter().enumerate().filter_map(|(index, value)| {
        value.map(|cents| (start_tick + index as i64 * 5, cents / 100.0))
    }).collect();
    usable(&mode1).then(|| dedupe_ust_pitch(mode1))
}

fn dedupe_ust_pitch(points: Vec<(i64, f64)>) -> Vec<(i64, f64)> {
    let mut sorted = points;
    sorted.sort_by_key(|point| point.0);
    let mut result: Vec<(i64, f64)> = Vec::with_capacity(sorted.len());
    for (tick, shift) in sorted {
        if let Some(last) = result.last_mut().filter(|last| last.0 == tick) {
            last.1 = shift;
        } else {
            result.push((tick, shift));
        }
    }
    result
}

fn ust_managed_key(key: &str) -> bool {
    [
        "Length", "Lyric", "NoteNum", "Tempo", "Flags", "PreUtterance",
        "VoiceOverlap", "Prefix", "Suffix", "Volume", "Intensity", "Pan",
        "Velocity", "Modulation", "Moduration",
    ]
    .iter()
    .any(|known| key.eq_ignore_ascii_case(known))
}

fn parse_ust_text(text: &str, track_name: &str, name: &str) -> Value {
    let mut bpm = 120.0f64; let mut project = String::new(); let mut project_flags: Option<String> = None;
    let mut notes = Vec::new(); let mut tempos = vec![];
    let mut section = String::new(); let mut fields: BTreeMap<String,String> = BTreeMap::new();
    let mut raw_lines: Vec<String> = Vec::new();
    let mut pos = 0i64;
    fn flush(section: &str, fields: &mut BTreeMap<String,String>, raw_lines: &mut Vec<String>, pos: &mut i64, notes: &mut Vec<Value>, tempos: &mut Vec<Value>, bpm: f64) {
        if section.eq_ignore_ascii_case("SETTING") {
            return;
        }
        if let Some(len) = fields.get("Length").and_then(|v| v.trim().parse::<i64>().ok()) {
            let lyric = fields.get("Lyric").cloned().unwrap_or_else(|| "a".into());
            let key = fields.get("NoteNum").and_then(|v| v.trim().parse::<i32>().ok()).unwrap_or(60);
            let note_tempo = fields.get("Tempo").and_then(|v| v.trim().parse::<f64>().ok()).filter(|t| *t > 0.0).unwrap_or(bpm);
            if let Some(t) = fields.get("Tempo").and_then(|v| v.trim().parse::<f64>().ok()) { if t > 0.0 { tempos.push(tempo(*pos, t)); } }
            let is_rest = lyric.trim().eq_ignore_ascii_case("R");
            if !is_rest {
                let mut item = note(key, *pos, *pos + len.max(1), &lyric, None);
                if let Some(pitch) = ust_pitch_points(fields, note_tempo) {
                    if let Some(object) = item.as_object_mut() {
                        object.insert("pitchBend".into(), json!(pitch));
                    }
                }
                if let Some(flags) = fields.get("Flags").map(|value| value.trim()).filter(|value| !value.is_empty()) {
                    if let Some(object) = item.as_object_mut() {
                        object.insert("flags".into(), json!(flags));
                    }
                }
                if let Some(value) = fields.get("PreUtterance").map(|value| value.trim()).and_then(ust_number) {
                    if let Some(object) = item.as_object_mut() {
                        object.insert("preutterance".into(), json!(value));
                    }
                }
                if let Some(value) = fields.get("VoiceOverlap").map(|value| value.trim()).and_then(ust_number) {
                    if let Some(object) = item.as_object_mut() {
                        object.insert("voiceOverlap".into(), json!(value));
                    }
                }
                if let Some(prefix) = fields.get("Prefix").map(|value| value.trim()).filter(|value| !value.is_empty()) {
                    if let Some(object) = item.as_object_mut() {
                        object.insert("prefix".into(), json!(prefix));
                    }
                }
                if let Some(suffix) = fields.get("Suffix").map(|value| value.trim()).filter(|value| !value.is_empty()) {
                    if let Some(object) = item.as_object_mut() {
                        object.insert("suffix".into(), json!(suffix));
                    }
                }
                let volume = fields
                    .get("Volume")
                    .or_else(|| fields.get("Intensity"))
                    .map(|value| value.trim())
                    .and_then(ust_number);
                let pan = fields.get("Pan").map(|value| value.trim()).and_then(ust_number);
                let velocity = fields.get("Velocity").map(|value| value.trim()).and_then(ust_number);
                let modulation = fields
                    .get("Modulation")
                    .or_else(|| fields.get("Moduration"))
                    .map(|value| value.trim())
                    .and_then(ust_number);
                let envelope = fields
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case("Envelope"))
                    .map(|(_, value)| value.as_str())
                    .and_then(crate::model::parse_utau_envelope);
                if let Some(object) = item.as_object_mut() {
                    if let Some(volume) = volume { object.insert("utauVolume".into(), json!(volume)); }
                    if let Some(pan) = pan { object.insert("utauPan".into(), json!(pan)); }
                    if let Some(velocity) = velocity { object.insert("utauVelocity".into(), json!(velocity)); }
                    if let Some(modulation) = modulation { object.insert("utauModulation".into(), json!(modulation)); }
                    if let Some(envelope) = envelope {
                        if let Ok(value) = serde_json::to_value(envelope) {
                            object.insert("utauEnvelope".into(), value.clone());
                            object.insert("utauImportedEnvelope".into(), value);
                        }
                    }
                }
                let extra: Vec<String> = raw_lines
                    .iter()
                    .filter(|line| {
                        !line
                            .split_once('=')
                            .is_some_and(|(key, _)| ust_managed_key(key.trim()))
                    })
                    .cloned()
                    .collect();
                if !extra.is_empty() {
                    if let Some(object) = item.as_object_mut() {
                        object.insert("utauRawLines".into(), json!(extra));
                    }
                }
                notes.push(item);
            }
            *pos += len.max(1);
        }
        fields.clear();
        raw_lines.clear();
    }
    for raw in text.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.starts_with("[#") && line.ends_with(']') {
            let sec = &line[2..line.len()-1];
            if section == "SETTING" || !fields.is_empty() || !raw_lines.is_empty() { flush(&section, &mut fields, &mut raw_lines, &mut pos, &mut notes, &mut tempos, bpm); }
            if section == "SETTING" {
                if let Some(t) = fields.get("Tempo").and_then(|v| v.trim().parse::<f64>().ok()) { if t > 0.0 { bpm = t; } }
                if let Some(p) = fields.get("ProjectName") { if !p.trim().is_empty() { project = p.trim().into(); } }
                if let Some(flags) = fields.get("Flags").map(|value| value.trim()).filter(|value| !value.is_empty()) {
                    project_flags = Some(flags.to_owned());
                }
                fields.clear();
                raw_lines.clear();
            }
            section = sec.to_string();
            continue;
        }
        if line.is_empty() { continue; }
        raw_lines.push(line.to_string());
        if let Some((k,v)) = line.split_once('=') { fields.insert(k.trim().to_string(), v.trim().to_string()); }
    }
    if section == "SETTING" || !fields.is_empty() || !raw_lines.is_empty() {
        if section == "SETTING" {
            if let Some(t) = fields.get("Tempo").and_then(|v| v.trim().parse::<f64>().ok()) { if t > 0.0 { bpm = t; } }
            if let Some(p) = fields.get("ProjectName") { if !p.trim().is_empty() { project = p.trim().into(); } }
            if let Some(flags) = fields.get("Flags").map(|value| value.trim()).filter(|value| !value.is_empty()) {
                project_flags = Some(flags.to_owned());
            }
        } else { flush(&section, &mut fields, &mut raw_lines, &mut pos, &mut notes, &mut tempos, bpm); }
    }
    if tempos.is_empty() {
        tempos.push(tempo(0, bpm));
    } else {
        if !tempos.iter().any(|item| item.get("tickPosition").and_then(Value::as_i64) == Some(0)) {
            tempos.insert(0, tempo(0, bpm));
        }
        tempos.sort_by_key(|item| item.get("tickPosition").and_then(Value::as_i64).unwrap_or(0));
        let mut deduped: Vec<Value> = Vec::new();
        for item in tempos {
            if let Some(last) = deduped.last_mut()
                && last.get("tickPosition") == item.get("tickPosition")
            {
                *last = item;
            } else {
                deduped.push(item);
            }
        }
        tempos = deduped;
    }
    let pname = if project.trim().is_empty() { name.to_string() } else { project.trim().to_string() };
    let mut doc = document(&pname, vec![track(track_name, notes, None)], tempos, default_meter());
    if let Some(flags) = project_flags {
        if let Some(project) = doc.get_mut("project").and_then(Value::as_object_mut) {
            project.insert("extra".into(), json!({"utauFlags": flags}));
        }
    }
    doc
}
fn parse_ust(bytes: &[u8], filename: &str, name: &str) -> Result<Value, String> {
    let text = decode_ust_text(bytes)?;
    Ok(parse_ust_text(&text, filename, name))
}
pub(super) fn parse_ust_bytes(bytes: &[u8], filename: &str, name: &str) -> Result<Value, String> {
    parse_ust(bytes, filename, name)
}

// ---------- USTX ----------
fn value_str(v: &str) -> String {
    let t = v.trim(); if t.len() >= 2 && ((t.starts_with('\'') && t.ends_with('\'')) || (t.starts_with('"') && t.ends_with('"'))) { t[1..t.len()-1].replace("''", "'") } else { t.to_string() }
}
fn yaml_scalar(line: &str) -> Option<(&str, &str)> { line.split_once(':').map(|(k,v)| (k.trim(), v.trim())) }
fn parse_ustx(bytes: &[u8], path_name: &str) -> Result<Value, String> {
    let text = decode_text(bytes)?;
    let mut name = path_name.to_string(); let mut bpm = 120.0; let mut resolution = 480i64;
    let mut tempos = Vec::new(); let mut meters = Vec::new(); let mut track_names: Vec<String> = Vec::new();
    let mut parts: Vec<(String, i32, i64, Vec<Value>)> = Vec::new();
    #[derive(PartialEq)] enum S { None, Tempos, Meters, Tracks, Parts, Notes, Skip }
    let mut sec = S::None; let mut cur_part: Option<(String, i32, i64, Vec<Value>)> = None; let mut cur_note: Option<(i64,i64,i32,String)> = None;
    fn flush_note(cn: &mut Option<(i64,i64,i32,String)>, cp: &mut Option<(String,i32,i64,Vec<Value>)>) {
        if let Some((pos,dur,tone,lyric)) = cn.take() { if let Some(p) = cp.as_mut() { p.3.push(note(tone, pos, pos + dur.max(1), &lyric, None)); } }
    }
    fn flush_part(cp: &mut Option<(String,i32,i64,Vec<Value>)>, parts: &mut Vec<(String,i32,i64,Vec<Value>)>, cn: &mut Option<(i64,i64,i32,String)>) { flush_note(cn, cp); if let Some(p) = cp.take() { parts.push(p); } }
    for raw in text.lines() {
        if raw.trim().is_empty() || raw.trim_start().starts_with('#') { continue; }
        let indent = raw.len() - raw.trim_start().len();
        let line = raw.trim();
        if indent == 0 {
            if let Some((k,v)) = yaml_scalar(line) {
                if v.is_empty() {
                    sec = match k { "tempos" => S::Tempos, "time_signatures" => S::Meters, "tracks" => S::Tracks, "voice_parts" => S::Parts, _ => S::Skip };
                    if sec == S::Parts { flush_part(&mut cur_part, &mut parts, &mut cur_note); }
                } else {
                    sec = S::None;
                    match k { "name" => name = value_str(v), "bpm" => bpm = v.parse().unwrap_or(bpm), "resolution" => resolution = v.parse().unwrap_or(resolution), _ => {} }
                }
            }
            continue;
        }
        match sec {
            S::Tempos => {
                if let Some(rest) = line.strip_prefix("- ") { if let Some((k,v)) = yaml_scalar(rest) { if k == "position" { tempos.push(tempo(v.parse::<i64>().unwrap_or(0), bpm)); } } }
                if let Some((k,v)) = yaml_scalar(line) { if k == "bpm" { if let Some(last) = tempos.last_mut() { last["bpm"] = json!(v.parse::<f64>().unwrap_or(bpm)); } } }
            }
            S::Meters => {
                if line.starts_with("- ") {
                    let mut n = 4u32; let mut d = 4u32; let mut bar = 0i32;
                    if let Some((k,v)) = yaml_scalar(&line[2..]) { if k == "bar_position" { bar = v.parse().unwrap_or(0); } else if k == "beat_per_bar" { n = v.parse().unwrap_or(4); } else if k == "beat_unit" { d = v.parse().unwrap_or(4); } }
                    meters.push(meter(bar,n,d));
                } else if let Some((k,v)) = yaml_scalar(line) {
                    if let Some(last) = meters.last_mut() { match k { "bar_position" => last["measurePosition"] = json!(v.parse::<i32>().unwrap_or(0)), "beat_per_bar" => last["numerator"] = json!(v.parse::<u32>().unwrap_or(4)), "beat_unit" => last["denominator"] = json!(v.parse::<u32>().unwrap_or(4)), _ => {} } }
                }
            }
            S::Tracks => {
                if line.starts_with("- ") { track_names.push(String::new()); if let Some((k,v)) = yaml_scalar(&line[2..]) { if k == "track_name" { *track_names.last_mut().unwrap() = value_str(v); } } }
                else if let Some((k,v)) = yaml_scalar(line) { if k == "track_name" { if let Some(last) = track_names.last_mut() { *last = value_str(v); } } }
            }
            S::Parts => {
                if line.starts_with("- ") {
                    flush_part(&mut cur_part, &mut parts, &mut cur_note); cur_part = Some((String::new(), 0, 0, Vec::new()));
                    if let Some((k,v)) = yaml_scalar(&line[2..]) { if let Some(p) = cur_part.as_mut() { match k { "name" => p.0 = value_str(v), "track_no" => p.1 = v.parse().unwrap_or(0), "position" => p.2 = v.parse().unwrap_or(0), _ => {} } } }
                } else if let Some((k,v)) = yaml_scalar(line) {
                    if line.ends_with(':') || v.is_empty() {
                        if k == "notes" { sec = S::Notes; }
                        else if k == "curves" || k == "pitch" { /* skip nested */ }
                    } else if let Some(p) = cur_part.as_mut() { match k { "name" => p.0 = value_str(v), "track_no" => p.1 = v.parse().unwrap_or(0), "position" => p.2 = v.parse().unwrap_or(0), _ => {} } }
                }
            }
            S::Notes => {
                if indent > 8 { continue; }
                if indent <= 2 && line.starts_with("- ") {
                    flush_note(&mut cur_note, &mut cur_part);
                    flush_part(&mut cur_part, &mut parts, &mut cur_note);
                    cur_part = Some((String::new(), 0, 0, Vec::new()));
                    if let Some((k,v)) = yaml_scalar(&line[2..]) { if let Some(p) = cur_part.as_mut() { match k { "name" => p.0 = value_str(v), "track_no" => p.1 = v.parse().unwrap_or(0), "position" => p.2 = v.parse().unwrap_or(0), _ => {} } } }
                    sec = S::Parts;
                } else if indent <= 4 && line.starts_with('-') { flush_note(&mut cur_note, &mut cur_part); sec = S::Parts; if let Some((k,v)) = yaml_scalar(&line[2..]) { if let Some(p) = cur_part.as_mut() { match k { "name" => p.0 = value_str(v), "track_no" => p.1 = v.parse().unwrap_or(0), "position" => p.2 = v.parse().unwrap_or(0), _ => {} } } } }
                else if indent <= 4 { if let Some((k,v)) = yaml_scalar(line) { if k == "curves" { flush_note(&mut cur_note, &mut cur_part); sec = S::Parts; if let Some(p) = cur_part.as_mut() { match k { "name" => p.0 = value_str(v), "track_no" => p.1 = v.parse().unwrap_or(0), "position" => p.2 = v.parse().unwrap_or(0), _ => {} } } } } }
                else if indent == 6 && line.starts_with("- ") {
                    flush_note(&mut cur_note, &mut cur_part); cur_note = Some((0,480,60,String::new()));
                    if let Some((k,v)) = yaml_scalar(&line[2..]) { if let Some(n) = cur_note.as_mut() { match k { "position" => n.0 = v.parse().unwrap_or(0), "duration" => n.1 = v.parse().unwrap_or(480), "tone" => n.2 = v.parse().unwrap_or(60), "lyric" => n.3 = value_str(v), _ => {} } } }
                } else if indent == 8 { if let Some((k,v)) = yaml_scalar(line) { if let Some(n) = cur_note.as_mut() { match k { "position" => n.0 = v.parse().unwrap_or(0), "duration" => n.1 = v.parse().unwrap_or(480), "tone" => n.2 = v.parse().unwrap_or(60), "lyric" => n.3 = value_str(v), _ => {} } } } }
            }
            _ => {}
        }
    }
    flush_part(&mut cur_part, &mut parts, &mut cur_note);
    let _ = resolution;
    let mut tracks = Vec::new();
    for (idx, part) in parts.iter().enumerate() {
        let tname = track_names.get(part.1.max(0) as usize).filter(|s| !s.is_empty()).cloned().or_else(|| (!part.0.is_empty()).then(|| part.0.clone())).unwrap_or_else(|| format!("Track {}", idx+1));
        tracks.push(track(&tname, part.3.clone(), None));
    }
    if tracks.is_empty() { for t in track_names { tracks.push(track(&t, Vec::new(), None)); } }
    if tempos.is_empty() { tempos.push(tempo(0,bpm)); }
    if meters.is_empty() { meters = default_meter(); }
    // Apply part position offset
    for (i, part) in parts.iter().enumerate() { if part.2 != 0 { if let Some(notes) = tracks[i]["notes"].as_array_mut() { for n in notes { let on = n["tickOn"].as_i64().unwrap_or(0); let off = n["tickOff"].as_i64().unwrap_or(0); n["tickOn"] = json!(on + part.2); n["tickOff"] = json!(off + part.2); } } } }
    Ok(document(&name, tracks, tempos, meters))
}

// ---------- VSQX ----------
include!("native_part2.rs");
