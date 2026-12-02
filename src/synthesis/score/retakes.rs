use crate::{
    model::{RetakeSeeds, TakeSet},
    synthesis::{
        plan::NoteInput,
        voice::{Result, VoiceError, VoiceFamily},
    },
};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct LegacyTake {
    pub seed: u32,
    pub expression: f32,
}

pub(super) fn legacy_note(note: Option<&NoteInput>, key: &str) -> Result<LegacyTake> {
    note.and_then(|note| note.extensions.get(key))
        .map(legacy_active).unwrap_or(Ok(LegacyTake::default()))
}

pub(super) fn legacy_active(value: &Value) -> Result<LegacyTake> {
    let invalid = || VoiceError::new("Invalid SV1 retake list");
    let object = value.as_object().ok_or_else(invalid)?;
    if object.keys().any(|key| !matches!(key.as_str(), "activeTakeId" | "takes")) {
        return Err(invalid());
    }
    let active = object.get("activeTakeId").and_then(Value::as_u64).ok_or_else(invalid)?;
    let takes = object.get("takes").and_then(Value::as_array).ok_or_else(invalid)?;
    let mut selected = None;
    let mut identifiers = std::collections::BTreeSet::new();
    for take in takes {
        let take = take.as_object().ok_or_else(invalid)?;
        if take.keys().any(|key| !matches!(key.as_str(), "id" | "expr" | "liked")) {
            return Err(invalid());
        }
        let id = take.get("id").and_then(Value::as_u64)
            .and_then(|id| u32::try_from(id).ok()).ok_or_else(invalid)?;
        let expression = take.get("expr").and_then(Value::as_f64)
            .filter(|value| value.is_finite() && (-1.0..=1.0).contains(value)).ok_or_else(invalid)?;
        if !identifiers.insert(id) || !take.get("liked").is_some_and(Value::is_boolean) {
            return Err(invalid());
        }
        if u64::from(id) == active {
            selected = Some(LegacyTake { seed: id, expression: expression as f32 });
        }
    }
    selected.ok_or_else(invalid)
}

pub(super) fn neutral_legacy(value:&Value)->bool {
    let Some(object)=value.as_object() else{return false};
    object.keys().all(|key|matches!(key.as_str(),"activeTakeId"|"takes"))
        && object.get("activeTakeId").and_then(Value::as_u64)==Some(0)
        && object.get("takes").and_then(Value::as_array).is_some_and(|takes|takes.len()==1
            && takes[0].as_object().is_some_and(|take|take.keys().all(|key|matches!(key.as_str(),"id"|"expr"|"liked"))
                && take.get("id").and_then(Value::as_u64)==Some(0)
                && take.get("expr").and_then(Value::as_f64)==Some(0.0)
                && take.get("liked").and_then(Value::as_bool)==Some(false)))
}

pub(super) fn validate(value: &Value, family: VoiceFamily) -> Result<()> {
    let takes = TakeSet::from_value(value).map_err(VoiceError::new)?;
    validate_seeds(takes.active().seeds(), family)
}

pub(super) fn validate_instance(value: &Value) -> Result<()> {
    let takes = TakeSet::from_value(value).map_err(VoiceError::new)?;
    if takes.active().seeds() != RetakeSeeds::default() {
        return Err(VoiceError::new(
            "暂不支持音符组实例的重录采样，请使用音符重录。",
        ));
    }
    Ok(())
}

pub(super) fn validate_seeds(seeds: RetakeSeeds, family: VoiceFamily) -> Result<()> {
    if family != VoiceFamily::Sv2 && seeds.duration != 0 {
        return Err(VoiceError::new(
            "时值重录仅支持二代歌声；当前歌声可使用音高和音色重录。",
        ));
    }
    Ok(())
}

pub(super) fn note_seeds(note: &NoteInput, family: VoiceFamily) -> Result<RetakeSeeds> {
    if family == VoiceFamily::Sv1 && !note.extensions.contains_key("takes") {
        return Ok(RetakeSeeds {
            duration: 0,
            pitch: legacy_note(Some(note), "pitchTakes")?.seed,
            timbre: legacy_note(Some(note), "timbreTakes")?.seed,
        });
    }
    let seeds = TakeSet::from_extra(&note.extensions)
        .map_err(VoiceError::new)?
        .active()
        .seeds();
    validate_seeds(seeds, family)?;
    Ok(seeds)
}
