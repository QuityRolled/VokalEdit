use crate::app::App;
use eframe::egui::{Context, Event, Key, Modifiers};

#[derive(Clone, Copy)]
enum Action {
    Toggle,
    Stop,
    End,
    ToggleLoop,
    ToggleMetronome,
    Record,
}

fn action(key: Key, modifiers: Modifiers) -> Option<Action> {
    match key {
        Key::Space if modifiers.matches_exact(Modifiers::COMMAND) => Some(Action::Stop),
        Key::Space if modifiers.matches_exact(Modifiers::NONE) => Some(Action::Toggle),
        Key::End if modifiers.matches_exact(Modifiers::COMMAND) => Some(Action::End),
        Key::L if modifiers.matches_exact(Modifiers::ALT) => Some(Action::ToggleLoop),
        Key::M if modifiers.matches_exact(Modifiers::ALT) => Some(Action::ToggleMetronome),
        Key::R if modifiers.matches_exact(Modifiers::NONE) => Some(Action::Record),
        _ => None,
    }
}

pub fn shortcuts(app: &mut App, ctx: &Context) {
    if !ctx.input(|input| input.focused)
        || app.recording.has_dialog()
        || ctx.text_edit_focused() || app.lyric.is_some() || app.rocoflex.text_edit_focused(ctx)
    {
        return;
    }
    let actions = ctx.input_mut(|input| {
        let mut actions = Vec::new();
        let mut space = false;
        input.events.retain(|event| {
            if let Event::Key { key, modifiers, pressed, repeat, .. } = event
                && let Some(action) = action(*key, *modifiers)
            {
                space |= *key == Key::Space;
                if *pressed && !*repeat {
                    actions.push(action);
                }
                return false;
            }
            true
        });
        if space {
            input.events.retain(|event| !matches!(event, Event::Text(text) if text == " "));
        }
        actions
    });
    for action in actions {
        match action {
            Action::Toggle => {
                app.stop_midi_recording(true);
                app.editor.transport.toggle();
            }
            Action::Stop => {
                app.stop_midi_recording(true);
                app.editor.transport.stop();
            }
            Action::Record => {
                if !app.settings && !app.about && !app.voice_manager && !app.instrument_manager
                    && app.pending.is_none() && app.error.is_none() && !eframe::egui::Popup::is_any_open(ctx)
                {
                    app.toggle_midi_recording();
                }
            }
            Action::End => app.editor.transport.position = app.editor.project.end(),
            Action::ToggleLoop => {
                app.editor.transport.looping = !app.editor.transport.looping;
                app.preferences.looping = app.editor.transport.looping;
            }
            Action::ToggleMetronome => {
                let next = !app.synthesis.metronome_enabled();
                app.synthesis.set_metronome(next);
                app.preferences.metronome = next;
            }
        }
    }
}
