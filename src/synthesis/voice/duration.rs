use super::{PreparedTree, PreparedVoice, Result, VoiceError, VoiceFamily};
use crate::synthesis::stages::duration::{
    DurationResult, DurationStage, frontend, provider,
};

impl PreparedVoice {
    pub fn uses_independent_timing(&self) -> bool {
        self.family == VoiceFamily::Sv2
            && !self
                .files
                .iter()
                .flat_map(|file| &file.trees)
                .any(|model| model.role == "duration")
    }

    pub fn phoneme_model(&self) -> Result<&PreparedTree> {
        self.model(if self.uses_independent_timing() {
            "f0"
        } else {
            "duration"
        })
    }

    pub(crate) fn predict_sv2_duration(
        &self,
        phrase: &crate::synthesis::score::PreparedPhrase,
        seeds: &[u32],
        identity: Option<u64>,
        control: f32,
    ) -> Result<DurationResult> {
        if self.uses_independent_timing() {
            return provider::predict(self.phoneme_model()?, phrase, seeds, control);
        }
        let records = &phrase.records;
        let tree = self.model("duration")?;
        let identity = identity
            .ok_or_else(|| VoiceError::new("This voice requires its model identity condition"))?;
        let mut result = DurationStage::prepare(tree, identity, self.speaker)?
            .predict_explicit_seeded(records, seeds)?;
        if control != 0.0 {
            result.durations =
                frontend::postprocess_controlled(tree, records, &result.prediction, control)?;
        }
        Ok(result)
    }
}
