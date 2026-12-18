fn parse_vsqx(bytes: &[u8], name: &str) -> Result<Value, String> {
    let xml = parse_xml(&decode_text(bytes)?)?;
    let mut voice = None;
    if let Some(table) = xml.child("vVoiceTable") { if let Some(v) = table.child("vVoice") { voice = v.child_text("name"); } }
    let mut tempos = Vec::new(); let mut meters = Vec::new();
    let mut pre_measure = 0i64; let mut resolution = 480i64;
    if let Some(master) = xml.child("masterTrack") {
        pre_measure = master.child_text("preMeasure").and_then(|v| v.parse().ok()).unwrap_or(0);
        resolution = master.child_text("resolution").and_then(|v| v.parse().ok()).unwrap_or(480);
        let shift = pre_measure * resolution * 4;
        for ts in master.kids("timeSig") {
            let m = ts.child_text("m").and_then(|v| v.parse().ok()).unwrap_or(0);
            let n = ts.child_text("nu").and_then(|v| v.parse().ok()).unwrap_or(4);
            let d = ts.child_text("de").and_then(|v| v.parse().ok()).unwrap_or(4);
            meters.push(meter(m, n, d));
        }
        for t in master.kids("tempo") {
            let pos = t.child_text("t").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
            let bpm = t.child_text("v").and_then(|v| v.parse::<f64>().ok()).unwrap_or(120.0) / 100.0;
            tempos.push(tempo((pos - shift).max(0), bpm));
        }
    }
    let shift = pre_measure * resolution * 4;
    let mut tracks = Vec::new();
    for vt in xml.kids("vsTrack") {
        let tname = vt.child_text("name").unwrap_or_else(|| "Track".into());
        let mut notes = Vec::new();
        for part in vt.kids("vsPart") {
            let pt = part.child_text("t").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
            for n in part.kids("note") {
                let t = n.child_text("t").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
                let dur = n.child_text("dur").and_then(|v| v.parse::<i64>().ok()).unwrap_or(480);
                let key = n.child_text("n").and_then(|v| v.parse::<i32>().ok()).unwrap_or(60);
                let lyric = n.child_text("y").unwrap_or_else(|| "a".into());
                let phoneme = n.child_text("p");
                let on = pt + t - shift;
                notes.push(note(key, on.max(0), (on + dur).max(0), &lyric, phoneme.as_deref().filter(|p| !p.is_empty())));
            }
        }
        tracks.push(track(&tname, notes, voice.clone()));
    }
    if tempos.is_empty() { tempos = default_tempo(); }
    if meters.is_empty() { meters = default_meter(); }
    Ok(document(name, tracks, tempos, meters))
}

