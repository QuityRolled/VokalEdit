//! Pure F0 repair for the vocoder's low-frequency source.
//!
//! Vocoder excitation requires finite, positive F0 values. Model output can
//! still produce NaN, infinities or extreme log-Hz values whose exponential
//! overflows. This cleaner replaces invalid samples with the nearest valid
//! sample (or the note's own pitch when the whole group is invalid) and clamps
//! valid samples to a range derived from the group's note pitches. Healthy
//! curves are returned unchanged, bit for bit.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct F0Range {
    pub min_hz: f32,
    pub max_hz: f32,
}

impl F0Range {
    /// Build a slightly widened range from the group's note pitches.
    pub fn from_notes(note_hz: &[f32]) -> Option<Self> {
        let mut min = f32::INFINITY;
        let mut max = 0.0_f32;
        for &hz in note_hz {
            if hz.is_finite() && hz > 0.0 {
                min = min.min(hz);
                max = max.max(hz);
            }
        }
        if !min.is_finite() || max <= 0.0 {
            return None;
        }
        let min_hz = (min * 0.5).max(1.0e-3);
        let max_hz = (max * 2.0).min(20_000.0);
        Some(Self {
            min_hz: min_hz.min(max_hz),
            max_hz: max_hz.max(min_hz),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct F0Cleanup {
    /// Invalid samples replaced by the nearest valid sample.
    pub replaced_invalid: usize,
    /// Valid samples clamped into the note-pitch range.
    pub clamped: usize,
    /// Invalid samples that had no valid neighbour and used the note pitch.
    pub fallback: usize,
}

impl F0Cleanup {
    pub fn changed(&self) -> usize {
        self.replaced_invalid.saturating_add(self.clamped)
    }

    pub fn is_clean(&self) -> bool {
        self.changed() == 0
    }

    fn add(&mut self, other: Self) {
        self.replaced_invalid += other.replaced_invalid;
        self.clamped += other.clamped;
        self.fallback += other.fallback;
    }
}

/// Clean a complete note group. `note_hz` holds the note pitch in Hz for each
/// F0 frame; it supplies both the fallback pitch and the reasonable range.
pub fn clean_f0(f0: &mut [f32], note_hz: &[f32]) -> F0Cleanup {
    let range = F0Range::from_notes(note_hz).unwrap_or_else(|| {
        let derived = F0Range::from_notes(f0).unwrap_or(F0Range {
            min_hz: 80.0,
            max_hz: 1_100.0,
        });
        F0Range {
            min_hz: (derived.min_hz * 0.5).max(1.0e-3),
            max_hz: (derived.max_hz * 2.0).min(20_000.0),
        }
    });
    clean_f0_with_range(f0, note_hz, range)
}

/// Clean a slice with a range computed over the whole note group.
pub fn clean_f0_with_range(f0: &mut [f32], note_hz: &[f32], range: F0Range) -> F0Cleanup {
    let mut report = F0Cleanup::default();
    let valid = |value: f32| value.is_finite() && value > 0.0;
    let range = if range.min_hz.is_finite()
        && range.max_hz.is_finite()
        && range.min_hz > 0.0
        && range.max_hz >= range.min_hz
    {
        range
    } else {
        F0Range {
            min_hz: 80.0,
            max_hz: 1_100.0,
        }
    };
    let original = f0.to_vec();
    let has_valid = original.iter().any(|&value| valid(value));
    let note_fallback = |index: usize| -> f32 {
        let spare = note_hz.get(index).copied().filter(|&hz| valid(hz));
        let nearest_note = if spare.is_none() {
            note_hz
                .iter()
                .copied()
                .enumerate()
                .filter(|(_, hz)| valid(*hz))
                .min_by_key(|(candidate, _)| candidate.abs_diff(index))
                .map(|(_, hz)| hz)
        } else {
            None
        };
        spare.or(nearest_note).unwrap_or(440.0)
    };
    for index in 0..f0.len() {
        let value = f0[index];
        if !valid(value) {
            let replacement = if has_valid {
                let nearest = original
                    .iter()
                    .enumerate()
                    .filter(|(_, candidate)| valid(**candidate))
                    .min_by_key(|(candidate, _)| candidate.abs_diff(index))
                    .map(|(_, candidate)| *candidate);
                match nearest {
                    Some(candidate) => candidate,
                    None => {
                        report.fallback += 1;
                        note_fallback(index)
                    }
                }
            } else {
                report.fallback += 1;
                note_fallback(index)
            };
            f0[index] = replacement.clamp(range.min_hz, range.max_hz);
            report.replaced_invalid += 1;
        } else if value < range.min_hz || value > range.max_hz {
            f0[index] = value.clamp(range.min_hz, range.max_hz);
            report.clamped += 1;
        }
    }
    report
}

impl F0Cleanup {
    pub(crate) fn merge(&mut self, other: Self) {
        self.add(other);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(values: &[f32]) -> Vec<u32> {
        values.iter().map(|value| value.to_bits()).collect()
    }

    #[test]
    fn nan_curve_uses_nearest_valid_sample() {
        let mut curve = [220.0_f32, f32::NAN, 224.0, f32::INFINITY, 228.0];
        let notes = [220.0_f32; 5];
        let before = bits(&curve[..3]);
        let report = clean_f0(&mut curve, &notes);
        assert_eq!(report.replaced_invalid, 2);
        assert_eq!(report.clamped, 0);
        // NaN sits between two valid samples; infinity uses the last valid sample.
        assert_eq!(&bits(&curve[..3]), &before);
        assert_eq!(curve[3], 228.0);
        assert_eq!(curve[4], 228.0);
    }

    #[test]
    fn all_zero_f0_uses_the_note_pitch() {
        let mut curve = [0.0_f32; 8];
        let notes = [440.0_f32; 8];
        let report = clean_f0(&mut curve, &notes);
        assert_eq!(report.replaced_invalid, 8);
        assert_eq!(report.fallback, 8);
        assert!(curve.iter().all(|&value| value == 440.0));
    }

    #[test]
    fn negative_f0_is_replaced_or_falls_back_to_note_pitch() {
        let mut curve = [-220.0_f32, 330.0, -1.0, 330.0];
        let notes = [330.0_f32; 4];
        let report = clean_f0(&mut curve, &notes);
        assert_eq!(report.replaced_invalid, 2);
        assert_eq!(curve, [330.0, 330.0, 330.0, 330.0]);

        let mut only_negative = [-110.0_f32, -220.0];
        let notes = [330.0_f32, 330.0];
        let report = clean_f0(&mut only_negative, &notes);
        assert_eq!(report.replaced_invalid, 2);
        assert_eq!(report.fallback, 2);
        assert!(only_negative.iter().all(|&value| value == 330.0));
    }

    #[test]
    fn extreme_finite_values_are_clamped_to_the_note_range() {
        let mut curve = [1.0e-30_f32, 440.0, 1.0e30];
        let notes = [440.0_f32; 3];
        let report = clean_f0(&mut curve, &notes);
        assert_eq!(report.clamped, 2);
        assert_eq!(curve[0], 220.0);
        assert_eq!(curve[1], 440.0);
        assert_eq!(curve[2], 880.0);
    }

    #[test]
    fn healthy_group_stays_bit_identical() {
        let mut curve = [220.0_f32, 225.5, 230.25, 219.75];
        let notes = [220.0_f32, 220.0, 228.0, 228.0];
        let before = bits(&curve);
        let report = clean_f0(&mut curve, &notes);
        assert!(report.is_clean());
        assert_eq!(report.fallback, 0);
        assert_eq!(bits(&curve), before);
    }
}
