use super::*;
use crate::synthesis::voice::{PhoneSet, PreparedModule, resolve_alphabet};

pub(super) struct Symbols<'a> {
    pub languages: Vec<&'a PhoneSet>,
    pub unified: &'a PhoneSet,
}

impl<'a> Symbols<'a> {
    pub fn read(tree: &'a Tree, indices: &[usize]) -> Result<Self> {
        let table = |index| match &tree.node(index).map_err(error)?.module {
            PreparedModule::PhoneSet(set) => Ok(set),
            _ => Err(Error::Format("G5 phone table")),
        };
        match indices {
            [single] => Ok(Self {
                languages: vec![table(*single)?],
                unified: table(*single)?,
            }),
            [list, unified] => Ok(Self {
                languages: tree
                    .node(*list)
                    .map_err(error)?
                    .children
                    .iter()
                    .copied()
                    .map(table)
                    .collect::<Result<_>>()?,
                unified: table(*unified)?,
            }),
            _ => Err(Error::Format("G5 phone inventories")),
        }
    }
}

impl Generator {
    pub(super) fn frames(
        &self,
        score: &Score,
        phrase: &Phrase,
        runtime: &mut ModelRuntime<'_>,
        c: &[usize],
    ) -> Result<(Sequence, Controls)> {
        let tree = &self.tree;
        let [list, unified, norm] = children(tree, c[0])?;
        let symbols = Symbols::read(tree, &[list, unified])?;
        let categories = word(&tree.payload(c[0]).map_err(error)?, 0)? != 0;
        let style = vector(tree, c[10])?;
        let mut rows = Sequence::zeros(score.notes.len(), 4).map_err(error)?;
        let mut elapsed = 0.0f32;
        let mut note_counts = Vec::new();
        for (row, note) in rows.values.chunks_exact_mut(4).zip(&score.notes) {
            let breath = note.phones.first().is_some_and(|phone| phone == "br");
            row[0] = f32::from(note.kind == 1 || breath);
            row[1] = f32::from(note.kind == 2);
            row[2] = note.pitch;
            row[3] = (note.duration_seconds + 0.001).min(5.0).ln() as f32;
            let end = f64::from(elapsed) + note.duration_seconds;
            let count =
                (end / f64::from(self.step)).round() - f64::from((elapsed / self.step).round());
            if !(0.0..=100000.0).contains(&count) {
                return Err(Error::Format("G5 note frame extent"));
            }
            note_counts.push(count as usize);
            elapsed = end as f32;
        }
        let mut normalized = Sequence::zeros(rows.frames, 4).map_err(error)?;
        super::super::legacy::normalize(tree, norm, &rows.values, &mut normalized.values)?;
        let notes = runtime.execute(c[3], &normalized, true).map_err(error)?;
        let notes = if self.latent > 0 {
            if style.len().saturating_mul(notes.frames) > 32000000 {
                return Err(Error::Format("G5 style extent"));
            }
            let styles = Sequence::new(notes.frames, style.len(), style.repeat(notes.frames))
                .map_err(error)?;
            let joined = Sequence::concat_channels(&[&notes, &styles]).map_err(error)?;
            let encoded = runtime.execute(c[11], &joined, true).map_err(error)?;
            // Flat 333b30 sets latent temperature to zero at default expression.
            let latent = gaussian_mean(tree, c[12], &encoded, self.latent)?;
            Sequence::concat_channels(&[&notes, &latent]).map_err(error)?
        } else {
            notes
        };
        let mut ids = Vec::new();
        let mut phone_counts = Vec::new();
        let mut limits = Vec::new();
        let mut language = None;
        elapsed = 0.0;
        let inverse = self.step.recip();
        for (phone, &duration) in score.phones.iter().zip(&score.durations) {
            let resolved = resolve_alphabet(
                &symbols.languages,
                symbols.unified,
                &phone.language,
                &phone.token,
                false,
            )
            .map_err(error)?;
            let entry = symbols
                .unified
                .lookup(resolved.unified_symbol)
                .ok_or(Error::Format("G5 phone mapping"))?;
            ids.push(if categories {
                entry.class_index
            } else {
                entry.stored_index
            } as f32);
            language = Some(resolved.language_index as f32);
            let silent = matches!(resolved.source_class, Some("silence" | "breath"));
            let start = (elapsed * inverse).round();
            elapsed += duration as f32;
            let count = (elapsed * inverse).round() - start;
            if !(0.0..=(100000 - limits.len()) as f32).contains(&count) {
                return Err(Error::Format("G5 phone frame extent"));
            }
            phone_counts.push(count as usize);
            limits.resize(
                limits.len() + count as usize,
                Constraint {
                    center: 0.0,
                    seed: None,
                    width: if silent { 0.01 } else { 0.5 },
                    temperature: if silent {
                        self.temperature * 0.2
                    } else {
                        self.temperature
                    },
                },
            );
        }
        let input = Sequence::new(ids.len(), 1, ids).map_err(error)?;
        let embedded = runtime.execute(c[1], &input, true).map_err(error)?;
        let phones = runtime.execute(c[4], &embedded, true).map_err(error)?;
        let language = language.ok_or(Error::Format("G5 empty language"))?;
        let language = runtime
            .execute(
                c[2],
                &Sequence::new(1, 1, vec![language]).map_err(error)?,
                true,
            )
            .map_err(error)?;
        let total = limits.len().max(note_counts.iter().sum());
        let channels = notes.channels + phones.channels + 8 + style.len() + language.channels;
        if total == 0
            || total.saturating_mul(channels) > 32000000
            || notes.frames != note_counts.len()
            || phones.frames != phone_counts.len()
            || language.frames != 1
        {
            return Err(Error::Format("G5 expanded feature dimensions"));
        }
        let mut cursor = 0usize;
        let note_starts: Vec<_> = note_counts
            .iter()
            .map(|&n| {
                let start = cursor;
                cursor += n;
                start
            })
            .collect();
        let mut seeds = vec![0; note_counts.len()];
        for (&row, note) in score.note_rows.iter().zip(&phrase.notes) {
            seeds[row] = note.pitch_seed;
            // 38a230 and 38c490 replace the phone temperature within
            // an edited note using the same expression field as 3382b0.
            let expression = phrase.group_expression + note.pitch_expression;
            if expression != 0.0 {
                let factor = crate::synthesis::stages::sv1_f0::expression_factor(expression);
                let start = note_starts[row];
                let end = (start + note_counts[row]).min(limits.len());
                for control in &mut limits[start.min(end)..end] {
                    control.temperature = (f64::from(self.temperature) * factor * 2.0) as f32;
                }
            }
        }
        let controls = Controls {
            limits,
            note_counts,
            phone_counts,
            seeds,
        };
        let mut frames = Sequence::zeros(total, channels).map_err(error)?;
        let mut rows = frames.values.chunks_exact_mut(channels);
        for (i, count) in controls.note_counts.iter().copied().enumerate() {
            let note = notes.frame(i).map_err(error)?;
            for row in rows.by_ref().take(count) {
                row[..notes.channels].copy_from_slice(note);
            }
        }
        let mut rows = frames.values.chunks_exact_mut(channels);
        let start = notes.channels;
        let end = start + phones.channels;
        for (i, count) in controls.phone_counts.iter().copied().enumerate() {
            let phone = phones.frame(i).map_err(error)?;
            for (j, row) in rows.by_ref().take(count).enumerate() {
                row[start..end].copy_from_slice(phone);
                let phase = if count == 1 {
                    0.5
                } else {
                    j as f32 / (count - 1) as f32
                };
                for (k, value) in row[end..end + 8].iter_mut().enumerate() {
                    *value = (((phase - (k as f32 - 1.0) * 0.125) * std::f32::consts::TAU).cos()
                        + 1.0)
                        * 0.5;
                }
            }
        }
        for row in frames.values.chunks_exact_mut(channels) {
            row[end + 8..end + 8 + style.len()].copy_from_slice(style);
            row[end + 8 + style.len()..].copy_from_slice(&language.values);
        }
        Ok((frames, controls))
    }
}

