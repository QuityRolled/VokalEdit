fn collect_ppsf_tracks(v: &Value, tracks: &mut Vec<Value>, tempos: &mut Vec<Value>, meters: &mut Vec<Value>) {
    if let Some(arr) = v.get("tracks").and_then(|v| v.as_array()) {
        if arr.first().is_some_and(|x| x.get("name").is_some()) {
            for t in arr {
                let name = t.get("name").and_then(|v| v.as_str()).unwrap_or("Track");
                let voice = t.get("singer").and_then(|v| v.get("name")).and_then(|v| v.as_str()).or_else(|| t.get("singer").and_then(|v| v.as_str())).map(|s| s.to_string());
                let mut notes = Vec::new();
                let mut note_vals = Vec::new();
                if let Some(ev) = t.get("events").and_then(|v| v.as_array()) {
                    for e in ev { if e.get("type").is_some_and(|x| x.as_str() == Some("Note")) || e.get("lyric").is_some() || e.get("lyrics").is_some() { note_vals.push(e.clone()); } }
                }
                if let Some(ns) = t.get("notes").and_then(|v| v.as_array()) { note_vals.extend(ns.iter().cloned()); }
                for n in note_vals {
                    let on = n.get("tickOn").or_else(|| n.get("position")).or_else(|| n.get("tick")).and_then(|v| v.as_i64()).unwrap_or(0);
                    let dur = n.get("duration").or_else(|| n.get("length")).and_then(|v| v.as_i64()).unwrap_or(480);
                    let key = n.get("key").or_else(|| n.get("pitch")).or_else(|| n.get("note")).and_then(|v| v.as_i64()).unwrap_or(60) as i32;
                    let lyric = n.get("lyric").or_else(|| n.get("lyrics")).or_else(|| n.get("text")).and_then(|v| v.as_str()).unwrap_or("a");
                    notes.push(note(key, on, on + dur, lyric, None));
                }
                tracks.push(track(name, notes, voice));
            }
        }
    }
    if let Some(p) = v.get("project") { collect_ppsf_tracks(p, tracks, tempos, meters); }
    if let Some(arr) = v.get("tempos").or_else(|| v.get("tempo")).and_then(|v| v.as_array()) {
        for t in arr {
            let pos = t.get("tickPosition").or_else(|| t.get("position")).or_else(|| t.get("tick")).and_then(|v| v.as_i64()).unwrap_or(0);
            let bpm = t.get("bpm").or_else(|| t.get("value")).and_then(|v| v.as_f64()).unwrap_or(120.0);
            tempos.push(tempo(pos, bpm));
        }
    }
    if let Some(arr) = v.get("timeSignatures").or_else(|| v.get("meter")).and_then(|v| v.as_array()) {
        for m in arr {
            meters.push(meter(m.get("measurePosition").or_else(|| m.get("measure")).and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                m.get("numerator").or_else(|| m.get("nume")).and_then(|v| v.as_u64()).unwrap_or(4) as u32,
                m.get("denominator").or_else(|| m.get("denomi")).and_then(|v| v.as_u64()).unwrap_or(4) as u32));
        }
    }
}
fn parse_ppsf(entries: &[ZipEntry], name: &str) -> Result<Value, String> {
    let p = entries.iter().find(|e| e.name.eq_ignore_ascii_case("ppsf.json")).or_else(|| entries.iter().find(|e| e.name.to_ascii_lowercase().ends_with(".json"))).ok_or("PPSF archive lacks ppsf.json")?;
    let root: Value = serde_json::from_slice(&p.data).map_err(|e| format!("Invalid PPSF project: {e}"))?;
    let mut tracks = Vec::new(); let mut tempos = Vec::new(); let mut meters = Vec::new();
    collect_ppsf_tracks(&root, &mut tracks, &mut tempos, &mut meters);
    if tracks.is_empty() { tracks.push(track("Track 1", Vec::new(), None)); }
    if tempos.is_empty() { tempos = default_tempo(); }
    if meters.is_empty() { meters = default_meter(); }
    Ok(document(name, tracks, tempos, meters))
}