// ---------- VSQ / VOCALOID MIDI ----------
fn midi_text_events(bytes: &[u8]) -> Result<String, String> {
    let (_, tracks) = midly::parse(bytes).map_err(|e| format!("Invalid MIDI file: {e}"))?;
    let mut out = Vec::new();
    for tr in tracks { let tr = tr.map_err(|e| format!("Invalid MIDI track: {e}"))?; for ev in tr { let ev = ev.map_err(|e| e.to_string())?; if let midly::TrackEventKind::Meta(midly::MetaMessage::Text(b)) = ev.kind { out.extend_from_slice(&b); } } }
    Ok(String::from_utf8_lossy(&out).into_owned())
}
fn parse_vsq_text(bytes: &[u8], name: &str) -> Result<Value, String> {
    let raw = midi_text_events(bytes)?;
    let mut text = String::new(); let mut rest = raw.as_str();
    while let Some(i) = rest.find("DM:") {
        text.push_str(&rest[..i]);
        let tail = &rest[i+3..];
        if tail.len() >= 5 && tail.as_bytes()[..4].iter().all(u8::is_ascii_digit) && tail.as_bytes()[4] == b':' { rest = &tail[5..]; }
        else { text.push_str("DM:"); rest = tail; }
    }
    text.push_str(rest);
    let text: String = text.chars().filter(|c| *c == '\n' || *c == '\r' || *c == '\t' || !c.is_control()).collect();
    let mut sections: BTreeMap<String, BTreeMap<String,String>> = BTreeMap::new();
    let mut sec = String::new();
    for raw in text.lines() {
        let line = raw.trim().trim_end_matches('\0');
        if line.starts_with('[') && line.ends_with(']') { sec = line[1..line.len()-1].to_string(); sections.entry(sec.clone()).or_default(); continue; }
        if let Some((k,v)) = line.split_once('=') { sections.entry(sec.clone()).or_default().insert(k.trim().to_string(), v.trim().to_string()); }
    }
    let track_name = sections.get("Common").and_then(|m| m.get("Name")).cloned().unwrap_or_else(|| "Lead".into());
    let mut voice = None;
    for (s, m) in &sections { if m.get("Type").map(String::as_str) == Some("Singer") || s.starts_with("h#") { if let Some(ids) = m.get("IDS") { voice = Some(ids.replace("$07010000", "").trim().to_string()); } } }
    let pre = sections.get("Master").and_then(|m| m.get("PreMeasure")).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let shift = pre * 480 * 4;
    let mut bpm = sections.get("Master").and_then(|m| m.get("Tempo")).and_then(|v| v.parse().ok());
    if bpm.is_none() { for m in sections.values() { if let Some(t) = m.get("Tempo").and_then(|v| v.parse::<f64>().ok()) { bpm = Some(t); } } }
    let mut notes = Vec::new();
    if let Some(events) = sections.get("EventList") {
        let mut entries: Vec<(i64,String)> = Vec::new();
        for (tick, v) in events { if let Ok(t) = tick.parse::<i64>() { if v.starts_with("ID#") { entries.push((t, v.clone())); } } }
        entries.sort_by_key(|e| e.0);
        for (pos, id) in entries {
            let Some(sec) = sections.get(&id) else { continue; };
            if sec.get("Type").map(String::as_str) != Some("Anote") { continue; }
            let len = sec.get("Length").and_then(|v| v.parse::<i64>().ok()).unwrap_or(480);
            let key = sec.get("Note#").and_then(|v| v.parse::<i32>().ok()).unwrap_or(60);
            let mut lyric = "a".to_string(); let mut phoneme = None;
            if let Some(h) = sec.get("LyricHandle") { if let Some(hm) = sections.get(h) { if let Some(v) = hm.get("L0") {
                let parts: Vec<&str> = v.split(',').collect();
                if let Some(x) = parts.first() { lyric = x.trim().trim_matches('"').to_string(); }
                if let Some(x) = parts.get(1) { let p = x.trim().trim_matches('"'); if !p.is_empty() { phoneme = Some(p.to_string()); } }
            } } }
            let on = (pos - shift).max(0);
            notes.push(note(key, on, on + len, &lyric, phoneme.as_deref()));
        }
    }
    let mut tempos = vec![tempo(0, bpm.unwrap_or(120.0))];
    if let Some(ev) = sections.get("Master") { if let Some(v) = ev.get("Tempo") { if let Ok(t) = v.parse::<f64>() { tempos[0] = tempo(0, t); } } }
    let mut meters = default_meter();
    if let Ok(file) = midi::parse_bytes(bytes) {
        if !file.time.tempo.is_empty() { tempos = file.time.tempo.iter().map(|t| tempo(tick(t.position), t.bpm)).collect(); }
        if !file.time.meter.is_empty() { meters = file.time.meter.iter().map(|m| meter(m.index, m.numerator, m.denominator)).collect(); }
    }
    Ok(document(name, vec![track(&track_name, notes, voice)], tempos, meters))
}