pub(super) struct Controls {
    limits: Vec<Constraint>,
    note_counts: Vec<usize>,
    phone_counts: Vec<usize>,
    seeds: Vec<u32>,
}

impl Controls {
    // Flat 380c80, 380930 and 3826b0. Each feedback pass starts
    // its own context sequence and reseeds at either boundary.
    pub(super) fn pass(&self, score: &Score, prefix: &str) -> Result<Vec<Constraint>> {
        use crate::synthesis::inference::noise::seeds::SeedSource;
        let tokens: Vec<_> = score
            .phones
            .iter()
            .map(|phone| {
                crate::synthesis::voice::resource_phone_symbol(&phone.token).unwrap_or(&phone.token)
            })
            .collect();
        let mut phones = SeedSource::context(&tokens, &self.phone_counts, prefix, 0)
            .map_err(|e| Error::Archive(e.to_string()))?;
        let mut notes = SeedSource::new(&self.seeds, &self.note_counts)
            .map_err(|e| Error::Archive(e.to_string()))?;
        let mut limits = self.limits.clone();
        let mut phone = 0;
        let mut note = 0;
        for limit in &mut limits {
            let next_phone = phones.next_event();
            let next_note = notes.next_event();
            if next_phone.is_some() || next_note.is_some() {
                phone = next_phone.unwrap_or(phone);
                note = next_note.unwrap_or(note);
                limit.seed = Some(phone ^ note);
            }
        }
        Ok(limits)
    }
}
