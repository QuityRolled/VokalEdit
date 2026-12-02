//! MIDI keyboard input: incoming notes play the piano audition voice.

use super::{Command, Snapshot};
use crate::midi::recording::{Event, Message};
use crate::synthesis::audio::PianoControl;
use std::{
    sync::{Arc, Mutex, mpsc::Sender},
    time::Instant,
};

const CLIENT: &str = "RynthV";

/// Names of the MIDI input ports currently connected.
pub fn ports() -> Result<Vec<String>, String> {
    let input = midir::MidiInput::new(CLIENT).map_err(|error| error.to_string())?;
    Ok(input
        .ports()
        .iter()
        .filter_map(|port| input.port_name(port).ok())
        .collect())
}

pub(super) struct Connection {
    pub name: String,
    _connection: midir::MidiInputConnection<()>,
}

pub(super) fn connect(
    name: &str,
    piano: PianoControl,
    tx: Sender<Command>,
    state: Arc<Mutex<Snapshot>>,
    recording: Arc<Mutex<bool>>,
    events: Sender<Event>,
) -> Result<Connection, String> {
    let input = midir::MidiInput::new(CLIENT).map_err(|error| error.to_string())?;
    let port = input
        .ports()
        .into_iter()
        .find(|port| input.port_name(port).is_ok_and(|n| n == name))
        .ok_or_else(|| format!("MIDI input {name} is not connected"))?;
    // The piano voice is monophonic: the latest key sounds, and releasing it stops the sound.
    let mut held: Option<u8> = None;
    let connection = input
        .connect(
            &port,
            "rynthv-input",
            move |_, message, _| {
                if let Ok(recording) = recording.lock()
                    && *recording
                    && let Some(message) = Message::parse(message)
                {
                    let at = Instant::now();
                    let seconds = state.lock().ok().and_then(|snapshot| {
                        snapshot
                            .control
                            .as_ref()
                            .filter(|control| snapshot.ready && control.is_playing())
                            .map(|control| control.position_seconds())
                    });
                    let _ = events.send(Event {
                        at,
                        seconds,
                        message,
                    });
                }
                let [status, note, velocity, ..] = *message else {
                    return;
                };
                let note = note & 0x7f;
                match status & 0xf0 {
                    0x90 if velocity > 0 => {
                        held = Some(note);
                        piano.set_note(Some(note));
                        let _ = tx.send(Command::Audition);
                    }
                    0x80 | 0x90 if held == Some(note) => {
                        held = None;
                        piano.set_note(None);
                    }
                    _ => {}
                }
            },
            (),
        )
        .map_err(|error| error.to_string())?;
    Ok(Connection {
        name: name.to_owned(),
        _connection: connection,
    })
}