// ---------- CCS ----------
fn parse_ccs(bytes: &[u8], name: &str) -> Result<Value, String> {
    let xml = parse_xml(&decode_text(bytes)?)?;
    let mut sources = BTreeMap::new();
    let mut ss = Vec::new(); xml.descendants("SoundSource", &mut ss);
    for s in ss { if let (Some(id), Some(n)) = (s.attr("Id"), s.attr("Name")) { sources.insert(id.to_string(), n.to_string()); } }
    let mut groups = BTreeMap::new(); let mut gs = Vec::new(); xml.descendants("Group", &mut gs);
    for g in gs { if let (Some(id), Some(n)) = (g.attr("Id"), g.attr("Name")) { groups.insert(id.to_string(), n.to_string()); } }
    let mut units = Vec::new(); xml.descendants("Unit", &mut units);
    let mut tracks = Vec::new(); let mut tempos = Vec::new(); let mut meters = Vec::new();
    let mut base: Option<i64> = None;
    // find first note clock to normalize pre-measure
    let mut all_notes: Vec<(&Xml, i64)> = Vec::new(); let mut score_refs: Vec<&Xml> = Vec::new();
    let mut unit_refs: Vec<(&Xml, &Xml)> = Vec::new();
    for u in &units {
        if let Some(song) = u.child("Song") {
            if let Some(score) = song.child("Score") {
                unit_refs.push((u, score));
                for n in score.kids("Note") { let clock = n.attr("Clock").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0); all_notes.push((n, clock)); if base.is_none() { base = Some(clock); } }
            }
        }
    }
    let base = base.unwrap_or(0);
    for (u, score) in unit_refs {
        let group_id = u.attr("Group").unwrap_or("");
        let cast = u.attr("CastId").unwrap_or("");
        let tname = groups.get(group_id).cloned().unwrap_or_else(|| "Track".into());
        let voice = sources.get(cast).cloned().or_else(|| (!cast.is_empty()).then(|| cast.to_string()));
        let mut notes = Vec::new();
        for n in score.kids("Note") {
            let clock = n.attr("Clock").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
            let dur = n.attr("Duration").and_then(|v| v.parse::<i64>().ok()).unwrap_or(960);
            let step = n.attr("PitchStep").and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
            let oct = n.attr("PitchOctave").and_then(|v| v.parse::<i32>().ok()).unwrap_or(4);
            let lyric = n.attr("Lyric").unwrap_or("a");
            let on = ((clock - base) / 2).max(0); let d = (dur / 2).max(1);
            notes.push(note(12 * (oct + 1) + step, on, on + d, lyric, None));
        }
        tracks.push(track(&tname, notes, voice));
        if let Some(song) = u.child("Song") {
            if let Some(tp) = song.child("Tempo") { for s in tp.kids("Sound") {
                let clock = s.attr("Clock").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
                let bpm = s.attr("Tempo").and_then(|v| v.parse::<f64>().ok()).unwrap_or(120.0);
                tempos.push(tempo((clock / 2 - base / 2).max(0), bpm));
            } }
            if let Some(b) = song.child("Beat") { for t in b.kids("Time") {
                let clock = t.attr("Clock").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
                let beats = t.attr("Beats").and_then(|v| v.parse::<u32>().ok()).unwrap_or(4);
                let bt = t.attr("BeatType").and_then(|v| v.parse::<u32>().ok()).unwrap_or(4);
                meters.push(meter(((clock / 2 - base / 2).max(0) / 1920) as i32, beats, bt));
            } }
        }
    }
    if tempos.is_empty() { tempos = default_tempo(); } else { tempos.sort_by_key(|t| t["tickPosition"].as_i64().unwrap_or(0)); tempos.dedup_by_key(|t| t["tickPosition"].as_i64().unwrap_or(0)); }
    if meters.is_empty() { meters = default_meter(); }
    Ok(document(name, tracks, tempos, meters))
}

// ---------- S5P ----------
fn parse_s5p(bytes: &[u8], name: &str) -> Result<Value, String> {
    let root: Value = serde_json::from_slice(bytes).map_err(|e| format!("Invalid S5P project: {e}"))?;
    let scale = 1_470_000i64; // 705600000 / 480
    let tm = |v: i64| (v as i128 * 480 / 705_600_000) as i64;
    let mut tempos = Vec::new();
    for t in root.get("tempo").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        let pos = t.get("position").and_then(|v| v.as_i64()).unwrap_or(0);
        let bpm = t.get("beatPerMinute").and_then(|v| v.as_f64()).unwrap_or(120.0);
        tempos.push(tempo(tm(pos), bpm));
    }
    let mut meters = Vec::new();
    for m in root.get("meter").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        let measure = m.get("measure").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let num = m.get("beatPerMeasure").and_then(|v| v.as_u64()).unwrap_or(4) as u32;
        let den = m.get("beatGranularity").and_then(|v| v.as_u64()).unwrap_or(4) as u32;
        meters.push(meter(measure, num, den));
    }
    let mut tracks = Vec::new();
    for t in root.get("tracks").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        let tname = t.get("name").and_then(|v| v.as_str()).unwrap_or("Lead");
        let voice = t.get("singer").and_then(|v| v.as_str()).map(|s| s.to_string())
            .or_else(|| t.get("voicebank").and_then(|v| v.as_str()).map(|s| s.to_string()));
        let mut notes = Vec::new();
        for n in t.get("notes").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
            let on = tm(n.get("onset").and_then(|v| v.as_i64()).unwrap_or(0));
            let dur = tm(n.get("duration").and_then(|v| v.as_i64()).unwrap_or(0)).max(1);
            let key = n.get("pitch").and_then(|v| v.as_i64()).unwrap_or(60) as i32;
            let lyric = n.get("lyric").and_then(|v| v.as_str()).unwrap_or("a");
            notes.push(note(key, on, on + dur, lyric, n.get("phoneme").and_then(|v| v.as_str())));
        }
        tracks.push(track(tname, notes, voice));
    }
    let _ = scale;
    if tempos.is_empty() { tempos = default_tempo(); }
    if meters.is_empty() { meters = default_meter(); }
    Ok(document(name, tracks, tempos, meters))
}

