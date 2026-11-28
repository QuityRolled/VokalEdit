use super::{InstrumentTrack, RocoflexTrack, Track};
use serde::{Deserialize, Serialize};
use serde_json::json;

const ALTERNATE_SOURCE: &str = "rynthvAlternateTrackSource";
const ALTERNATE_DATABASE: &str = "rynthvAlternateDatabase";

#[derive(Serialize, Deserialize)]
struct TrackSource {
    instrument: Option<InstrumentTrack>,
    rocoflex: Option<RocoflexTrack>,
}

impl Track {
    pub fn switch_note_track_type(&mut self) -> Result<(), String> {
        if self.is_instrumental() {
            return Err("Audio tracks cannot be switched to voice or instrument tracks".into());
        }
        let was_instrument = self.is_instrument();
        let next = match self.extra.get(ALTERNATE_SOURCE) {
            Some(value) => serde_json::from_value::<TrackSource>(value.clone())
                .map_err(|error| format!("Invalid saved track source: {error}"))?,
            None => TrackSource {
                instrument: (!was_instrument).then(InstrumentTrack::default),
                rocoflex: None,
            },
        };
        if next.instrument.is_some() == was_instrument {
            return Err("Saved alternate track source has the wrong track type".into());
        }
        for reference in self.references() {
            if !reference.database.is_object()
                || reference
                    .extra
                    .get(ALTERNATE_DATABASE)
                    .is_some_and(|value| !value.is_object())
            {
                return Err("Track source database must be an object".into());
            }
        }

        let previous = serde_json::to_value(TrackSource {
            instrument: self.instrument.clone(),
            rocoflex: self.rocoflex.clone(),
        })
        .map_err(|error| error.to_string())?;
        self.instrument = next.instrument;
        self.rocoflex = next.rocoflex;
        self.extra.insert(ALTERNATE_SOURCE.into(), previous);
        for reference in std::iter::once(&mut self.main_ref).chain(&mut self.groups) {
            let database = reference
                .extra
                .remove(ALTERNATE_DATABASE)
                .unwrap_or_else(|| json!({}));
            let previous = std::mem::replace(&mut reference.database, database);
            reference.extra.insert(ALTERNATE_DATABASE.into(), previous);
        }
        Ok(())
    }
}
