use crate::synthesis::voice::Result;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Vibrato {
    onset: f64,
    fade_in: f64,
    fade_out: f64,
    depth: f64,
    frequency: f64,
    phase: f64,
}

impl Vibrato {
    pub(crate) fn new(read: impl Fn(&str) -> Result<Option<f64>>) -> Result<Self> {
        Ok(Self {
            onset: read("tF0VbrStart")?.unwrap_or(0.25),
            fade_in: read("tF0VbrLeft")?.unwrap_or(0.2).max(0.0),
            fade_out: read("tF0VbrRight")?.unwrap_or(0.2).max(0.0),
            depth: read("dF0Vbr")?.unwrap_or(0.0) * read("dF0VbrMod")?.unwrap_or(1.0),
            frequency: read("fF0Vbr")?.unwrap_or(5.5),
            phase: read("pF0Vbr")?.unwrap_or(0.0),
        })
    }

    pub(crate) fn sample(self, elapsed: f64, remaining: f64, envelope: f64) -> f64 {
        let time = elapsed - self.onset;
        if time <= 0.0 || remaining < 0.0 || self.depth == 0.0 {
            return 0.0;
        }
        let fade = |time: f64, width: f64| {
            if width > 0.0 {
                (time / width).clamp(0.0, 1.0)
            } else {
                1.0
            }
        };
        let amplitude = fade(time, self.fade_in).min(fade(remaining, self.fade_out));
        let phase = std::f64::consts::TAU * self.frequency * time + self.phase;
        0.5 * self.depth * envelope * amplitude * phase.sin()
    }
}
