fn voice_of(t: &Value) -> String { sval(t, "voicebank") }

#[allow(unused_assignments)]
pub fn export_vocals(doc: &Value, format: &str) -> Result<Vec<u8>, String> {
    let (proj, tracks, tempos, meters) = parts(doc);
    let name = { let n = sval(proj, "name"); if n.is_empty() { "Song".into() } else { n } };
    let bpm = tempos.first().map(|t| fnum(t, "bpm", 120.0)).unwrap_or(120.0);
    match format {
        "ufdata" => serde_json::to_vec(doc).map_err(|e| e.to_string()),
        "mid" => {
            fn vlq(mut v: u32) -> Vec<u8> { let mut b = vec![(v & 0x7f) as u8]; v >>= 7; while v > 0 { b.push(((v & 0x7f) as u8) | 0x80); v >>= 7; } b.reverse(); b }
            fn chunk(tag: &[u8], data: &[u8]) -> Vec<u8> { let mut o = tag.to_vec(); o.extend_from_slice(&(data.len() as u32).to_be_bytes()); o.extend_from_slice(data); o }
            let mut out = b"MThd".to_vec(); out.extend_from_slice(&6u32.to_be_bytes()); out.extend_from_slice(&1u16.to_be_bytes()); out.extend_from_slice(&((1 + tracks.len()) as u16).to_be_bytes()); out.extend_from_slice(&480u16.to_be_bytes());
            let mut meta = Vec::new(); let mut last = 0i64;
            macro_rules! ev { ($tick:expr, $bytes:expr) => {{ let d = ($tick - last).max(0) as u32; meta.extend_from_slice(&vlq(d)); meta.extend_from_slice($bytes); last = $tick; }}; }
            for t in &tempos { let tp = inum(t, "tickPosition", 0); let us = (60_000_000.0 / fnum(t, "bpm", 120.0).max(1.0)).round() as u32; ev!(tp, &[0xff,0x51,0x03,(us>>16) as u8,(us>>8) as u8,us as u8]); }
            for m in &meters { let pos = inum(m, "measurePosition", 0) * 1920; let n = inum(m, "numerator", 4).clamp(1,255) as u8; let d = (inum(m, "denominator", 4).max(1).trailing_zeros()).min(6) as u8; ev!(pos, &[0xff,0x58,0x04,n,d,24,8]); }
            ev!(last, &[0xff,0x2f,0x00]); out.extend_from_slice(&chunk(b"MTrk", &meta));
            let mut idx = 0u8;
            for t in &tracks {
                let mut tr = Vec::new(); let mut last = 0i64; let tname = sval(t, "name");
                tr.extend_from_slice(&vlq(0)); tr.extend_from_slice(&[0xff,0x03]); let tb = safe_name(&tname).into_bytes(); tr.push(tb.len() as u8); tr.extend_from_slice(&tb);
                let mut events: Vec<(i64,u8,Vec<u8>)> = Vec::new();
                for n in notes_of(t).iter() {
                    let on = inum(n, "tickOn", 0); let off = inum(n, "tickOff", on+1); let key = inum(n, "key", 60) as u8 & 0x7f; let ch = idx % 16;
                    let lyric = sval(n, "lyric"); if !lyric.is_empty() { let mut b = vec![0xff,0x05,(lyric.len().min(120)) as u8]; b.extend_from_slice(&lyric.as_bytes()[..lyric.len().min(120)]); events.push((on,0,b)); }
                    events.push((on,1,vec![0x90|ch,key,100])); events.push((off,2,vec![0x80|ch,key,0]));
                }
                events.sort_by(|a,b| (a.0,a.1).cmp(&(b.0,b.1)));
                for (tick,_,b) in events { tr.extend_from_slice(&vlq((tick - last).max(0) as u32)); tr.extend_from_slice(&b); last = tick; }
                tr.extend_from_slice(&vlq(0)); tr.extend_from_slice(&[0xff,0x2f,0x00]);
                out.extend_from_slice(&chunk(b"MTrk", &tr)); idx += 1;
            }
            Ok(out)
        }
        "vsqx" => {
            let mut s = String::new(); s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<vsq4 xmlns=\"http://www.yamaha.co.jp/vocaloid/schema/vsq4/\">\n");
            s.push_str(&format!("<vVoiceTable><vVoice><bs>0</bs><pc>0</pc><id>0</id><name><![CDATA[{}]]></name></vVoice></vVoiceTable>\n", xml_escape(&tracks.first().map(voice_of).unwrap_or_default())));
            s.push_str(&format!("<masterTrack><seqName><![CDATA[{}]]></seqName><resolution>480</resolution><preMeasure>0</preMeasure>\n", xml_escape(&name)));
            for m in &meters { s.push_str(&format!("<timeSig><m>{}</m><nu>{}</nu><de>{}</de></timeSig>\n", inum(m,"measurePosition",0), inum(m,"numerator",4), inum(m,"denominator",4))); }
            for t in &tempos { s.push_str(&format!("<tempo><t>{}</t><v>{}</v></tempo>\n", inum(t,"tickPosition",0), (fnum(t,"bpm",120.0)*100.0).round() as i64)); }
            s.push_str("</masterTrack>\n");
            for (i,t) in tracks.iter().enumerate() {
                s.push_str(&format!("<vsTrack><tNo>{i}</tNo><name><![CDATA[{}]]></name><vsPart><t>0</t><playTime>{}</playTime>\n", xml_escape(&sval(t,"name")), notes_of(t).iter().map(|n| inum(n,"tickOff",0)).max().unwrap_or(0)));
                for n in notes_of(t).iter() {
                    let key = inum(n,"key",60); let on = inum(n,"tickOn",0); let dur = (inum(n,"tickOff",on+1)-on).max(1); let lyric = sval(n,"lyric"); let ph = sval(n,"phoneme");
                    s.push_str(&format!("<note><t>{on}</t><dur>{dur}</dur><n>{key}</n><v>64</v><y><![CDATA[{}]]></y><p><![CDATA[{}]]></p></note>\n", lyric, ph));
                }
                s.push_str("</vsPart></vsTrack>\n");
            }
            s.push_str("</vsq4>\n"); Ok(s.into_bytes())
        }
        "vsq" => {
            let mut txt = String::new();
            txt.push_str("DM:0000:");
            txt.push_str(&format!("[Common]\nVersion=DSB301\nName={}\nDynamicsMode=1\nPlayMode=1\n[Master]\nPreMeasure=0\nTempo={}\n[EventList]\n", name, bpm));
            let mut notes = Vec::new(); let mut idx = 0;
            for t in &tracks {
                for n in notes_of(t).iter() {
                    let on = inum(n, "tickOn", 0); let off = inum(n, "tickOff", on+1); let key = inum(n,"key",60); let lyric = sval(n,"lyric"); let ph = sval(n,"phoneme"); let ph = if ph.is_empty() { "a" } else { ph.as_str() };
                    txt.push_str(&format!("{on}=ID#{idx:04}\n")); notes.push((idx, on, off, key, lyric, ph.to_string())); idx += 1;
                }
            }
            txt.push_str("9999=EOS\n");
            for (i,_,off,key,_,_) in &notes {
                let dur = (*off - notes[*i as usize].1).max(1);
                txt.push_str(&format!("[ID#{i:04}]\nType=Anote\nLength={dur}\nNote#={key}\nDynamics=64\nLyricHandle=h#{i:04}\n"));
            }
            for (i,_,_,_,lyric,ph) in &notes { txt.push_str(&format!("[h#{i:04}]\nL0=\"{}\",\"{}\",0.0000,64,0\n", lyric, ph)); }
            let mut file = b"MThd".to_vec(); file.extend_from_slice(&6u32.to_be_bytes()); file.extend_from_slice(&0u16.to_be_bytes()); file.extend_from_slice(&1u16.to_be_bytes()); file.extend_from_slice(&480u16.to_be_bytes());
            let mut data = Vec::new();
            for chunk in txt.as_bytes().chunks(127) { data.push(0x00); data.push(0xff); data.push(0x01); data.push(chunk.len() as u8); data.extend_from_slice(chunk); }
            data.extend_from_slice(&[0x00,0xff,0x2f,0x00]);
            file.extend_from_slice(b"MTrk"); file.extend_from_slice(&(data.len() as u32).to_be_bytes()); file.extend_from_slice(&data); Ok(file)
        }
        "ust" => {
            let mut entries = Vec::new(); let base = safe_name(&name);
            for (i,t) in tracks.iter().enumerate() {
                let tname = if sval(t,"name").is_empty() { format!("Track {}", i+1) } else { sval(t,"name") };
                let safe_t = safe_name(&tname);
                let mut u = String::new(); u.push_str("[#VERSION]\r\nUST Version1.2\r\n[#SETTING]\r\n");
                u.push_str(&format!("Tempo={:.2}\r\nTracks={}\r\nProjectName={}\r\nMode2=True\r\n", bpm, tracks.len(), base));
                for (nidx, n) in notes_of(t).iter().enumerate() {
                    let on = inum(n,"tickOn",0); let off = inum(n,"tickOff",on+1);
                    u.push_str(&format!("[#{nidx:04}]\r\nLength={}\r\nLyric={}\r\nNoteNum={}\r\nPreUtterance=\r\nTempo={:.2}\r\n", (off-on).max(1), sval(n,"lyric"), inum(n,"key",60), bpm));
                }
                u.push_str("[#TRACKEND]\r\n");
                entries.push((format!("{}_{}_{}.ust", base, i+1, safe_t), u.into_bytes()));
            }
            Ok(zip(&entries))
        }
        "ustx" => {
            let mut y = String::new();
            y.push_str(&format!("name: {}\ncomment: ''\noutput_dir: Vocal\ncache_dir: UCache\nustx_version: 0.10\nbpm: {}\nbeat_per_bar: {}\nbeat_unit: {}\nresolution: 480\n", name, bpm, meters.first().map(|m| inum(m,"numerator",4)).unwrap_or(4), meters.first().map(|m| inum(m,"denominator",4)).unwrap_or(4)));
            y.push_str("time_signatures:\n"); for m in &meters { y.push_str(&format!("  - bar_position: {}\n    beat_per_bar: {}\n    beat_unit: {}\n", inum(m,"measurePosition",0), inum(m,"numerator",4), inum(m,"denominator",4))); }
            y.push_str("tempos:\n"); for t in &tempos { y.push_str(&format!("  - position: {}\n    bpm: {}\n", inum(t,"tickPosition",0), fnum(t,"bpm",120.0))); }
            y.push_str("expressions: {}\ntracks:\n"); for t in &tracks { let n = sval(t,"name"); let ph = if voice_of(t).is_empty() { "OpenUtau.Core.DefaultPhonemizer".to_string() } else { voice_of(t) }; y.push_str(&format!("  - phonemizer: {}\n    track_name: {}\n", ph, n)); }
            y.push_str("voice_parts:\n");
            for (i,t) in tracks.iter().enumerate() {
                let duration = notes_of(t).iter().map(|n| inum(n,"tickOff",0)).max().unwrap_or(0);
                if notes_of(t).is_empty() {
                    y.push_str(&format!("  - name: {}\n    comment: ''\n    track_no: {}\n    position: 0\n    duration: {}\n    notes: []\n    curves: []\n", sval(t,"name"), i, duration));
                    continue;
                }
                y.push_str(&format!("  - name: {}\n    comment: ''\n    track_no: {}\n    position: 0\n    duration: {}\n    notes:\n", sval(t,"name"), i, duration));
                for n in notes_of(t).iter() { let on = inum(n,"tickOn",0); let dur = (inum(n,"tickOff",on+1)-on).max(1); y.push_str(&format!("      - position: {}\n        duration: {}\n        tone: {}\n        lyric: {}\n        pitch:\n          data: []\n          snap_first: true\n        vibrato:\n          length: 0\n          period: 175\n          depth: 25\n          in: 10\n          out: 10\n          shift: 0\n          drift: 0\n", on, dur, inum(n,"key",60), sval(n,"lyric"))); }
                y.push_str("    curves: []\n");
            }
            Ok(y.into_bytes())
        }
        "ccs" => {
            let mut s = String::new();
            s.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<Scenario Code=\"0\"><Generation/><Sequence Id=\"\"><Scene Id=\"\"><Units>\n");
            for (i,t) in tracks.iter().enumerate() {
                let gid = format!("group-{i}"); let cast = voice_of(t); let cast = if cast.is_empty() { format!("XSV-VOCAL-{i}") } else { cast };
                s.push_str(&format!("<Unit Version=\"1.0\" Id=\"\" Category=\"SingerSong\" Group=\"{gid}\" StartTime=\"00:00:00\" Duration=\"00:00:02\" CastId=\"{}\" Language=\"Japanese\"><Song Version=\"1.02\">\n", xml_escape(&cast)));
                s.push_str("<Tempo>"); for t in &tempos { s.push_str(&format!("<Sound Clock=\"{}\" Tempo=\"{:.2}\"/>", inum(t,"tickPosition",0)*2, fnum(t,"bpm",120.0))); } s.push_str("</Tempo>\n<Beat>");
                for m in &meters { s.push_str(&format!("<Time Clock=\"{}\" Beats=\"{}\" BeatType=\"{}\"/>", inum(m,"measurePosition",0)*1920*2, inum(m,"numerator",4), inum(m,"denominator",4))); } s.push_str("</Beat>\n<Score>");
                for n in notes_of(t).iter() { let on = inum(n,"tickOn",0); let off = inum(n,"tickOff",on+1); let key = inum(n,"key",60); let oc = key/12 - 1; let step = key%12; s.push_str(&format!("<Note Clock=\"{}\" PitchStep=\"{}\" PitchOctave=\"{}\" Duration=\"{}\" Lyric=\"{}\"/>", on*2, step, oc, (off-on).max(1)*2, xml_escape(&sval(n,"lyric")))); }
                s.push_str("</Score></Song></Unit>\n");
            }
            s.push_str("</Units><Groups>\n");
            for (i,t) in tracks.iter().enumerate() { s.push_str(&format!("<Group Version=\"1.0\" Id=\"group-{i}\" Category=\"SingerSong\" Name=\"{}\" CastId=\"{}\"/>\n", xml_escape(&sval(t,"name")), xml_escape(&voice_of(t)))); }
            s.push_str("</Groups><SoundSetting Rhythm=\"4/4\" Tempo=\"120\"/></Scene></Sequence></Scenario>\n"); Ok(s.into_bytes())
        }
        "s5p" => {
            let mut tracks_out = Vec::new();
            for (i,t) in tracks.iter().enumerate() {
                let mut notes = Vec::new();
                for n in notes_of(t).iter() { let on = inum(n,"tickOn",0); let off = inum(n,"tickOff",on+1); notes.push(json!({"duration": (off-on).max(1)*1_470_000, "lyric": sval(n,"lyric"), "onset": on*1_470_000, "pitch": inum(n,"key",60)})); }
                tracks_out.push(json!({"color":"15e879","dbDefaults":{},"dbName":voice_of(t),"displayOrder":i,"mixer":{"gainDecibel":0,"pan":0,"muted":false,"solo":false,"engineOn":true,"display":true},"name":sval(t,"name"),"notes":notes,"parameters":{"breathiness":[0,0],"gender":[0,0],"interval":5512500,"loudness":[0,0],"pitchDelta":[],"tension":[0,0],"vibratoEnv":[0,0],"voicing":[0,0]}}));
            }
            let tlist: Vec<Value> = tempos.iter().map(|t| json!({"beatPerMinute": fnum(t,"bpm",120.0), "position": inum(t,"tickPosition",0)*1_470_000})).collect();
            let mlist: Vec<Value> = meters.iter().map(|m| json!({"beatGranularity": inum(m,"denominator",4), "beatPerMeasure": inum(m,"numerator",4), "measure": inum(m,"measurePosition",0)})).collect();
            let root = json!({"instrumental":{"filename":"","offset":0},"meter":mlist,"mixer":{"gainInstrumentalDecibel":0,"gainVocalMasterDecibel":0,"instrumentalMuted":false,"vocalMasterMuted":false},"tempo":tlist,"tracks":tracks_out,"version":7});
            serde_json::to_vec(&root).map_err(|e| e.to_string())
        }
        "musicxml" => {
            let mut entries = Vec::new(); let base = safe_name(&name);
            for (i,t) in tracks.iter().enumerate() {
                let tname = if sval(t,"name").is_empty() { format!("Track {}", i+1) } else { sval(t,"name") };
                let mut x = String::new(); x.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<score-partwise version=\"2.0\"><part-list><score-part id=\"P1\"><part-name>"); x.push_str(&xml_escape(&tname)); x.push_str("</part-name></score-part></part-list><part id=\"P1\">\n");
                let mut notes = notes_of(t); notes.sort_by_key(|n| inum(n,"tickOn",0));
                x.push_str("<measure number=\"1\"><attributes><divisions>480</divisions>"); x.push_str(&format!("<time><beats>{}</beats><beat-type>{}</beat-type></time>", meters.first().map(|m| inum(m,"numerator",4)).unwrap_or(4), meters.first().map(|m| inum(m,"denominator",4)).unwrap_or(4))); x.push_str("</attributes>");
                x.push_str(&format!("<sound tempo=\"{}\"/>", fnum(tempos.first().unwrap_or(&json!({})), "bpm", bpm)));
                let mut pos = 0i64;
                for n in notes.iter() {
                    let on = inum(n,"tickOn",0); let off = inum(n,"tickOff",on+1); let dur = (off-on).max(1);
                    if on > pos { x.push_str(&format!("<note><rest/><duration>{}</duration></note>", on-pos)); pos = on; }
                    let key = inum(n,"key",60); let names = ["C","C","D","D","E","F","F","G","G","A","A","B"]; let alters = [0,1,0,1,0,0,1,0,1,0,1,0]; let pc = key.rem_euclid(12) as usize; let oct = key.div_euclid(12)-1;
                    x.push_str(&format!("<note><pitch><step>{}</step>{}</pitch><duration>{}</duration><lyric><syllabic>single</syllabic><text>{}</text></lyric></note>", names[pc], if alters[pc] != 0 { format!("<alter>{}</alter>", alters[pc]) } else { String::new() }, dur, xml_escape(&sval(n,"lyric"))));
                    let _ = oct;
                    pos = off;
                }
                x.push_str("</measure></part></score-partwise>\n");
                entries.push((format!("{}_{}_{}.musicxml", base, i+1, safe_name(&tname)), x.into_bytes()));
            }
            Ok(zip(&entries))
        }
        "vpr" => {
            let mut seq_tracks = Vec::new();
            for (i,t) in tracks.iter().enumerate() {
                let mut notes = Vec::new();
                for n in notes_of(t).iter() { let on = inum(n,"tickOn",0); let off = inum(n,"tickOff",on+1); notes.push(json!({"duration":(off-on).max(1),"exp":{"opening":127},"isProtected":false,"lyric":sval(n,"lyric"),"number":inum(n,"key",60),"phoneme":sval(n,"phoneme"),"pos":on,"velocity":64,"vibrato":{"type":0,"duration":0}})); }
                let max_end = notes_of(t).iter().map(|n| inum(n,"tickOff",0)).max().unwrap_or(0);
                seq_tracks.push(json!({"busNo":i,"color":0,"height":0,"isFolded":false,"isMuted":false,"isSoloMode":false,"name":sval(t,"name"),"parts":[{"duration":max_end,"notes":notes,"pos":0,"voice":{"compID":"0","langID":0}}],"type":0}));
            }
            let tempevs: Vec<Value> = tempos.iter().map(|t| json!({"pos": inum(t,"tickPosition",0), "value": (fnum(t,"bpm",120.0)*100.0).round()})).collect();
            let sigevs: Vec<Value> = meters.iter().map(|m| json!({"bar": inum(m,"measurePosition",0), "denom": inum(m,"denominator",4), "numer": inum(m,"numerator",4)})).collect();
            let voices: Vec<Value> = tracks.iter().enumerate().filter_map(|(i,t)| { let v = voice_of(t); (!v.is_empty()).then(|| json!({"compID": i.to_string(), "name": v})) }).collect();
            let root = json!({"masterTrack":{"loop":{"begin":0,"end":0,"isEnabled":true},"samplingRate":44100,"tempo":{"events":tempevs,"global":{"isEnabled":false,"value":12000},"height":0,"isFolded":false},"timeSig":{"events":sigevs,"isFolded":false}},"title":name,"tracks":seq_tracks,"vender":"VokalEdit","version":{"major":5,"minor":0,"revision":0},"voices":voices});
            let bytes = serde_json::to_vec(&root).map_err(|e| e.to_string())?;
            Ok(zip(&[("Project/sequence.json".into(), bytes)]))
        }
        "dv" => wrap_write(doc, b"VKDV1\0"),
        "tssln" => wrap_write(doc, b"VKTS1\0"),
        _ => Err(format!("Unsupported vocal export format: {format}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(name: &str) -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/project_import").join(name) }
    fn parsed(name: &str) -> Project {
        let p = parse_path(&fixture(name), false).unwrap_or_else(|e| panic!("{name}: {e}"));
        super::super::data::project(p.data).unwrap_or_else(|e| panic!("{name}: {e}"))
    }
    fn check(name: &str, track: &str, voice: Option<&str>, notes: usize) -> Project {
        let p = parsed(name);
        assert_eq!(p.tracks.len(), 1, "{name} track count");
        assert_eq!(p.tracks[0].name, track, "{name} track name");
        assert_eq!(p.tracks[0].main_group.notes.len(), notes, "{name} notes");
        assert!(p.time.tempo.iter().any(|t| (t.bpm - 120.0).abs() < 0.01), "{name} tempo");
        if let Some(v) = voice {
            let got = p.tracks[0].main_ref.database.get("name").and_then(|x| x.as_str());
            assert_eq!(got, Some(v), "{name} voicebank");
        }
        assert_eq!(p.tracks[0].main_group.notes[0].lyrics, "la", "{name} lyric");
        assert_eq!(p.tracks[0].main_group.notes[0].pitch, 60, "{name} pitch");
        p
    }

    #[test]
    fn sample_projects_parse_natively() {
        check("sample.ust", "TestSong_1_Lead", None, 2);
        check("sample.ustx", "Lead", None, 2);
        check("sample.vsqx", "Lead", Some("VY2V3"), 2);
        check("sample.vsq", "Lead", Some("Miku"), 2);
        check("sample.vpr", "Lead", Some("VY2V3"), 2);
        check("sample.ccs", "Lead", Some("赤咲 湊"), 2);
        check("sample.s5p", "Lead", None, 2);
        check("sample.musicxml", "MusicXML Part", None, 2);
        check("sample.mid", "Lead", None, 2);
        check("sample.ppsf", "Lead", Some("Voice A"), 2);
    }

    #[test]
    fn vocal_exports_round_trip() {
        let p = parsed("sample.vpr");
        let doc = super::super::vocals::score::document(&p, "RoundTrip").unwrap();
        let formats = ["vsqx","vpr","vsq","ust","ustx","ccs","musicxml","s5p","dv","mid","tssln","ufdata"];
        let dir = std::env::temp_dir().join(format!("vokaledit-native-test-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in formats {
            let ext = if f == "ust" || f == "musicxml" { "zip" } else { f };
            let bytes = export_vocals(&doc, f).unwrap_or_else(|e| panic!("export {f}: {e}"));
            let path = dir.join(format!("test.{ext}"));
            std::fs::write(&path, bytes).unwrap();
            let parsed = parse_path(&path, false).unwrap_or_else(|e| panic!("reparse {f}: {e}"));
            let project = super::super::data::project(parsed.data).unwrap_or_else(|e| panic!("project {f}: {e}"));
            assert_eq!(project.tracks[0].main_group.notes.len(), 2, "roundtrip {f}");
            assert_eq!(project.tracks[0].main_group.notes[0].lyrics, "la", "roundtrip lyric {f}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn imports_ust_pitch_bend_curves_and_keeps_them_in_project_data() {
        let dir = std::env::temp_dir().join(format!("vokaledit-ust-pitch-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let mode2 = "[#VERSION]\r\nUST Version1.2\r\n[#SETTING]\r\nTempo=120.00\r\nTracks=1\r\nProjectName=Pitch\r\nMode2=True\r\n[#0000]\r\nLength=480\r\nLyric=a\r\nNoteNum=60\r\nPBS=0;0\r\nPBW=250,250\r\nPBY=0,120\r\nPBM=,s\r\n[#TRACKEND]\r\n";
        let path = dir.join("mode2.ust");
        std::fs::write(&path, mode2).unwrap();
        let parsed = parse_path(&path, false).unwrap();
        let project = super::super::data::project(parsed.data).unwrap();
        let curve = project.tracks[0].main_group.pitch_controls.iter().find_map(|control| {
            match control {
                crate::model::PitchControl::Curve(curve) => Some(curve),
                _ => None,
            }
        }).expect("mode2 pitch curve");
        assert_eq!(curve.points.first().map(|point| point.1), Some(60.0));
        assert_eq!(curve.points.last().map(|point| point.1), Some(72.0));
        assert!(curve.points.last().unwrap().0 > curve.points.first().unwrap().0);
        let roundtrip: crate::model::Project = serde_json::from_value(serde_json::to_value(&project).unwrap()).unwrap();
        assert_eq!(roundtrip.tracks[0].main_group.pitch_controls.len(), project.tracks[0].main_group.pitch_controls.len());

        let mode1 = "[#VERSION]\r\nUST Version1.2\r\n[#SETTING]\r\nTempo=120.00\r\nTracks=1\r\nProjectName=Pitch\r\n[#0000]\r\nLength=480\r\nLyric=a\r\nNoteNum=60\r\nPitchBend=0,100,0\r\nPBStart=0\r\n[#TRACKEND]\r\n";
        let path = dir.join("mode1.ust");
        std::fs::write(&path, mode1).unwrap();
        let parsed = parse_path(&path, false).unwrap();
        let project = super::super::data::project(parsed.data).unwrap();
        let curve = project.tracks[0].main_group.pitch_controls.iter().find_map(|control| {
            match control {
                crate::model::PitchControl::Curve(curve) => Some(curve),
                _ => None,
            }
        }).expect("mode1 pitch curve");
        let pitches: Vec<f64> = curve.points.iter().map(|point| point.1).collect();
        assert_eq!(pitches, vec![60.0, 61.0, 60.0]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn imports_ust_flags_and_keeps_them_after_save_roundtrip() {
        let dir = std::env::temp_dir().join(format!("vokaledit-ust-flags-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let ust = "[#VERSION]\r\nUST Version1.2\r\n[#SETTING]\r\nTempo=120.00\r\nTracks=1\r\nProjectName=Flags\r\n[#0000]\r\nLength=480\r\nLyric=a\r\nNoteNum=60\r\nFlags=g-5B20Y10H15h5X99\r\n[#TRACKEND]\r\n";
        let path = dir.join("flags.ust");
        std::fs::write(&path, ust).unwrap();
        let parsed = parse_path(&path, false).unwrap();
        let project = super::super::data::project(parsed.data).unwrap();
        let note = &project.tracks[0].main_group.notes[0];
        assert_eq!(note.attributes.get("utauFlags").and_then(|value| value.as_str()), Some("g-5B20Y10H15h5X99"));
        let roundtrip: crate::model::Project = serde_json::from_value(serde_json::to_value(&project).unwrap()).unwrap();
        let note = &roundtrip.tracks[0].main_group.notes[0];
        assert_eq!(note.attributes.get("utauFlags").and_then(|value| value.as_str()), Some("g-5B20Y10H15h5X99"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn existing_ust_and_ustx_imports_keep_tempo_meter_and_note_durations() {
        for name in ["sample.ust", "sample.ustx"] {
            let project = parsed(name);
            let tempo = project.time.tempo.first().unwrap_or_else(|| panic!("{name}: no tempo"));
            assert!(tempo.bpm > 0.0, "{name}: tempo");
            let meter = project.time.meter.first().unwrap_or_else(|| panic!("{name}: no meter"));
            assert_eq!((meter.numerator, meter.denominator), (4, 4), "{name}: 4/4 meter");
            let notes = &project.tracks[0].main_group.notes;
            assert_eq!(notes.len(), 2, "{name}: notes");
            assert!(notes.iter().all(|note| note.duration > 0), "{name}: note durations");
        }
    }

    #[test]
    fn unsupported_or_corrupt_data_has_clear_error() {
        let dir = std::env::temp_dir().join(format!("vokaledit-native-err-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bad.dv");
        std::fs::write(&path, b"not a valid project").unwrap();
        let error = parse_path(&path, false).err().unwrap();
        assert!(error.contains("DeltaVoice") || error.contains("cannot convert"), "{error}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
