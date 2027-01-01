use crate::model::*;
use serde::Deserialize;

#[derive(Deserialize)]#[serde(rename_all="camelCase")]
struct Document {format_version:u32,project:Score}
#[derive(Deserialize)]#[serde(rename_all="camelCase")]
struct Score {name:String,tracks:Vec<Lane>,tempos:Vec<Speed>,time_signatures:Vec<Signature>,measure_prefix:i32,#[serde(default)] extra:std::collections::BTreeMap<String,serde_json::Value>}
#[derive(Deserialize)]
struct Lane {
    name: String,
    notes: Vec<SourceNote>,
    pitch: Option<Pitch>,
    #[serde(default)]
    instrument: bool,
    #[serde(default)]
    voicebank: Option<String>,
}
#[derive(Deserialize)]#[serde(rename_all="camelCase")]
struct SourceNote {
    key: i32,
    tick_on: i64,
    tick_off: i64,
    lyric: String,
    phoneme: Option<String>,
    #[serde(default)]
    dynamic: Option<f64>,
    #[serde(default)]
    dynamics: Vec<(i64, f64)>,
    #[serde(default)]
    articulations: Vec<String>,
    #[serde(default)]
    detune: f64,
    #[serde(default, rename = "pitchBend")]
    pitch_bend: Vec<(i64, f64)>,
    #[serde(default)]
    flags: Option<String>,
    #[serde(default)]
    preutterance: Option<f64>,
    #[serde(default)]
    voice_overlap: Option<f64>,
    #[serde(default)]
    prefix: Option<String>,
    #[serde(default)]
    suffix: Option<String>,
    #[serde(default)]
    utau_volume: Option<f64>,
    #[serde(default)]
    utau_pan: Option<f64>,
    #[serde(default)]
    utau_velocity: Option<f64>,
    #[serde(default)]
    utau_modulation: Option<f64>,
    #[serde(default)]
    utau_envelope: Option<serde_json::Value>,
    #[serde(default)]
    utau_imported_envelope: Option<serde_json::Value>,
    #[serde(default)]
    utau_raw_lines: Vec<String>,
}
#[derive(Deserialize)]#[serde(rename_all="camelCase")]
struct Speed {tick_position:i64,bpm:f64}
#[derive(Deserialize)]#[serde(rename_all="camelCase")]
struct Signature {measure_position:i32,numerator:u32,denominator:u32}
#[derive(Deserialize)]#[serde(rename_all="camelCase")]
struct Pitch {ticks:Vec<i64>,values:Vec<Option<f64>>,is_absolute:bool}
pub(super) fn blick(tick:i64)->Result<i64,String>{tick.checked_mul(QUARTER/480).ok_or("Imported project time is out of range".into())}

pub(super) fn project(value:serde_json::Value)->Result<Project,String> {
    let document:Document=serde_json::from_value(value).map_err(|e|format!("Invalid universal project data: {e}"))?;
    if document.format_version!=1{return Err("Unsupported UtaFormatix Data version".into());}
    let source=document.project;
    let mut p=Project::default();p.tracks.clear();
    if !source.extra.is_empty() { p.extra.extend(source.extra.clone()); }
    if !source.name.trim().is_empty() {
        p.render_config.insert("filename".into(), source.name.into());
    }

    let _measure_prefix=source.measure_prefix;
    p.time.tempo=source.tempos.into_iter().map(|s|Ok(Tempo{position:blick(s.tick_position)?,bpm:s.bpm,extra:Default::default()})).collect::<Result<_,String>>()?;
    p.time.meter=source.time_signatures.into_iter().map(|s|Meter{index:s.measure_position,numerator:s.numerator,denominator:s.denominator,extra:Default::default()}).collect();
    if p.time.tempo.is_empty(){p.time.tempo=TimeAxis::default().tempo;}
    if p.time.meter.is_empty(){p.time.meter=TimeAxis::default().meter;}
    for lane in source.tracks {
        let mut track=Track::new(p.tracks.len());track.name=lane.name;
        if let Some(voice) = lane.voicebank.filter(|v| !v.trim().is_empty()) {
            track.main_ref.database = serde_json::json!({
                "id": voice, "name": voice, "version": "0", "language": "", "phoneset": "", "backendType": ""
            });
            track.extra.insert("voicebankName".into(), voice.into());
        }
        if lane.instrument {
            track.instrument = Some(InstrumentTrack::default());
        }
        for n in lane.notes {
            if !(0..=127).contains(&n.key)||n.tick_off<=n.tick_on{return Err("The imported project contains invalid notes".into());}
            let start=blick(n.tick_on)?;let end=blick(n.tick_off)?;
            let mut note=Note::new(start,end.checked_sub(start).ok_or("Imported note duration is out of range")?,n.key);
            note.lyrics=n.lyric;note.phonemes=n.phoneme.unwrap_or_default();
            if !lane.instrument {
                super::musicxml::apply_vocal_dynamics(&mut track.main_group, &note, n.dynamic, &n.dynamics)?;
            }
            apply_expression(&mut note, n.dynamic, n.dynamics, n.articulations, n.detune)?;
            if !n.pitch_bend.is_empty() {
                apply_note_pitch(&mut track.main_group, &note, &n.pitch_bend)?;
                if let Some(snapshot) = imported_pitch_snapshot(&note, &n.pitch_bend)? {
                    note.attributes.insert(
                        crate::model::UTAU_IMPORTED_PITCH_KEY.into(),
                        serde_json::to_value(snapshot).map_err(|e| e.to_string())?,
                    );
                }
            }
            if let Some(flags) = n.flags.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty()) {
                note.attributes.insert("utauFlags".into(), flags.into());
            }
            if let Some(value) = n.preutterance.filter(|value| value.is_finite()) {
                note.attributes.insert("utauPreUtterance".into(), value.into());
            }
            if let Some(value) = n.voice_overlap.filter(|value| value.is_finite()) {
                note.attributes.insert("utauVoiceOverlap".into(), value.into());
            }
            if let Some(prefix) = n.prefix.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty()) {
                note.attributes.insert("utauPrefix".into(), prefix.into());
            }
            if let Some(suffix) = n.suffix.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty()) {
                note.attributes.insert("utauSuffix".into(), suffix.into());
            }
            if let Some(value) = n.utau_volume.filter(|value| value.is_finite()) {
                note.attributes.insert(crate::model::UTAU_VOLUME_KEY.into(), value.into());
            }
            if let Some(value) = n.utau_pan.filter(|value| value.is_finite()) {
                note.attributes.insert(crate::model::UTAU_PAN_KEY.into(), value.into());
            }
            if let Some(value) = n.utau_velocity.filter(|value| value.is_finite()) {
                note.attributes.insert(crate::model::UTAU_VELOCITY_KEY.into(), value.into());
            }
            if let Some(value) = n.utau_modulation.filter(|value| value.is_finite()) {
                note.attributes.insert(crate::model::UTAU_MODULATION_KEY.into(), value.into());
            }
            if let Some(value) = n.utau_envelope {
                if let Ok(envelope) = serde_json::from_value::<crate::model::UtauEnvelope>(value) {
                    if envelope.is_valid() {
                        if let Ok(value) = serde_json::to_value(envelope) {
                            note.attributes.insert(crate::model::UTAU_ENVELOPE_KEY.into(), value);
                        }
                    }
                }
            }
            if let Some(value) = n.utau_imported_envelope {
                if let Ok(envelope) = serde_json::from_value::<crate::model::UtauEnvelope>(value) {
                    if envelope.is_valid() {
                        if let Ok(value) = serde_json::to_value(envelope) {
                            note.attributes
                                .insert(crate::model::UTAU_IMPORTED_ENVELOPE_KEY.into(), value);
                        }
                    }
                }
            }
            let raw_lines: Vec<String> = n
                .utau_raw_lines
                .into_iter()
                .filter(|line| !line.contains(['\r', '\n', '\0']))
                .collect();
            if !raw_lines.is_empty() {
                note.attributes
                    .insert(crate::model::UTAU_RAW_LINES_KEY.into(), serde_json::json!(raw_lines));
            }
            track.main_group.notes.push(note);
        }
        track.main_group.notes.sort_by_key(|n|n.onset);
        if let Some(pitch)=lane.pitch {apply_pitch(&mut track.main_group,pitch)?;}
        p.tracks.push(track);
    }
    if p.tracks.is_empty(){p.tracks.push(Track::new(0));}
    crate::storage::validate(&p)?;
    Ok(p)
}

