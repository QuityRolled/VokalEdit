use crate::{app::App, synthesis::voice::VoiceCatalogEntry};
use eframe::egui::*;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, TryRecvError},
    },
};

#[derive(Clone)]
struct Request {
    name: String,
    revision: String,
    path: PathBuf,
}

#[derive(Clone, Default)]
struct State {
    request: Option<Request>,
    result: Option<Completion>,
}

type Completion = Arc<Mutex<Receiver<Result<(), String>>>>;

fn state_id() -> Id {
    Id::new("voicebank-removal")
}

pub(super) fn busy(ctx: &Context) -> bool {
    ctx.data(|data| {
        data.get_temp::<State>(state_id())
            .is_some_and(|state| state.result.is_some())
    })
}

pub(super) fn request(app: &mut App, ctx: &Context, entry: &VoiceCatalogEntry) {
    let Some(catalog) = app.synthesis.library.catalog() else {
        return;
    };
    match crate::synthesis::install::voice_removal_path(entry, catalog) {
        Ok(path) => ctx.data_mut(|data| {
            data.insert_temp(
                state_id(),
                State {
                    request: Some(Request {
                        name: entry.localized_display_name().into(),
                        revision: entry.revision.to_string(),
                        path,
                    }),
                    result: None,
                },
            );
        }),
        Err(error) => app.error = Some(error),
    }
}

pub(super) fn dialog(app: &mut App, ctx: &Context) {
    let mut state = ctx
        .data(|data| data.get_temp::<State>(state_id()))
        .unwrap_or_default();
    if let Some(receiver) = &state.result {
        let result = receiver
            .lock()
            .map_err(|_| TryRecvError::Disconnected)
            .and_then(|receiver| receiver.try_recv());
        match result {
            Ok(Ok(())) => {
                app.synthesis.rescan_voices();
                app.status = crate::i18n::t("Voicebank deleted.").into();
                state = State::default();
            }
            Ok(Err(error)) => {
                app.error = Some(crate::lformat!("Could not delete the voicebank: {error}"));
                app.synthesis.rescan_voices();
                state = State::default();
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                app.error =
                    Some(crate::i18n::t("The voicebank deletion could not be completed.").into());
                state = State::default();
            }
        }
    } else if let Some(request) = &state.request {
        let message = crate::lformat!(
            "Move {} version {} to Trash?\n\n{}",
            request.name,
            request.revision,
            request.path.display()
        );
        match crate::ui::prompt::confirm(
            ctx,
            "delete-voicebank",
            crate::i18n::t("Delete Voicebank"),
            &message,
            crate::i18n::t("Cancel"),
            crate::i18n::t("Delete"),
            true,
        ) {
            Some(true) => {
                let path = request.path.clone();
                let (sender, receiver) = mpsc::sync_channel(1);
                let repaint = ctx.clone();
                match std::thread::Builder::new()
                    .name("delete-voicebank".into())
                    .spawn(move || {
                        let _ = sender.send(trash::delete(path).map_err(|error| error.to_string()));
                        repaint.request_repaint();
                    }) {
                    Ok(_) => {
                        state.request = None;
                        state.result = Some(Arc::new(Mutex::new(receiver)));
                    }
                    Err(error) => {
                        app.error = Some(error.to_string());
                        state = State::default();
                    }
                }
            }
            Some(false) => state = State::default(),
            None => {}
        }
    }
    ctx.data_mut(|data| data.insert_temp(state_id(), state));
}
