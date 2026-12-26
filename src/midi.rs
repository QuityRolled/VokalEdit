pub mod cleanup;
pub mod export;
pub mod recording;
mod instruments;
mod time;
mod track;

use crate::model::TimeAxis;
use midly::{Format, Timing};
use std::{fs::File, io::Read, path::Path};

const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_TRACKS: usize = 256;
const MAX_ENTRIES: usize = 4096;
const MAX_EVENTS: usize = 2_000_000;
const MAX_NOTES: usize = 200_000;
const MAX_TEXT: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MidiTrackKind {
    Voice,
    Instrument,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlapHandling {
    Manual,
    Automatic,
    SplitVoices,
}

#[derive(Clone, Debug)]
pub struct MidiFile {
    pub tracks: Vec<MidiTrack>,
    pub time: TimeAxis,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct MidiTrack {
    pub name: String,

    pub source_index: usize,

    pub channel: Option<u8>,
    pub instrument: String,
    pub notes: Vec<MidiNote>,
}

#[derive(Clone, Debug)]
pub struct MidiNote {
    pub onset: i64,
    pub duration: i64,
    pub pitch: i32,
    pub lyrics: Option<String>,
}

pub fn load(path: &Path) -> Result<MidiFile, String> {
    parse_bytes(&read_bytes(path)?)
}

pub(crate) fn read_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|e| format!("Could not open MIDI file: {e}"))?;
    if file
        .metadata()
        .map_err(|e| format!("Could not read MIDI file: {e}"))?
        .len()
        > MAX_BYTES
    {
        return Err("MIDI files cannot exceed 64 MiB".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not read MIDI file: {e}"))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("MIDI files cannot exceed 64 MiB".into());
    }
    Ok(bytes)
}

pub(crate) fn parse_bytes(bytes: &[u8]) -> Result<MidiFile, String> {
    let (header, source_tracks) =
        midly::parse(bytes).map_err(|e| format!("Invalid or incomplete MIDI file: {e}"))?;
    if header.format == Format::Sequential {
        return Err("Format 2 MIDI is unsupported; convert it to Format 0 or Format 1 first".into());
    }
    let ppqn = match header.timing {
        Timing::Metrical(ppqn) if ppqn.as_int() > 0 => ppqn.as_int(),
        Timing::Metrical(_) => return Err("MIDI ticks per quarter note cannot be zero".into()),
        Timing::Timecode(_, _) => return Err("SMPTE-timecode MIDI timing is unsupported".into()),
    };
    let declared_tracks = source_tracks.size_hint().0;
    if declared_tracks > MAX_TRACKS {
        return Err(format!("MIDI supports at most {MAX_TRACKS} source tracks"));
    }
    let mut budget = Budget::default();
    let mut time = time::TimeEvents::default();
    let mut warnings = Vec::new();
    let mut tracks = Vec::new();
    let mut count = 0;
    for (index, source) in source_tracks.enumerate() {
        count += 1;
        if count > MAX_TRACKS {
            return Err(format!("MIDI supports at most {MAX_TRACKS} source tracks"));
        }
        let events = source.map_err(|e| format!("Invalid MIDI track {}: {e}", index + 1))?;
        let parsed = track::parse(index, events, ppqn, &mut budget, &mut time, &mut warnings)?;
        if tracks.len() + parsed.len() > MAX_ENTRIES {
            return Err(format!(
                "Splitting MIDI channels exceeds {MAX_ENTRIES} tracks"
            ));
        }
        tracks.extend(parsed);
    }
    if count != declared_tracks
        || count == 0
        || (header.format == Format::SingleTrack && count != 1)
    {
        return Err("Actual MIDI track count does not match the header".into());
    }
    Ok(MidiFile {
        tracks,
        time: time.finish(ppqn, &mut warnings)?,
        warnings,
    })
}

#[derive(Default)]
struct Budget {
    events: usize,
    notes: usize,
}

impl Budget {
    fn event(&mut self) -> Result<(), String> {
        self.events += 1;
        if self.events > MAX_EVENTS {
            return Err(format!("MIDI exceeds {MAX_EVENTS} events and cannot be imported"));
        }
        Ok(())
    }

    fn note(&mut self) -> Result<(), String> {
        self.notes += 1;
        if self.notes > MAX_NOTES {
            return Err(format!("MIDI exceeds {MAX_NOTES} notes and cannot be imported"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vlq(mut value: u32) -> Vec<u8> {
        let mut bytes = vec![(value & 0x7f) as u8];
        value >>= 7;
        while value > 0 {
            bytes.push(((value & 0x7f) as u8) | 0x80);
            value >>= 7;
        }
        bytes.reverse();
        bytes
    }

    fn chunk(data: &[u8]) -> Vec<u8> {
        let mut out = b"MTrk".to_vec();
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(data);
        out
    }

    fn midi_file(ppqn: u16, tracks: &[Vec<u8>]) -> Vec<u8> {
        let mut out = b"MThd".to_vec();
        out.extend_from_slice(&6_u32.to_be_bytes());
        out.extend_from_slice(&1_u16.to_be_bytes());
        out.extend_from_slice(&(tracks.len() as u16).to_be_bytes());
        out.extend_from_slice(&ppqn.to_be_bytes());
        for track in tracks {
            out.extend_from_slice(&chunk(track));
        }
        out
    }

    fn acid_export_fixture() -> Vec<u8> {
        let mut tempo_track = Vec::new();
        tempo_track.extend(vlq(0));
        tempo_track.extend([0xff, 0x51, 0x03, 0x06, 0x05, 0xf1]);
        tempo_track.extend(vlq(0));
        tempo_track.extend([0xff, 0x58, 0x02, 0x04, 0x02]);
        let mut text = b"Made with ACID Music Studio 10.0".to_vec();
        text.resize(32, 0);
        tempo_track.extend(vlq(0));
        tempo_track.extend([0xff, 0x01, text.len() as u8]);
        tempo_track.extend(text);
        tempo_track.extend(vlq(0));
        tempo_track.extend([0xcf, 0x08]);
        tempo_track.extend(vlq(0));
        tempo_track.extend([0xff, 0x2f, 0x00]);
        assert_eq!(tempo_track.len(), 56);

        let mut notes_track = Vec::new();
        notes_track.extend(vlq(0));
        notes_track.extend([0xff, 0x08, 0x0d]);
        notes_track.extend(b"Square       ");
        notes_track.extend(vlq(0));
        notes_track.extend([0xff, 0x09, 0x16]);
        notes_track.extend(b"GS sound set (16 bit)\0");
        notes_track.extend(vlq(0));
        notes_track.extend([0xb0, 1, 0]);
        notes_track.extend(vlq(0));
        notes_track.extend([0xb0, 0x20, 0]);
        notes_track.extend(vlq(0));
        notes_track.extend([0xc0, 80]);
        notes_track.extend(vlq(0));
        notes_track.extend([0xb0, 7, 100]);
        notes_track.extend(vlq(0));
        notes_track.extend([0xe0, 0, 0x40]);

        let mut tick = 0_u32;
        let mut last_off = 0_u32;
        for index in 0..262_usize {
            let onset = if index == 0 {
                1920
            } else {
                last_off + if index - 1 < 16 { 1071 } else { 1072 }
            };
            let duration = if index < 36 { 480 } else { 64 };
            let pitch = 54 + (index % 14) as u8;
            notes_track.extend(vlq(onset - tick));
            tick = onset;
            notes_track.extend([0x90, pitch, 64]);
            let off = onset + duration;
            notes_track.extend(vlq(off - tick));
            tick = off;
            notes_track.extend([0x80, pitch, 64]);
            last_off = off;
        }
        assert_eq!(last_off, 313440);
        notes_track.extend(vlq(330000 - tick));
        notes_track.extend([0xff, 0x2f, 0x00]);
        assert_eq!(notes_track.len(), 2462);

        let file = midi_file(960, &[tempo_track, notes_track]);
        assert_eq!(file.len(), 2548);
        file
    }

    #[test]
    fn imports_acid_export_with_short_time_signature() {
        let midi = parse_bytes(&acid_export_fixture()).unwrap();
        assert_eq!(midi.time.meter[0].numerator, 4);
        assert_eq!(midi.time.meter[0].denominator, 4);
        let tempo = midi.time.tempo[0].bpm;
        assert!((tempo - 60_000_000.0 / 394_737.0).abs() < 1e-9, "{tempo}");
        assert!((tempo - 152.0).abs() < 0.01, "{tempo}");
        let voice = midi.tracks.iter().find(|track| !track.notes.is_empty()).unwrap();
        assert_eq!(voice.channel, Some(0));
        assert_eq!(voice.instrument.trim(), "Square");
        assert_eq!(voice.notes.len(), 262);
        let scale = |tick: i64| tick * crate::model::QUARTER / 960;
        assert_eq!(voice.notes[0].onset, scale(1920));
        assert_eq!(voice.notes[0].pitch, 54);
        let last = voice.notes.last().unwrap();
        assert_eq!(last.onset + last.duration, scale(313440));
        assert!(voice.notes.iter().all(|note| (54..=67).contains(&note.pitch)));
    }

    #[test]
    fn accepts_short_time_signature_meta_events() {
        for (event, numerator, denominator) in [
            (vec![0xff, 0x58, 0x02, 0x03, 0x02], 3_u32, 4_u32),
            (vec![0xff, 0x58, 0x03, 0x06, 0x03, 0x18], 6, 8),
        ] {
            let mut track = Vec::new();
            track.extend(vlq(0));
            track.extend(event);
            track.extend(vlq(0));
            track.extend([0xff, 0x2f, 0x00]);
            let midi = parse_bytes(&midi_file(480, &[track])).unwrap();
            assert_eq!(midi.time.meter[0].numerator, numerator);
            assert_eq!(midi.time.meter[0].denominator, denominator);
        }

        let mut malformed = Vec::new();
        malformed.extend(vlq(0));
        malformed.extend([0xff, 0x58, 0x01, 0x04]);
        malformed.extend(vlq(0));
        malformed.extend([0xff, 0x2f, 0x00]);
        let error = parse_bytes(&midi_file(480, &[malformed])).unwrap_err();
        assert_eq!(
            error,
            "Invalid end, tempo, or time-signature event in MIDI track 1"
        );
    }

    #[test]
    fn accepts_short_tempo_and_missing_end_marker() {
        let mut short_tempo = Vec::new();
        short_tempo.extend(vlq(0));
        short_tempo.extend([0xff, 0x51, 0x02, 0x7a, 0x12]);
        short_tempo.extend(vlq(0));
        short_tempo.extend([0x90, 60, 64]);
        short_tempo.extend(vlq(480));
        short_tempo.extend([0x80, 60, 64]);
        let midi = parse_bytes(&midi_file(480, &[short_tempo])).unwrap();
        assert!((midi.time.tempo[0].bpm - 1920.0).abs() < 1e-9);
        assert_eq!(midi.tracks[0].notes.len(), 1);
        assert!(
            midi.warnings
                .iter()
                .any(|warning| warning.contains("End marker missing")),
            "{:?}",
            midi.warnings
        );
    }
}
