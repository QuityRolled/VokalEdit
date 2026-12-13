use crate::model::{Extra, Track};
use serde_json::Value;

pub(super) fn validate_project_mixer(value: Option<&Value>) -> Result<(), String> {
    let Some(value) = value else {
        return Ok(());
    };
    let object = value.as_object().ok_or("Project projectMixer must be an object")?;
    if object.get("linkRoomSettings").is_some_and(|value| !value.is_boolean()) {
        return Err("projectMixer.linkRoomSettings must be a boolean".into());
    }
    Ok(())
}

pub(super) fn validate_mixer(mixer: &Extra) -> Result<(), String> {
    for (key, value) in mixer {
        let supported = match key.as_str() {
            "gainDecibel" | "pan" => value.as_f64().is_some_and(f64::is_finite),
            "mute" | "solo" => value.is_boolean(),
            "fxParams" => {
                super::effects::Configuration::read(value)?;
                true
            }
            _ => true,
        };
        if !supported {
            return Err(format!("Unsupported mixer setting {key} = {value}"));
        }
    }
    Ok(())
}

pub(super) fn voice_mixer(mixer: &Extra) -> Extra {
    mixer.iter()
        .filter(|(key, _)| !matches!(key.as_str(), "micParams" | "micPresetName"))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

pub(super) fn validate_track_mixer(track: &Track) -> Result<(), String> {
    if track.is_instrument() {
        validate_instrument_mixer(&track.mixer)
    } else {
        validate_mixer(&track.mixer)
    }
}
pub(super) fn validate_instrument_mixer(mixer:&Extra)->Result<(),String> {
    let mut rest=mixer.clone();
    if let Some(value)=rest.get("fxParams")
        && super::effects::Configuration::read(value)?.room.is_some() {
            return Err("Room Sound is a voice effect; instruments use their microphone room".into());
        }
    if let Some(value)=rest.remove("micParams") {super::instruments::microphones::Configuration::parse(&value)?;}
    validate_mixer(&rest)
}

pub(super) fn validate_export_bypass(config: &Extra) -> Result<(), String> {
    for key in ["bypassPan", "bypassGain", "bypassEffects"] {
        match config.get(key) {
            None | Some(Value::Bool(_)) => {}
            Some(_) => return Err(format!("Export option {key} must be boolean")),
        }
    }
    Ok(())
}
