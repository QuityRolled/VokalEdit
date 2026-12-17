//! MIDI hardware input is desktop only. Android keeps the interface available
//! but reports no ports and refuses connections cleanly.

use super::{Command, Snapshot};
use crate::midi::recording::Event;
use crate::synthesis::audio::PianoControl;
use std::sync::{
    Arc, Mutex,
    mpsc::Sender,
};

pub fn ports() -> Result<Vec<String>, String> {
    Ok(Vec::new())
}

pub(super) struct Connection {
    pub name: String,
}

impl Connection {
    pub fn held_note(&self) -> Option<u8> {
        None
    }

    pub fn held_notes(&self) -> [u64; 2] {
        [0; 2]
    }
}

pub(super) fn connect(
    _name: &str,
    _piano: PianoControl,
    _tx: Sender<Command>,
    _state: Arc<Mutex<Snapshot>>,
    _recording: Arc<Mutex<bool>>,
    _events: Sender<Event>,
    _repaint: eframe::egui::Context,
) -> Result<Connection, String> {
    Err("MIDI input is not available on Android".into())
}
