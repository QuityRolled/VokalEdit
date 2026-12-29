// VokalEdit maps group offsets onto the STD duration and source-contour
// controls after pronunciation has resolved the actual phone categories.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Consonants {
    pub duration: f32,
    pub strength: f32,
}

impl Consonants {
    pub fn for_phone(self, category: &str) -> Self {
        match category {
            "vowel" | "diphthong" | "silence" | "coda" => Self::default(),
            _ => self,
        }
    }
}

pub(crate) fn shape_strength(strength: f32) -> f32 {
    let linear = strength.max(0.0);
    let mapped = if linear > 1.0 {
        linear * 0.375 + 0.625
    } else if linear < 1.0 {
        linear * 0.625 + 0.375
    } else {
        1.0
    };
    mapped.clamp(0.5, 1.3)
}
