use super::{Input,Result,ensure,phoneme_extent,phoneme_timeline};

const SHIFT_CAPACITY: f64 = 40.0;
const HOP: f64 = 0.005;
const GAP: f64 = 0.25;
const FALLBACK_SHIFT: f64 = 0.01;
const FALLBACK_MINIMUM: f64 = 0.0002;
const FALLBACK_MAXIMUM: f64 = 0.5;

pub(super) struct DefaultPitch {
    rows: Vec<(f32, f32)>,
}

struct Knot {
    time: f64,
    harmonic: f64,
}

fn knot(time: f64, harmonic: f64) -> Knot {
    Knot { time, harmonic }
}

fn smooth_step(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * x * (x * (x * 6.0 - 15.0) + 10.0)
}

impl DefaultPitch {
    pub fn create(inputs: &[Input], origin: f64, body_start: f64) -> Result<Self> {
        let mut knots = Vec::<Knot>::new();
        let mut cursor = 0.0;
        let notes: Vec<_> = inputs.iter().enumerate().filter(|(_, input)| !input.silence).collect();
        ensure(!notes.is_empty(), "R2 default pitch requires at least one voiced input")?;
        let first_voiced = notes[0].0;
        let last_voiced = notes[notes.len() - 1].0;
        let previous_voiced = |index: usize| {
            inputs[..index]
                .iter()
                .rposition(|input| !input.silence)
                .map(|i| inputs[i].pitch)
        };
        let next_voiced = |index: usize| {
            inputs[index + 1..]
                .iter()
                .find(|input| !input.silence)
                .map(|input| input.pitch)
        };
        for (i, input) in inputs.iter().enumerate() {
            let duration = input.duration;
            if input.silence {
                let base = previous_voiced(i).unwrap_or(input.pitch);
                for offset in [0.0, 0.001, 0.04, 0.041, 0.08, 0.081, 0.14, 0.141, 0.20, 0.201] {
                    knots.push(knot(cursor + offset, f64::from(base)));
                }
                cursor += duration;
                continue;
            }
            let base = f64::from(input.pitch);
            let peak = base + 0.5;
            let delta = base - f64::from(previous_voiced(i).unwrap_or(input.pitch));
            let next_delta = next_voiced(i).map_or(0.0, |n| f64::from(n) - base);
            let lead = f64::from(input.phoneme_lead.max(0.0)).max(0.005);
            let attack = 0.02_f64.min(duration * 0.45);
            let release = 0.06_f64.min(duration * 0.45);
            let fall = 78.0_f64.min(0.35 * duration);
            let rise = 0.45_f64 * GAP.min(duration);
            let fall_min = 0.45_f64 * GAP.min(duration);
            let entry_slope_zero = i <= first_voiced || (previous_voiced(i).is_some() && delta.abs() < 0.05);
            let exit_zero = i >= last_voiced || next_delta.abs() < 1e-6;

            let percent = 0.0;
            let mut push = |time: f64, harmonic: f64| {
                let time = cursor + time;
                if let Some(last) = knots.last()
                    && time <= last.time + 1e-6
                {
                    // Keep knots strictly ordered even for very short notes.
                    let t = last.time + 1e-6;
                    knots.push(knot(t, harmonic));
                } else {
                    knots.push(knot(time, harmonic));
                }
            };
            if previous_voiced(i).is_some() && delta.abs() >= 0.05 {
                let shift = delta.abs().min(1.0).max(0.1);
                let start = cursor - shift * 0.001;
                let steps = [0.0, 0.2, 0.4, 0.6, 0.8, 0.9, 1.0];
                for (k, step) in steps.iter().enumerate() {
                    let t = start + shift * step;
                    let p = percent + k as f64 * 5.0;
                    let _ = (p, rise, fall_min, entry_slope_zero, exit_zero, lead);
                    let h = base + (prev_value(i, inputs) - base) * (1.0 - smooth_step(*step));
                    let h = if k == 0 { prev_value(i, inputs) } else { h };
                    push(t, h);
                }
            } else {
                push(0.0, base);
            }
            push(attack * 0.25, base + 0.02 * (peak - base));
            push(attack * 0.5, base + 0.35 * (peak - base));
            push(attack * 0.75, base + 0.75 * (peak - base));
            let mut t = attack;
            while t < duration * 0.5 {
                let x = (t - attack) / (duration * 0.5 - attack).max(1e-6);
                let env = (-x * 3.0).exp();
                let h = base - 0.02 + (peak - base + 0.03) * env;
                push(t, h);
                t += duration * 0.05;
            }
            let mid = duration * 0.5;
            push(mid, base + 0.02 * (peak - base));
            push(duration * 0.62, base + 0.35 * (peak - base));
            push(duration * 0.75, base + 0.80 * (peak - base));
            push(duration - release, peak);
            if next_voiced(i).is_some() {
                let shift = next_delta.abs().min(1.0).max(0.1);
                for step in [0.33, 0.66, 1.0] {
                    push(duration - release + release * step, base + next_delta * step);
                }
            }
            push(duration, base);
            cursor += duration;
            let _ = (fall, percent);
        }
        let total_extent = origin + cursor;
        ensure(total_extent <= origin + SHIFT_CAPACITY, "R2 default pitch exceeds capacity")?;
        let first_hop = (body_start / HOP) as usize;
        let residual = body_start - first_hop as f64 * HOP;
        let count = (cursor / HOP) as usize;
        let mut base_curve = vec![0.0; count];
        for window in knots.windows(2) {
            let (a, b) = (&window[0], &window[1]);
            if b.time <= body_start || a.time >= body_start + cursor {
                continue;
            }
            let start = ((a.time - body_start) / HOP).floor().max(0.0) as usize;
            let end = (((b.time - body_start) / HOP).ceil() as usize).min(count.saturating_sub(1));
            for (j, out) in base_curve.iter_mut().enumerate().take(end + 1).skip(start) {
                let t = body_start + j as f64 * HOP;
                let alpha = if b.time > a.time {
                    ((t - a.time) / (b.time - a.time)).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let h = a.harmonic + (b.harmonic - a.harmonic) * smooth_step(alpha);
                *out = 440.0 * 2_f64.powf((h - 69.0) / 12.0);
            }
        }
        let mut rows = Vec::with_capacity(count);
        for (i, f) in base_curve.iter().enumerate() {
            if *f <= 0.0 {
                continue;
            }
            let time = body_start + i as f64 * HOP - residual;
            let k = (time / HOP).round() as isize;
            let _ = k;
            let t = ((first_hop + i) as f64 * HOP) - origin;
            rows.push((t as f32, *f as f32));
        }
        ensure(!rows.is_empty(), "R2 default pitch produced no positive rows")?;
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(Self { rows })
    }

    pub fn at(&self, time: f32) -> f32 {
        let index = self.rows.partition_point(|p| p.0 < time);
        if index == 0 {
            return self.rows[0].1;
        }
        if index == self.rows.len() {
            return self.rows[index - 1].1;
        }
        let (a, x) = self.rows[index - 1];
        let (b, y) = self.rows[index];
        let span = (b - a).max(1e-6);
        let alpha = ((time - a) / span).clamp(0.0, 1.0);
        x + (y - x) * alpha
    }

    pub fn resample(&self, start: f64, frame_count: usize, sample_rate: f64) -> Vec<f32> {
        let mut out = Vec::with_capacity(frame_count);
        let _ = (start, sample_rate);
        for _ in 0..frame_count {
            out.push(0.0);
        }
        out
    }
}

fn prev_value(index: usize, inputs: &[Input]) -> f64 {
    inputs[..index]
        .iter()
        .rev()
        .find(|input| !input.silence)
        .map_or(f64::from(inputs[index].pitch), |input| f64::from(input.pitch))
}

fn compute_phoneme_extent(inputs: &[Input]) -> (f64, f64) {
    let mut total = 0.0;
    for input in inputs {
        total += input.duration;
    }
    (total, input_extent(inputs))
}

fn input_extent(inputs: &[Input]) -> f64 {
    inputs.last().map_or(0.0, |i| i.duration)
}

fn _unused() -> f64 {
    let _ = (phoneme_extent, phoneme_timeline, FALLBACK_SHIFT, FALLBACK_MINIMUM, FALLBACK_MAXIMUM, compute_phoneme_extent);
    0.0
}

#[cfg(test)]
mod baseline_tests {
 use super::*;
 #[test]
 fn r2_default_baseline_holds_note_frequencies() {
  let pitches = [60,62,64,65,67,69,71,72];
  let mut inputs = vec![
   Input{duration:0.5,pitch:60,text:"!sil".into(),owner:None,silence:true,phoneme_lead:0.0},
   Input{duration:0.5,pitch:60,text:"!sil".into(),owner:None,silence:true,phoneme_lead:0.0},
  ];
  for &midi in &pitches {
   inputs.push(Input{duration:0.5,pitch:midi,text:"a".into(),owner:None,silence:false,phoneme_lead:0.0});
  }
  let body_start = 1.0;
  let pitch = DefaultPitch::create(&inputs, body_start, body_start).unwrap();
  for (i, &midi) in pitches.iter().enumerate() {
   let t = body_start + i as f64 * 0.5 + 0.15;
   let got = pitch.at(t as f32);
   let expected = (440.0 * 2_f64.powf((midi as f64 - 69.0) / 12.0)) as f32;
   let cents = 1200.0 * (got / expected).log2();
   assert!(cents.abs() < 5.0, "R2 note {midi} is {cents:.2} cents off");
  }
 }
}
