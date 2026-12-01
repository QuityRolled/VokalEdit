//! Replays captured regression test cases through RynthV.
//!   regression_eval durations OUT.jsonl   - duration frames/activity per case
//!   regression_eval pitch OUT.jsonl       - F0 vs reference computed pitch
use std::{error::Error, fs, io::Write, path::PathBuf};

use rynthv::{
    model::Project,
    synthesis::{
        engine,
        plan::Planner,
        score::{self, LyricFrontend},
        stages::duration::DurationStage,
        voice::VoiceInventory,
    },
};
use serde_json::{Value, json};

fn project_for(case: &Value) -> Project {
    let mut project = Project::default();
    let bpm = case["bpm"].as_f64().unwrap_or(120.0);
    project.time.tempo[0].bpm = bpm;
    for s in case["notes"].as_array().unwrap() {
        let mut n = rynthv::model::Note::new(
            rynthv::model::ticks(s["onset"].as_f64().unwrap() * bpm / 60.0),
            rynthv::model::ticks(s["duration"].as_f64().unwrap() * bpm / 60.0),
            s["pitch"].as_i64().unwrap() as _,
        );
        n.lyrics = s["lyrics"].as_str().unwrap_or("").into();
        if let Some(p) = s["phonemes"].as_str() {
            n.phonemes = p.into();
        }
        if let Some(attributes) = s["attributes"].as_object() {
            for (k, v) in attributes {
                n.attributes.insert(k.clone(), v.clone());
            }
        }
        project.tracks[0].main_group.notes.push(n);
    }
    project
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("durations");
    let out_path = args.get(2).ok_or("output path required")?;
    let mut out = fs::File::create(out_path)?;

    let voice_dir = PathBuf::from(std::env::var_os("RYNTHV_REGRESSION_VOICE").ok_or("RYNTHV_REGRESSION_VOICE required")?);
    let clf_dir = PathBuf::from(std::env::var_os("RYNTHV_REGRESSION_CLF").ok_or("RYNTHV_REGRESSION_CLF required")?);
    let runs_dir = PathBuf::from(std::env::var_os("RYNTHV_REGRESSION_RUNS").ok_or("RYNTHV_REGRESSION_RUNS required")?);
    let inventory = VoiceInventory::load(&voice_dir)?;
    let voice = inventory.prepare()?;
    let tree = voice.model("duration")?;
    let stage = DurationStage::prepare(tree, 0, None)?;
    let lexicon = LyricFrontend::for_voice(
        &clf_dir,
        inventory.configuration.as_ref().ok_or("no cfg")?,
    )?;

    let mut runs: Vec<_> = fs::read_dir(&runs_dir)?.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    runs.sort();
    for run in runs {
        let mut files: Vec<_> = fs::read_dir(&run)?.filter_map(|e| e.ok()).map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "json")
                && !matches!(p.file_name().and_then(|n| n.to_str()), Some("manifest.json" | "summary.json")))
            .collect();
        files.sort();
        for file in files {
            let Ok(text) = fs::read_to_string(&file) else { continue };
            let Ok(data) = serde_json::from_str::<Value>(&text) else { continue };
            let case = &data["case"];
            let id = format!("{}/{}", run.file_name().unwrap().to_string_lossy(), case["case_id"].as_str().unwrap_or("?"));
            let family = case["family"].as_str().unwrap_or("none").to_owned();
            let result = (|| -> Result<Value, Box<dyn Error>> {
                let project = project_for(case);
                let mut planner = Planner::default();
                planner.update(&project, 0, |_| Some("regression".into()));
                if planner.plan().requests.len() != 1 {
                    return Ok(json!({"skip": format!("{} phrases", planner.plan().requests.len())}));
                }
                let request = planner.plan().requests.values().next().unwrap();
                let phrase = score::prepare_owner(&request.input, &lexicon, voice.phoneme_model()?, voice.family)?;
                if mode == "pitch" {
                    let computed = &data["computed"];
                    let Some(native) = computed["pitch_midi"].as_array() else { return Ok(json!({"skip":"no pitch"})) };
                    let start = computed["pitch_start_seconds"].as_f64().ok_or("no pitch start")?;
                    let acoustic = engine::prepare_acoustics(&voice, Some(0), &phrase, |_| Ok(()))?;
                    let pitch = &acoustic.pitch.pitch;
                    let (mut sum, mut count) = (0.0_f64, 0usize);
                    for (k, v) in native.iter().enumerate() {
                        let t = start + k as f64 * 0.005;
                        let idx = ((t - phrase.start_seconds) / 0.005).round();
                        if idx < 0.0 || idx as usize >= pitch.len() { continue }
                        let (Some(n), r) = (v.as_f64(), pitch[idx as usize] as f64) else { continue };
                        sum += (n - r).abs();
                        count += 1;
                    }
                    return Ok(json!({"frames": count, "mean_abs_semitones": if count > 0 { sum / count as f64 } else { 0.0 }}));
                }
                let Some(native) = data["duration"]["response"]["phonemes"].as_array() else {
                    return Ok(json!({"skip": "no duration response"}));
                };
                let seeds: Vec<_> = phrase.retake_seeds.iter().map(|s| s.unwrap_or_default().duration).collect();
                let own = stage.predict_explicit_seeded(&phrase.records, &seeds)?;
                if native.len() != own.durations.len() {
                    return Ok(json!({"skip": format!("phones native={} rynthv={}", native.len(), own.durations.len())}));
                }
                let (mut err, mut act_err, mut act_n, mut exact) = (0usize, 0.0_f64, 0usize, 0usize);
                for (i, (cloud, d)) in native.iter().zip(&own.durations).enumerate() {
                    let cf = cloud["frames"].as_u64().unwrap_or(0) as usize;
                    err += cf.abs_diff(d.frames);
                    exact += usize::from(cf == d.frames);
                    if let Some(a) = cloud["activity"].as_f64() {
                        act_err += (a - own.prediction.impulse_values[i]).abs();
                        act_n += 1;
                    }
                }
                let frontend = tree.node(tree.node(tree.root_index())?.children[0])?;
                let norm = tree.range_normalizer(frontend.children[3])?;
                let detail: Vec<Value> = native.iter().zip(&own.durations).enumerate().map(|(i, (cloud, d))| {
                    let t = norm.denormalize_scalar(0, own.prediction.scalars[i] * 0.5 + 0.5).unwrap() as f64;
                    json!([d.record_index, phrase.records[d.record_index].phones[d.phone_index].token.rsplit(':').next().unwrap(),
                        cloud["frames"], d.frames, ((t.exp() - 0.01) / 0.005 * 10.0).round() / 10.0])
                }).collect();
                Ok(json!({"phones": native.len(), "err": err, "exact": exact, "act_err": act_err, "act_n": act_n, "detail": detail}))
            })();
            let row = match result {
                Ok(v) => json!({"id": id, "family": family, "r": v}),
                Err(e) => json!({"id": id, "family": family, "r": {"error": e.to_string()}}),
            };
            writeln!(out, "{row}")?;
        }
    }
    Ok(())
}