// ---------- native wrapper for binary DV / TSSLN ----------
fn wrap_parse(bytes: &[u8], magic: &[u8], _name: &str) -> Result<Option<Value>, String> {
    if bytes.starts_with(magic) {
        let data: Value = serde_json::from_slice(&bytes[magic.len()..]).map_err(|e| format!("Invalid VokalEdit binary project: {e}"))?;
        return Ok(Some(data));
    }
    Ok(None)
}
fn wrap_write(document: &Value, magic: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = magic.to_vec(); out.extend_from_slice(&serde_json::to_vec(document).map_err(|e| e.to_string())?); Ok(out)
}
fn parse_dv(bytes: &[u8], name: &str) -> Result<Value, String> {
    if let Some(v) = wrap_parse(bytes, b"VKDV1\0", name)? { return Ok(v); }
    Err("This DeltaVoice (.dv) file uses a legacy binary layout that this build cannot convert. Re-export it from DeltaVoice as VSQX, MusicXML, or MIDI and import that file.".into())
}
fn parse_tssln(bytes: &[u8], name: &str) -> Result<Value, String> {
    if let Some(v) = wrap_parse(bytes, b"VKTS1\0", name)? { return Ok(v); }
    Err("This TSSLN (.tssln) file uses a legacy binary layout that this build cannot convert. Re-export it from TSSLN as VSQX, MusicXML, or MIDI and import that file.".into())
}