fn apply_expression(
    note: &mut Note,
    dynamic: Option<f64>,
    dynamics: Vec<(i64, f64)>,
    articulations: Vec<String>,
    detune: f64,
) -> Result<(), String> {
    if let Some(value) = dynamic {
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return Err("Invalid imported note dynamic".into());
        }
        note.attributes.insert("dynamic".into(), value.into());
    }
    crate::synthesis::instruments::articulation::validate(&articulations)?;
    if !articulations.is_empty() {
        note.attributes.insert("articulations".into(), serde_json::json!(articulations));
        note.attributes.insert("articulationsFixed".into(), true.into());
    }
    if !detune.is_finite() || !(-50.0..=50.0).contains(&detune) {
        return Err("Invalid imported note detuning".into());
    }
    if detune != 0.0 {
        note.extra.insert("detune".into(), detune.into());
    }
    if dynamics.iter().any(|(_, value)| *value != 0.0) {
        let mut curve = Automation { mode: "linear".into(), ..Default::default() };
        for (tick, value) in dynamics {
            let position = blick(tick)?;
            if !(0..=note.duration).contains(&position) || !value.is_finite() || !(-1.0..=1.0).contains(&value) {
                return Err("Invalid imported note dynamics curve".into());
            }
            curve.insert(position, value * 4.0);
        }
        curve.validate()?;
        note.extra.insert("dynamics".into(), serde_json::to_value(curve).map_err(|e| e.to_string())?);
    }
    Ok(())
}