// ---------- VPR ----------
fn parse_vpr_entries(entries: &[ZipEntry], path: &Path, vocals_only: bool) -> Result<(Value, Vec<Asset>), String> {
    let seq = entries.iter().find(|e| e.name.eq_ignore_ascii_case("project/sequence.json")).ok_or("VPR archive lacks Project/sequence.json")?;
    let root: Value = serde_json::from_slice(&seq.data).map_err(|e| format!("Invalid VPR sequence: {e}"))?;
    let name = root.get("title").and_then(|v| v.as_str()).unwrap_or_else(|| "").to_string();
    let name = if name.trim().is_empty() { stem(path) } else { name };
    let mut tempos = Vec::new(); let mut meters = Vec::new();
    if let Some(m) = root.get("masterTrack") {
        if let Some(ev) = m.pointer("/tempo/events").and_then(|v| v.as_array()) {
            for e in ev { tempos.push(tempo(e.get("pos").and_then(|v| v.as_i64()).unwrap_or(0), e.get("value").and_then(|v| v.as_f64()).unwrap_or(12000.0) / 100.0)); }
        }
        if let Some(ev) = m.pointer("/timeSig/events").and_then(|v| v.as_array()) {
            for e in ev { meters.push(meter(e.get("bar").and_then(|v| v.as_i64()).unwrap_or(0) as i32, e.get("numer").and_then(|v| v.as_u64()).unwrap_or(4) as u32, e.get("denom").and_then(|v| v.as_u64()).unwrap_or(4) as u32)); }
        }
    }
    let mut voices = BTreeMap::new();
    for v in root.get("voices").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        if let (Some(id), Some(n)) = (v.get("compID").and_then(|v| v.as_str()), v.get("name").and_then(|v| v.as_str())) { voices.insert(id.to_string(), n.to_string()); }
    }
    let mut tracks = Vec::new(); let mut assets = Vec::new();
    for t in root.get("tracks").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        let kind = t.get("type").and_then(|v| v.as_i64()).unwrap_or(0);
        if kind == 1 {
            if vocals_only { continue; }
            let tname = t.get("name").and_then(|v| v.as_str()).unwrap_or("Accompaniment");
            let muted = t.get("isMuted").and_then(|v| v.as_bool()).unwrap_or(false);
            for p in t.get("parts").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
                let Some(w) = p.get("wav") else { continue; };
                let file = w.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let entry = entries.iter().find(|e| e.name.eq_ignore_ascii_case(&format!("Project/Audio/{file}"))).ok_or_else(|| format!("VPR archive lacks audio: {file}"))?;
                let original = w.get("originalName").and_then(|v| v.as_str()).unwrap_or(file).to_string();
                let pos = p.get("pos").and_then(|v| v.as_i64()).unwrap_or(0);
                assets.push(Asset { track_name: tname.to_string(), onset_blick: (pos as i128 * 705_600_000i128 / 480) as i64, existing_group: None, path: None, region: p.get("region").cloned(), muted, entry: Some(entry.name.clone()), name: Some(original) });
            }
            continue;
        }
        let tname = t.get("name").and_then(|v| v.as_str()).unwrap_or("Track");
        let mut notes = Vec::new();
        for p in t.get("parts").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
            let comp = p.pointer("/voice/compID").and_then(|v| v.as_str()).and_then(|id| voices.get(id)).cloned();
            let _ = comp;
            for n in p.get("notes").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
                let on = n.get("pos").and_then(|v| v.as_i64()).unwrap_or(0);
                let dur = n.get("duration").and_then(|v| v.as_i64()).unwrap_or(480);
                let key = n.get("number").and_then(|v| v.as_i64()).unwrap_or(60) as i32;
                let lyric = n.get("lyric").and_then(|v| v.as_str()).unwrap_or("a");
                notes.push(note(key, on, on + dur, lyric, n.get("phoneme").and_then(|v| v.as_str())));
            }
        }
        let voice = root.get("tracks").and_then(|v| v.as_array()).and_then(|arr| arr.iter().find(|x| x.get("name").and_then(|v| v.as_str()) == Some(tname))).and_then(|t| t.pointer("/parts/0/voice/compID")).and_then(|v| v.as_str()).and_then(|id| voices.get(id)).cloned();
        tracks.push(track(tname, notes, voice));
    }
    if tempos.is_empty() { tempos = default_tempo(); }
    if meters.is_empty() { meters = default_meter(); }
    Ok((document(&name, tracks, tempos, meters), assets))
}

