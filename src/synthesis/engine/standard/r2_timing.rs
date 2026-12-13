use crate::synthesis::{
    plan::NoteInput,
    r2_std::PhoneEdit,
    voice::{Result, VoiceError},
};
use serde_json::Value;

pub(super) fn read(note: &NoteInput) -> Result<Vec<PhoneEdit>> {
    let generated = note.extensions.get("systemAttributes");
    let durations = note.attributes.get("dur").or_else(|| generated?.get("dur"));
    fn array(value: Option<&Value>) -> Result<&[Value]> {
        match value {
            None | Some(Value::Null) => Ok(&[]),
            Some(Value::Array(values)) => Ok(values),
            _ => Err(VoiceError::new("Invalid STD phoneme timing array")),
        }
    }
    let weights = array(durations)?;
    let rows = array(note.attributes.get("phonemes"))?;
    let alternates = array(note.attributes.get("alt").or_else(|| generated?.get("alt")))?;
    let count = weights
        .len()
        .max(rows.len())
        .max(alternates.len());
    let mut edits = Vec::with_capacity(count);
    for index in 0..count {
        let weight = match weights.get(index) {
            None | Some(Value::Null) => 1.0,
            Some(value) => value
                .as_f64()
                .filter(|w| w.is_finite() && *w >= 0.0)
                .ok_or_else(|| VoiceError::new("Invalid STD phoneme duration"))?,
        };
        let row = rows.get(index).filter(|row| !row.is_null());
        if row.is_some_and(|row| !row.is_object()) {
            return Err(VoiceError::new("Invalid STD phoneme entry"));
        }
        let left_offset = match row.and_then(|row| row.get("leftOffset")) {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_f64()
                    .filter(|offset| offset.is_finite())
                    .ok_or_else(|| VoiceError::new("Invalid STD phoneme offset"))?,
            ),
        };
        let editor_strength = match row.and_then(|row| row.get("strength")) {
            None | Some(Value::Null) => 0.0,
            Some(value) => value
                .as_f64()
                .filter(|v| (-1.0..=1.0).contains(v))
                .ok_or_else(|| VoiceError::new("Invalid STD editor strength"))?,
        };
        let alternate = match row
            .and_then(|row| row.get("alt"))
            .filter(|value| !value.is_null())
            .or_else(|| alternates.get(index))
        {
            None | Some(Value::Null) => 0,
            Some(value) => value
                .as_f64()
                .filter(|rank| rank.fract() == 0.0 && (0.0..=f64::from(i32::MAX)).contains(rank))
                .ok_or_else(|| VoiceError::new("Invalid STD phoneme alternate"))?
                as usize,
        };
        edits.push(PhoneEdit {
            alternate,
            editor_strength: editor_strength as f32,
            weight,
            left_offset,
        });
    }
    Ok(edits)
}