/// Mirrors the points the UST exporter samples for this note, so unchanged
/// imported pitch bend text can be written back verbatim.
fn imported_pitch_snapshot(note: &Note, bend: &[(i64, f64)]) -> Result<Option<Vec<(i64, f64)>>, String> {
    if bend.iter().all(|(_, shift)| shift.abs() <= 1e-9) {
        return Ok(None);
    }
    let start = note.onset;
    let end = start.checked_add(note.duration).ok_or("Imported note duration is out of range")?;
    let mut samples = std::collections::BTreeMap::<i64, f64>::new();
    for &(tick, shift) in bend {
        let time = start
            .checked_add(blick(tick)?)
            .ok_or("Imported pitch bend time is out of range")?;
        samples.insert(time, f64::from(note.pitch) + shift);
    }
    let mut points: Vec<(i64, f64)> = samples
        .into_iter()
        .filter(|(time, _)| (start..=end).contains(time))
        .collect();
    if points.len() < 2 {
        return Ok(None);
    }
    if points[0].0 > start {
        let first = points[0].1;
        points.insert(0, (start, first));
    }
    if points.last().is_some_and(|(time, _)| *time < end) {
        let last = points.last().unwrap().1;
        points.push((end, last));
    }
    Ok(Some(points))
}

fn apply_note_pitch(group: &mut Group, note: &Note, bend: &[(i64, f64)]) -> Result<(), String> {
    if bend.is_empty() {
        return Ok(());
    }
    if bend.iter().any(|(_, shift)| !shift.is_finite()) {
        return Err("The imported note's pitch bend data is invalid".into());
    }
    if bend.iter().all(|(_, shift)| shift.abs() <= 1e-9) {
        return Ok(());
    }
    let mut samples = std::collections::BTreeMap::<i64, f64>::new();
    for &(tick, shift) in bend {
        let offset = blick(tick)?;
        samples.insert(offset, f64::from(note.pitch) + shift);
    }
    if samples.len() < 2 {
        return Ok(());
    }
    let points: Vec<(i64, f64)> = samples.into_iter().collect();
    group.pitch_controls.push(PitchControl::Curve(PitchCurve {
        pos: note.onset,
        pitch: 0.0,
        id: (uuid::Uuid::new_v4().as_u128() as u64).to_string(),
        points,
        extra: Default::default(),
    }));
    Ok(())
}

fn apply_pitch(group:&mut Group,pitch:Pitch)->Result<(),String> {
    if pitch.ticks.len()!=pitch.values.len() || pitch.ticks.windows(2).any(|w|w[0]>w[1]) || pitch.values.iter().flatten().any(|v|!v.is_finite()) {
        return Err("The imported project's pitch data is invalid".into());
    }
    if !pitch.is_absolute && pitch.values.iter().any(Option::is_none){return Err("Relative pitch data cannot contain null values".into());}

    let mut samples:Vec<(i64,Option<f64>)>=Vec::new();
    for (&tick,&value) in pitch.ticks.iter().zip(&pitch.values) {
        if let Some(last)=samples.last_mut().filter(|p|p.0==tick){last.1=value;}
        else{samples.push((tick,value));}
    }
    let (ticks,values)=samples.into_iter().unzip();
    let pitch=Pitch{ticks,values,is_absolute:pitch.is_absolute};
    let end=group.notes.iter().map(|n|n.onset+n.duration).max().unwrap_or(0);
    let mut points=Vec::new();
    let flush=|points:&mut Vec<(i64,f64)>,group:&mut Group| {
        if points.len()>=2 {
            group.pitch_controls.push(PitchControl::Curve(PitchCurve{pos:0,pitch:0.0,
                id:(uuid::Uuid::new_v4().as_u128() as u64).to_string(),points:std::mem::take(points),extra:Default::default()}));
        }else{points.clear();}
    };
    for (i,(&tick,value)) in pitch.ticks.iter().zip(&pitch.values).enumerate() {
        let time=blick(tick)?;
        let next=pitch.ticks.get(i+1).map(|&t|blick(t)).transpose()?.unwrap_or(end.max(time+1));
        let Some(value)=value else{if pitch.is_absolute{flush(&mut points,group);}continue;};
        if pitch.is_absolute {
            points.push((time,*value));
            if next>time+1 {points.push((next-1,*value));}
        }else{
            let curve=group.automation_mut(&Parameter::Pitch);curve.mode="linear".into();
            curve.insert(time,*value*100.0);
            if next>time+1 {curve.insert(next-1,*value*100.0);}
        }
    }
    if pitch.is_absolute{flush(&mut points,group);}
    Ok(())
}
