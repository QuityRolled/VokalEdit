use super::{Runtime, playback::midi};
use crate::synthesis::audio::output::OutputSettings;

impl Runtime {
    /// Applies the output device settings, reopening the stream and reloading the
    /// project when the device, sample rate or buffer size changed.
    pub fn configure_output(&mut self, settings: &OutputSettings) {
        if self.output.as_ref() == Some(settings) {
            return;
        }
        let reopens = self.output.as_ref().is_none_or(|current| current.reopens(settings));
        self.output = Some(settings.clone());
        self.playback.configure(settings.clone(), reopens);
        if reopens {
            self.refresh_playback();
        }
    }

    /// Connects the named MIDI keyboard, or disconnects when `name` is empty.
    pub fn set_midi_input(&mut self, name: &str) -> Result<(), String> {
        self.playback.set_midi_input(name)
    }

    pub fn midi_inputs() -> Result<Vec<String>, String> {
        midi::ports()
    }

    pub fn start_midi_recording(&mut self) -> Result<(), String> {
        self.playback.start_midi_recording()
    }

    pub fn stop_midi_recording(&self) {
        self.playback.stop_midi_recording();
    }

    pub fn take_midi_events(&mut self) -> Vec<crate::midi::recording::Event> {
        self.playback.take_midi_events()
    }
}
