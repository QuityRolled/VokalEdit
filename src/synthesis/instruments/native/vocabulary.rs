use super::{
    Result,
    metadata::{self, Value},
};
use super::super::articulation::{Row, Vocabularies};
use std::collections::BTreeMap;

const MAIN_CHANNELS: usize = Vocabularies::MAIN_CHANNELS;
const AUXILIARY_CHANNELS: usize = Vocabularies::AUXILIARY_CHANNELS;

const PITCH: &str = "05b00684ee99193d0277c67e2d9127d7";
const LATENT: &str = "a8d6181fbf323a1b94b5b2cd2b4786ff";
const AUXILIARY: &str = "e6db42f8367e8a8019d457fd12862774";

fn parse_table(value: &Value, expected_channels: usize) -> Option<Vec<Row>> {
    let Value::Array(array) = value else {
        return None;
    };
    let Some(Value::Map(last)) = array.last() else {
        return None;
    };
    if last.len() != 3 {
        return None;
    }
    let Some((id_key, _)) = last
        .iter()
        .find(|(_, v)| matches!(v, Value::Int(4294967295)))
    else {
        return None;
    };
    let Some((value_key, _)) = last
        .iter()
        .find(|(_, v)| matches!(v, Value::Float(v) if *v == 666.666))
    else {
        return None;
    };
    let Some((channel_key, Value::Int(channels))) = last
        .iter()
        .find(|(k, _)| *k != id_key && *k != value_key)
    else {
        return None;
    };
    if *channels as usize != expected_channels {
        return None;
    }
    let mut rows = Vec::new();
    for row in &array[..array.len() - 1] {
        let Value::Map(row) = row else { return None };
        let (Some(Value::Int(id)), Some(Value::Int(channel)), Some(Value::Float(value))) =
            (row.get(id_key), row.get(channel_key), row.get(value_key))
        else {
            return None;
        };
        if !(0..expected_channels as i64).contains(channel)
            || !(0..u32::MAX as i64).contains(id)
            || !value.is_finite()
        {
            return None;
        }
        rows.push((*channel as usize, *id as u32, *value as f32));
    }
    rows.sort_by_key(|v| (v.0, v.1));
    (!rows.is_empty()).then_some(rows)
}

fn collect_containers<'a>(
    value: &'a Value,
    pitch_key: &str,
    out: &mut Vec<&'a BTreeMap<String, Value>>,
) {
    let Value::Map(map) = value else {
        return;
    };
    if map
        .get(pitch_key)
        .is_some_and(|v| parse_table(v, MAIN_CHANNELS).is_some())
    {
        out.push(map);
    }
    for child in map.values() {
        collect_containers(child, pitch_key, out);
    }
}

fn read_stage(
    container: &BTreeMap<String, Value>,
    field: &str,
    nonce: u64,
    channels: usize,
    label: &str,
) -> Result<Vec<Row>> {
    let hashed = metadata::key(field, nonce);
    let table = container
        .get(&hashed)
        .ok_or_else(|| format!("Instrument {label} articulation vocabulary missing"))?;
    parse_table(table, channels)
        .ok_or_else(|| format!("Instrument {label} articulation vocabulary malformed"))
}

/// Reads the articulation vocabularies of a model description by their hashed stage field IDs.
pub fn read(root: &Value, nonce: u64) -> Result<Vocabularies> {
    let pitch_key = metadata::key(PITCH, nonce);
    let mut candidates = Vec::new();
    collect_containers(root, &pitch_key, &mut candidates);
    if candidates.len() != 1 {
        return Err("Instrument articulation vocabulary container absent/ambiguous".into());
    }
    let container = candidates.remove(0);
    let pitch = read_stage(container, PITCH, nonce, MAIN_CHANNELS, "pitch")?;
    let latent = read_stage(container, LATENT, nonce, MAIN_CHANNELS, "latent")?;
    let auxiliary_key = metadata::key(AUXILIARY, nonce);
    let auxiliary = read_stage(container, AUXILIARY, nonce, AUXILIARY_CHANNELS, "auxiliary")?;
    for (key, value) in container {
        if key == &auxiliary_key {
            continue;
        }
        if let Some(second) = parse_table(value, AUXILIARY_CHANNELS)
            && second != auxiliary
        {
            return Err("Instrument auxiliary articulation vocabularies disagree".into());
        }
    }
    Ok(Vocabularies {
        pitch,
        latent,
        auxiliary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_value(channels: i64, rows: &[(i64, u32, f64)]) -> Value {
        let mut items: Vec<Value> = rows
            .iter()
            .map(|&(ch, id, val)| {
                Value::Map(
                    [
                        ("id".to_owned(), Value::Int(i64::from(id))),
                        ("ch".to_owned(), Value::Int(ch)),
                        ("val".to_owned(), Value::Float(val)),
                    ]
                    .into_iter()
                    .collect(),
                )
            })
            .collect();
        items.push(Value::Map(
            [
                ("id".to_owned(), Value::Int(4294967295)),
                ("ch".to_owned(), Value::Int(channels)),
                ("val".to_owned(), Value::Float(666.666)),
            ]
            .into_iter()
            .collect(),
        ));
        Value::Array(items)
    }

    #[test]
    fn reads_vocabularies_by_stage_field_hash() {
        let nonce = 42u64;
        let container = Value::Map(
            [
                (
                    metadata::key(PITCH, nonce),
                    table_value(MAIN_CHANNELS as i64, &[(0, 0, 1.0)]),
                ),
                (
                    metadata::key(LATENT, nonce),
                    table_value(MAIN_CHANNELS as i64, &[(0, 0, 1.0), (16, 30, 1.0)]),
                ),
                (
                    metadata::key(AUXILIARY, nonce),
                    table_value(AUXILIARY_CHANNELS as i64, &[(2, 4, 1.0)]),
                ),
                (
                    "other_aux_stage".to_owned(),
                    table_value(AUXILIARY_CHANNELS as i64, &[(2, 4, 1.0)]),
                ),
            ]
            .into_iter()
            .collect(),
        );
        // Other metadata sections may share stage hashes with non-vocabulary payloads.
        let other_section = Value::Map(
            [(
                metadata::key(PITCH, nonce),
                Value::Array(vec![Value::Int(1), Value::Int(2)]),
            )]
            .into_iter()
            .collect(),
        );
        let root = Value::Map(
            [
                ("vocab".to_owned(), container),
                ("stats".to_owned(), other_section),
            ]
            .into_iter()
            .collect(),
        );
        let vocab = read(&root, nonce).unwrap();
        assert_eq!(vocab.pitch, vec![(0, 0, 1.0)]);
        assert_eq!(vocab.latent, vec![(0, 0, 1.0), (16, 30, 1.0)]);
        assert_eq!(vocab.auxiliary, vec![(2, 4, 1.0)]);
    }
}