// ---------- MusicXML ----------
fn parse_musicxml(bytes: &[u8], _name: &str) -> Result<Value, String> {
    let text = decode_text(bytes)?;
    let xml = if let Ok(x) = parse_xml(&text) { x } else {
        // MusicXML can contain named entities; retry after removing DOCTYPE.
        let cleaned: String = text.lines().filter(|l| !l.trim_start().starts_with("<!DOCTYPE")).collect::<Vec<_>>().join("\n");
        parse_xml(&cleaned)?
    };
    let mut part_names = BTreeMap::new();
    if let Some(pl) = xml.child("part-list") { for sp in pl.kids("score-part") { if let Some(id) = sp.attr("id") { part_names.insert(id.to_string(), sp.child_text("part-name").unwrap_or_else(|| "MusicXML Part".into())); } } }
    let mut tempos = Vec::new(); let mut meters = Vec::new(); let mut tracks = Vec::new();
    for part in xml.kids("part") {
        let tname = part_names.get(part.attr("id").unwrap_or("")).cloned().unwrap_or_else(|| "MusicXML Part".into());
        let mut divisions = 1i64; let mut pos = 0i64; let mut notes = Vec::new();
        for m in part.kids("measure") {
            let mut measure_len = 0i64;
            for attr in m.kids("attributes") {
                if let Some(d) = attr.child_text("divisions").and_then(|v| v.parse::<i64>().ok()) { divisions = d.max(1); }
                if let Some(t) = attr.child("time") {
                    let n = t.child_text("beats").and_then(|v| v.parse::<u32>().ok()).unwrap_or(4);
                    let d = t.child_text("beat-type").and_then(|v| v.parse::<u32>().ok()).unwrap_or(4);
                    let measure_index = (pos / (divisions * 4 * n as i64 / d.max(1) as i64).max(1)) as i32;
                    meters.push(meter(measure_index, n, d));
                }
            }
            for snd in m.kids("sound") { if let Some(t) = snd.attr("tempo").and_then(|v| v.parse::<f64>().ok()) { tempos.push(tempo((pos * 480 / divisions.max(1)).max(0), t)); } }
            for d in m.kids("direction") { let mut tds = Vec::new(); d.descendants("metronome", &mut tds); for td in tds { if let Some(pm) = td.child_text("per-minute").and_then(|v| v.parse::<f64>().ok()) { tempos.push(tempo((pos * 480 / divisions.max(1)).max(0), pm)); } } }
            for n in m.kids("note") {
                if n.child("grace").is_some() { continue; }
                let dur = n.child_text("duration").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
                let ticks = dur * 480 / divisions.max(1);
                measure_len += ticks;
                if n.child("rest").is_some() { pos += ticks; continue; }
                let pitched = n.child("pitch").or_else(|| n.child("unpitched"));
                let key = if let Some(p) = pitched {
                    let step = p.child_text("step").unwrap_or_else(|| "C".into());
                    let alter = p.child_text("alter").and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
                    let oct = p.child_text("octave").and_then(|v| v.parse::<i32>().ok()).unwrap_or(4);
                    let base = match step.as_str() { "C"=>0, "D"=>2, "E"=>4, "F"=>5, "G"=>7, "A"=>9, "B"=>11, _=>0 };
                    12 * (oct + 1) + base + alter
                } else { 60 };
                let lyric = n.child("lyric").and_then(|l| l.child_text("text")).unwrap_or_else(|| "a".into());
                notes.push(note(key, pos, pos + ticks.max(1), &lyric, None));
                pos += ticks;
            }
            let _ = measure_len;
        }
        tracks.push(track(&tname, notes, None));
    }
    if tempos.is_empty() { tempos = default_tempo(); } else { tempos.sort_by_key(|t| t["tickPosition"].as_i64().unwrap_or(0)); tempos.dedup_by(|a,b| a["tickPosition"] == b["tickPosition"]); }
    if meters.is_empty() { meters = default_meter(); }
    Ok(document(_name, tracks, tempos, meters))
}

// ---------- PPSF ----------
include!("native_part3.rs");