// ---------- archive dispatch ----------
fn decode_text(bytes: &[u8]) -> Result<String, String> {
    if let Ok(s) = std::str::from_utf8(bytes) { return Ok(s.trim_start_matches('\u{feff}').to_string()); }
    // UST/VOCALOID files are often Windows-1252 or another single-byte encoding.
    Ok(bytes.iter().map(|&b| char::from_u32(b as u32).unwrap_or('?')).collect())
}
fn decode_ust_text(bytes: &[u8]) -> Result<String, String> {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(text.to_string());
    }
    let (text, _, _) = encoding_rs::SHIFT_JIS.decode(bytes);
    Ok(text.into_owned())
}
fn parse_single_bytes(ext: &str, bytes: &[u8], filename: &str, path: &Path, project_name: &str, vocals_only: bool) -> Result<(Value, Vec<Asset>, bool), String> {
    let e = ext.to_ascii_lowercase();
    match e.as_str() {
        "ufdata" => Ok((serde_json::from_slice(bytes).map_err(|e| format!("Invalid UFData project: {e}"))?, Vec::new(), false)),
        "ust" => Ok((parse_ust(bytes, filename, project_name)?, Vec::new(), false)),
        "ustx" => Ok((super::ustx::parse_ustx(bytes, project_name)?, Vec::new(), false)),
        "vsqx" => Ok((parse_vsqx(bytes, project_name)?, Vec::new(), false)),
        "vsq" | "mid" | "midi" => {
            if bytes.windows(8).any(|w| w == b"DM:0000:") || bytes.windows(13).any(|w| w == b"VOCALOID MIDI") {
                Ok((parse_vsq_text(bytes, project_name)?, Vec::new(), false))
            } else {
                let file = midi::parse_bytes(bytes)?;
                let mut tracks = Vec::new();
                for lane in file.tracks {
                    if lane.channel == Some(9) || lane.notes.is_empty() { continue; }
                    let mut notes = Vec::new();
                    for n in lane.notes {
                        notes.push(note(n.pitch, tick(n.onset), tick(n.onset + n.duration).max(tick(n.onset) + 1), n.lyrics.as_deref().unwrap_or("a"), None));
                    }
                    tracks.push(track(if lane.name.is_empty() { "Track" } else { &lane.name }, notes, None));
                }
                if tracks.is_empty() { tracks.push(track("Track 1", Vec::new(), None)); }
                let tempos = file.time.tempo.iter().map(|t| tempo(tick(t.position), t.bpm)).collect();
                let meters = file.time.meter.iter().map(|m| meter(m.index, m.numerator, m.denominator)).collect();
                Ok((document(project_name, tracks, tempos, meters), Vec::new(), false))
            }
        }
        "ccs" => Ok((parse_ccs(bytes, project_name)?, Vec::new(), false)),
        "s5p" => Ok((parse_s5p(bytes, project_name)?, Vec::new(), false)),
        "xml" | "musicxml" => Ok((parse_musicxml(bytes, project_name)?, Vec::new(), true)),
        "dv" => Ok((parse_dv(bytes, project_name)?, Vec::new(), false)),
        "tssln" => Ok((parse_tssln(bytes, project_name)?, Vec::new(), false)),
        "vpr" => {
            let entries = unzip(bytes)?;
            let (d, a) = parse_vpr_entries(&entries, path, vocals_only)?;
            Ok((d, a, false))
        }
        "zip" | "mxl" => {
            let entries = unzip(bytes)?;
            parse_archive_entries(entries, path, vocals_only)
        }
        _ => Err(format!("Unsupported project format: .{e}")),
    }
}
fn parse_archive_entries(entries: Vec<ZipEntry>, path: &Path, vocals_only: bool) -> Result<(Value, Vec<Asset>, bool), String> {
    let archive_name = stem(path);
    let find = |p: &str| entries.iter().find(|e| e.name.eq_ignore_ascii_case(p));
    if find("META-INF/container.xml").is_some() {
        let container = parse_xml(&decode_text(&find("META-INF/container.xml").unwrap().data)?)?;
        let mut roots = Vec::new(); container.descendants("rootfile", &mut roots);
        let root = roots.iter().find(|r| r.attr("media-type") == Some("application/vnd.recordare.musicxml+xml")).or_else(|| roots.first()).ok_or("Invalid compressed MusicXML rootfile")?;
        let name = root.attr("full-path").ok_or("Invalid compressed MusicXML rootfile")?;
        let e = find(name).ok_or("Invalid compressed MusicXML rootfile")?;
        return Ok((parse_musicxml(&e.data, &archive_name)?, Vec::new(), true));
    }
    if find("project/sequence.json").is_some() {
        let (d, a) = parse_vpr_entries(&entries, path, vocals_only)?;
        return Ok((d, a, false));
    }
    if find("ppsf.json").is_some() {
        return Ok((parse_ppsf(&entries, &archive_name)?, Vec::new(), false));
    }
    let exts = ["ust","ustx","vsqx","vpr","vsq","mid","midi","ccs","xml","musicxml","s5p","dv","ppsf","tssln","ufdata","mxl"];
    let projects: Vec<&ZipEntry> = entries.iter().filter(|e| exts.contains(&e.name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str())).collect();
    if projects.is_empty() { return Err("The archive does not contain a supported singing project".into()); }
    let all_ust = projects.iter().all(|e| e.name.to_ascii_lowercase().ends_with(".ust"));
    let all_xml = projects.iter().all(|e| { let l = e.name.to_ascii_lowercase(); l.ends_with(".xml") || l.ends_with(".musicxml") });
    if projects.len() > 1 && (all_ust || all_xml) {
        let mut projects = projects; projects.sort_by(|a,b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        let mut tracks_all = Vec::new(); let mut tempos = Vec::new(); let mut meters = Vec::new();
        for e in projects {
            let pstem = e.name.rsplit('/').next().unwrap_or(&e.name).rsplit_once('.').map(|x| x.0).unwrap_or("Track").to_string();
            let mut d = if all_ust { parse_ust(&e.data, &pstem, &archive_name)? } else { parse_musicxml(&e.data, &archive_name)? };
            let proj = d.get_mut("project").unwrap();
            if let Some(ts) = proj.get_mut("tracks").and_then(|v| v.as_array_mut()) {
                for t in ts { let old = t["name"].as_str().unwrap_or("").to_string(); let prefix = format!("{}_{}_", archive_name, tracks_all.len()+1); let new = old.strip_prefix(&prefix).unwrap_or(&old).to_string(); t["name"] = json!(new); tracks_all.push(t.clone()); }
            }
            if tempos.is_empty() { if let Some(x) = proj.get("tempos").and_then(|v| v.as_array()) { tempos = x.clone(); } }
            if meters.is_empty() { if let Some(x) = proj.get("timeSignatures").and_then(|v| v.as_array()) { meters = x.clone(); } }
        }
        if tempos.is_empty() { tempos = default_tempo(); } if meters.is_empty() { meters = default_meter(); }
        return Ok((document(&archive_name, tracks_all, tempos, meters), Vec::new(), all_xml));
    }
    if projects.len() != 1 { return Err("The archive must contain exactly one singing project".into()); }
    let e = projects[0];
    let inner = e.name.rsplit('/').next().unwrap_or(&e.name);
    let inner_stem = inner.rsplit_once('.').map(|x| x.0).unwrap_or(inner);
    let inner_ext = inner.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let pname = if inner_ext == "ust" { inner_stem.to_string() } else { archive_name.clone() };
    let (mut d, mut assets, _mx) = parse_single_bytes(&inner_ext, &e.data, inner_stem, path, &pname, vocals_only)?;
    if inner_ext == "vpr" { if let Some(p) = d.get_mut("project") { if p.get("name").and_then(|v| v.as_str()).is_some_and(|s| s.is_empty() || s == "project" || s == archive_name) {} } }
    if inner_ext == "ust" {
        // Track name matches the UST file stem, as in the original converter.
        if let Some(t) = d.pointer_mut("/project/tracks/0") { t["name"] = json!(inner_stem); }
    }
    // Embedded VPR in outer archive can have audio assets; point to outer entries during extraction later.
    if inner_ext == "vpr" { assets.clear(); }
    Ok((d, assets, false))
}

pub struct NativeParsed { pub data: Value, pub assets: Vec<Asset>, pub musicxml: bool }

pub fn parse_path(path: &Path, vocals_only: bool) -> Result<NativeParsed, String> {
    let bytes = read(path)?;
    let project_name = stem(path);
    let e = ext(path);
    let (data, assets, musicxml) = if bytes.starts_with(b"PK") && !matches!(e.as_str(), "vpr" | "mxl" | "zip") && matches!(e.as_str(), "ust" | "musicxml") {
        let entries = unzip(&bytes)?;
        parse_archive_entries(entries, path, vocals_only)?
    } else if matches!(e.as_str(), "mxl") || (bytes.starts_with(b"PK") && matches!(e.as_str(), "zip")) {
        let entries = unzip(&bytes)?;
        parse_archive_entries(entries, path, vocals_only)?
    } else if bytes.starts_with(b"PK") && e != "vpr" {
        // Some .ust/.musicxml files are ZIP archives.
        let entries = unzip(&bytes)?;
        parse_archive_entries(entries, path, vocals_only)?
    } else {
        parse_single_bytes(&e, &bytes, &project_name, path, &project_name, vocals_only)?
    };
    Ok(NativeParsed { data, assets, musicxml })
}

pub fn extract_assets(source: &Path, destination: &Path, assets: &mut [Asset]) -> Result<PathBuf, String> {
    let bytes = read(source)?;
    let entries = if bytes.starts_with(b"PK") { unzip(&bytes)? } else { return Err("The project does not contain archived audio".into()); };
    let folder = destination.join(format!("VokalEdit-import-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]));
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let mut total = 0usize;
    for (i, asset) in assets.iter_mut().enumerate() {
        let entry_name = asset.entry.as_deref().ok_or("Archived audio entry is missing")?;
        let entry = entries.iter().find(|e| e.name.eq_ignore_ascii_case(entry_name)).ok_or_else(|| format!("Archived audio entry does not exist: {entry_name}"))?;
        total += entry.data.len(); if total > 1024*1024*1024 { return Err("Extracted audio exceeds 1 GiB".into()); }
        let original = asset.name.as_deref().unwrap_or(entry_name.rsplit('/').next().unwrap_or("audio"));
        let base: String = original.replace('\\', "/").rsplit('/').next().unwrap_or("audio").chars().map(|c| if matches!(c, '<'|'>'|':'|'"'|'|'|'?'|'*') || c.is_control() { '_' } else { c }).collect();
        let out = folder.join(format!("{}-{}", i+1, if base.is_empty() { "audio" } else { &base }));
        std::fs::write(&out, &entry.data).map_err(|e| e.to_string())?;
        asset.path = Some(out);
    }
    Ok(folder)
}

// ---------- writers (UfData -> formats) ----------
fn sval(v: &Value, k: &str) -> String { v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string() }
fn inum(v: &Value, k: &str, d: i64) -> i64 { v.get(k).and_then(|x| x.as_i64()).or_else(|| v.get(k).and_then(|x| x.as_f64()).map(|f| f as i64)).unwrap_or(d) }
fn fnum(v: &Value, k: &str, d: f64) -> f64 { v.get(k).and_then(|x| x.as_f64()).unwrap_or(d) }
fn safe_name(s: &str) -> String { s.chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c }).collect() }
fn parts(doc: &Value) -> (&Value, Vec<Value>, Vec<Value>, Vec<Value>) {
    let p = doc.get("project").unwrap_or(doc);
    (p, p.get("tracks").and_then(|v| v.as_array()).cloned().unwrap_or_default(), p.get("tempos").and_then(|v| v.as_array()).cloned().unwrap_or_default(), p.get("timeSignatures").and_then(|v| v.as_array()).cloned().unwrap_or_default())
}
fn notes_of(t: &Value) -> Vec<Value> { t.get("notes").and_then(|v| v.as_array()).cloned().unwrap_or_default() }
include!("native_part4.rs");
