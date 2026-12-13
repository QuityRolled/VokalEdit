//! Flat 3778d0, 378740 and 378c60. Normalize each packet twice, with
//! the bank's consonant limits applied between the two passes.
use super::{frontend::Symbols, *};
use crate::synthesis::voice::resolve_alphabet;

pub(super) fn validate(tree: &Tree) -> Result<()> {
    let root = tree.node(tree.root_index()).map_err(error)?;
    let version = duration_version(root.type_id).ok_or(Error::Format("G5d root"))?;
    if root.children.len() != version + 2 {
        return Err(Error::Format("G5d model layout"));
    }
    let formatter = tree.node(root.children[0]).map_err(error)?;
    if !matches!(formatter.children.len(), 5 | 6) {
        return Err(Error::Format("G5d formatter layout"));
    }
    Ok(())
}

pub(super) fn predict(tree: &Tree, score: &Score) -> Result<Vec<f64>> {
    let modules = &tree.node(tree.root_index()).map_err(error)?.children;
    let format = modules[0];
    let fields = &tree.node(format).map_err(error)?.children;
    let (inventories, operators) = fields.split_at(fields.len() - 4);
    let symbols = Symbols::read(tree, inventories)?;
    let minimum = vector(tree, operators[2])?;
    let maximum = vector(tree, operators[3])?;
    let width = word(&tree.payload(format).map_err(error)?, 0)? as usize;
    if width < 4 || width.saturating_mul(score.phones.len()) > 32000000 {
        return Err(Error::Format("G5d feature width"));
    }
    let mut input = Sequence::zeros(score.phones.len(), width).map_err(error)?;
    let mut language_ids = Vec::new();
    let mut bounds = Vec::new();
    let mut packets = Vec::new();
    let mut start = 0;
    for (i, note) in score.notes.iter().enumerate() {
        let count = score.phones[start..]
            .iter()
            .take_while(|p| p.note_index == i)
            .count();
        if count == 0 {
            return Err(Error::Format("G5d empty phone packet"));
        }
        let duration = note.duration_seconds as f32;
        for j in 0..count {
            let phone = &score.phones[start + j];
            let resolved = resolve_alphabet(
                &symbols.languages,
                symbols.unified,
                &phone.language,
                &phone.token,
                false,
            )
            .map_err(error)?;
            let id = resolved.unified_phone_index;
            if id >= width - 3 {
                return Err(Error::Format("G5d phoneme index"));
            }
            language_ids.push(resolved.language_index as f32);
            let row = &mut input.values[(start + j) * width..(start + j + 1) * width];
            row[id] = 1.0;
            row[width - 3] = j as f32 / (count - 1).max(1) as f32;
            row[width - 2] = count as f32;
            row[width - 1] = (duration + 0.01).ln();
            let limit = if matches!(
                resolved.source_class,
                Some("vowel" | "diphthong" | "silence")
            ) {
                None
            } else {
                let low = *minimum
                    .get(id)
                    .ok_or(Error::Format("G5d minimum duration"))?;
                let high = *maximum
                    .get(id)
                    .ok_or(Error::Format("G5d maximum duration"))?;
                if !low.is_finite() || !high.is_finite() || low > high {
                    return Err(Error::Format("G5d duration range"));
                }
                Some((low, high))
            };
            bounds.push(limit);
        }
        packets.push((start..start + count, duration));
        start += count;
    }
    if start != input.frames {
        return Err(Error::Format("G5d phone ownership"));
    }
    let mut normalized = Sequence::zeros(start, width).map_err(error)?;
    super::super::legacy::normalize(tree, operators[0], &input.values, &mut normalized.values)?;
    let mut runtime = ModelRuntime::new(tree);
    if let Some(&index) = modules.get(2) {
        let style = vector(tree, index)?;
        if style.len().saturating_mul(start) > 32000000 {
            return Err(Error::Format("G5d style extent"));
        }
        let style = Sequence::new(start, style.len(), style.repeat(start)).map_err(error)?;
        normalized = Sequence::concat_channels(&[&normalized, &style]).map_err(error)?;
    }
    if let Some(&index) = modules.get(3) {
        let ids = Sequence::new(start, 1, language_ids).map_err(error)?;
        let language = runtime.execute(index, &ids, true).map_err(error)?;
        normalized = Sequence::concat_channels(&[&normalized, &language]).map_err(error)?;
    }
    let output = runtime
        .execute(modules[1], &normalized, true)
        .map_err(error)?;
    if output.frames != start || output.channels != 1 {
        return Err(Error::Format("G5d duration prediction"));
    }
    let mut values = output.values;
    for (range, duration) in packets {
        let row = &mut values[range.clone()];
        for value in &mut *row {
            *value = denormalize(tree, operators[1], 0, *value)?.exp();
        }
        distribute(row, duration)?;
        for (value, limit) in row.iter_mut().zip(&bounds[range]) {
            if let Some((low, high)) = limit {
                *value = value.clamp(*low, *high);
            }
        }
        distribute(row, duration)?;
    }
    Ok(values.into_iter().map(f64::from).collect())
}

fn distribute(row: &mut [f32], duration: f32) -> Result<()> {
    let total = row.iter().sum::<f32>();
    if !total.is_finite() || total <= 0.0 {
        return Err(Error::Format("G5d packet duration"));
    }
    for value in row {
        *value = total.recip() * *value * duration;
    }
    Ok(())
}
