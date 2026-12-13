use super::Record;

// Flat 1d8550: estimate pitch from the quietest changes in the middle
// half of each note, then taper the correction over ten frames at each end.
pub(super) fn apply(records: &[Record], hop: f64, pitch: &mut [f32]) {
    let mut time = 0.0;
    for record in records {
        let start = (time / hop) as usize;
        time += record.duration;
        let end = (time / hop) as usize;
        if record.boundary || start >= pitch.len() {
            continue;
        }
        let length = end - start;
        let first = start + length / 4;
        let last = (start + length * 3 / 4).min(pitch.len());
        if first >= last {
            continue;
        }
        let mut weighted = 0.0;
        let mut weights = 0.0;
        for i in first..last {
            let value = f64::from(pitch[i]);
            let previous = if i < 2 {
                value
            } else {
                f64::from(pitch[i - 1])
            };
            let next = pitch.get(i + 1).copied().map(f64::from).unwrap_or(value);
            let weight = 1.0 / ((next - value).abs() + (previous - value).abs() + 0.1);
            weighted += value * weight;
            weights += weight;
        }
        let difference = f64::from(record.pitch) - weighted / weights;
        if difference.abs() <= f64::from(0.2_f32) {
            continue;
        }
        let depth = ((record.duration - f64::from(0.3_f32)) / 0.1).clamp(0.0, 1.0);
        for (i, sample) in pitch[start..].iter_mut().take(length).enumerate() {
            let attack = (i as f64 / 10.0).min(1.0);
            let release = ((length - i) as f64 / 10.0).min(1.0);
            *sample = (attack * difference * depth * release + f64::from(*sample)) as f32;
        }
    }
}
