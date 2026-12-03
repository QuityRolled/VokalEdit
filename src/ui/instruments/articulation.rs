use crate::{app::App, model::{EntityId, Note}, ui::theme::*};
use eframe::egui::*;
use std::collections::{BTreeMap, HashSet};

mod dock;
mod rules;
pub use dock::toolbar;
use rules::{GROUPS, Group, TOGGLES};

fn label(name: &'static str) -> &'static str {
    super::native_label(match name {
        "Staccato" => "Articulation_Staccato",
        "Tenuto" => "Articulation_Tenuto",
        "Accent" => "Articulation_Accent",
        "Slur" => "Articulation_Slur",
        "Portamento" => "Articulation_Portamento",
        "Tremolo" => "Articulation_Tremolo",
        "Breath" => "Articulation_Breath",
        "Harmonics" => "Articulation_Harmonics",
        "Scoop" => "Articulation_Scoop",
        "Doit" => "Articulation_Doit",
        "Fall" => "Articulation_Fall",
        "Stopped" => "Articulation_Stopped",
        "Trill" => "Articulation_Trill",
        "Arco" => "Articulation_Arco",
        "C. Legno" => "Articulation_C. Legno",
        "Pizz." => "Articulation_Pizz.",
        "Fingerb." => "Articulation_Fingerb.",
        "Center" => "Articulation_Center",
        "Bridge" => "Articulation_Bridge",
        "Open" => "Articulation_Open",
        "Straight" => "Articulation_Straight",
        "Cup" => "Articulation_Cup",
        "Stem" => "Articulation_Stem",
        "Senza Sordino" => "Articulation_Senza Sordino",
        "Con Sordino" => "Articulation_Con Sordino",
        _ => unreachable!("articulation without a label: {name}"),
    })
}

fn names(note: &Note) -> Vec<String> {
    note.attributes.get("articulations").and_then(serde_json::Value::as_array)
        .into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect()
}
fn write(note: &mut Note, names: Vec<String>) {
    note.attributes.insert("articulations".into(), serde_json::json!(names));
    note.attributes.insert("articulationsFixed".into(), true.into());
}
/// Effective articulations of every note in the edited group.
fn current(app: &App) -> BTreeMap<EntityId, Vec<String>> {
    app.editor.notes().iter().map(|n|
        (n.id, super::smart::articulations(app, app.editor.reference.unwrap_or(0), n))).collect()
}
fn selected(app: &App) -> Vec<Vec<String>> {
    app.editor.notes().iter().filter(|n| app.editor.selected.contains(&n.id))
        .map(|n| super::smart::articulations(app, app.editor.reference.unwrap_or(0), n)).collect()
}
fn active(app: &App) -> HashSet<String> {
    selected(app).into_iter().flatten().collect()
}
/// Articulation names the current track's instrument model accepts.
fn supported(app: &App) -> HashSet<String> {
    super::current(app).map(|entry| entry.articulations.supported().into_iter().collect()).unwrap_or_default()
}
fn can_edit(app: &App) -> bool {
    !app.editor.is_editing() && !app.editor.selected.is_empty()
}
fn contains(names: &[String], name: &'static str) -> bool {
    rules::stored(name).iter().any(|stored| names.iter().any(|v| v == stored))
}
fn chosen(app: &App, name: &'static str) -> bool {
    let notes = selected(app);
    !notes.is_empty() && notes.iter().all(|names| contains(names, name))
}
fn shown(supported: &HashSet<String>, name: &'static str) -> bool {
    rules::stored(name).iter().any(|n| supported.contains(*n))
}
fn connected(app: &App) -> Vec<EntityId> {
    app.editor.notes().windows(2)
        .filter(|n| n[0].onset + n[0].duration == n[1].onset).map(|n| n[0].id).collect()
}
fn enabled(app: &App, name: &'static str) -> bool {
    if !can_edit(app) { return false; }
    let blocked = rules::blocked(&active(app));
    if rules::stored(name).iter().all(|n| blocked.contains(n)) { return false; }
    name != "Slur" || connected(app).iter().any(|id| app.editor.selected.contains(id))
}
fn toggle(app: &mut App, name: &'static str) {
    let remove = chosen(app, name);
    let current = current(app);
    let connected = connected(app);
    let stored = rules::stored(name);
    super::controls::edit_notes(app, crate::i18n::t("Articulation"), |n| {
        if name == "Slur" && !connected.contains(&n.id) { return; }
        let mut next = current.get(&n.id).cloned().unwrap_or_else(|| names(n));
        next.retain(|v| !stored.contains(&v.as_str()));
        if !remove {
            for (from, implied) in rules::IMPLIES {
                if name == from && !next.iter().any(|v| v == implied) { next.push(implied.into()); }
            }
            next.push(if name == "Trill" { "Trill Minor" } else { name }.into());
        }
        write(n, next);
    });
}

/// Dropdown items offered for the current instrument: the default plus every supported item.
fn items(group: &Group, supported: &HashSet<String>) -> Vec<(&'static str, &'static str)> {
    group.items.iter().copied().filter(|(n, _)| *n == group.default || supported.contains(*n)).collect()
}
fn visible_groups(app: &App) -> Vec<&'static Group> {
    let supported = supported(app);
    GROUPS.iter().filter(|g| items(g, &supported).len() >= 2).collect()
}
/// The selected notes' common item of a group, or None when they differ.
fn value(app: &App, group: &Group) -> Option<&'static str> {
    let mut values = selected(app).into_iter().map(|names|
        group.items.iter().find(|(n, _)| names.iter().any(|v| v == n)).map_or(group.default, |i| i.0));
    let first = values.next().unwrap_or(group.default);
    values.all(|v| v == first).then_some(first)
}
fn choose(app: &mut App, group: &'static Group, item: &'static str) {
    let current = current(app);
    super::controls::edit_notes(app, crate::i18n::t("Articulation"), |n| {
        let mut next = current.get(&n.id).cloned().unwrap_or_else(|| names(n));
        next.retain(|v| !group.items.iter().any(|(i, _)| i == v));
        if item != group.default { next.push(item.into()); }
        write(n, next);
    });
}
fn technique(app: &mut App, ui: &mut Ui, group: &'static Group, width: f32) -> Response {
    let options = items(group, &supported(app));
    let mut others = active(app);
    others.retain(|v| !group.items.iter().any(|(i, _)| i == v));
    let blocked = rules::blocked(&others);
    let current = value(app, group);
    let mut picked = None;
    let response = ui.add_enabled_ui(can_edit(app), |ui| {
        crate::ui::theme::dropdown(("instrument-technique", group.default))
            .width(width)
            .selected_text(current.map_or_else(|| crate::i18n::t("(multiple values)"), label))
            .show_ui(ui, |ui| {
                for (name, description) in options {
                    let mut response = ui.add_enabled(!blocked.contains(name),
                        Button::selectable(current == Some(name), label(name)));
                    if !description.is_empty() { response = response.on_hover_text(crate::i18n::t(description)); }
                    if response.clicked() { picked = Some(name); }
                }
            });
    }).response.on_hover_text(super::native_label(group.label));
    if let Some(item) = picked && current != Some(item) { choose(app, group, item); }
    response
}

fn trill_supported(app: &App) -> bool {
    shown(&supported(app), "Trill")
}
fn interval(app: &mut App, ui: &mut Ui) {
    let mut major = chosen(app, "Trill") && selected(app).iter().all(|names| names.iter().any(|v| v == "Trill Major"));
    let initial = major;
    ui.add_enabled_ui(chosen(app, "Trill") && !app.editor.is_editing(), |ui| {
        crate::ui::theme::dropdown("instrument-trill-interval")
            .width(72.0)
            .selected_text(super::native_label(if major {"Articulation_major"} else {"Articulation_minor"}))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut major, false, super::native_label("Articulation_minor"));
                ui.selectable_value(&mut major, true, super::native_label("Articulation_major"));
            });
    });
    if initial != major {
        let current = current(app);
        super::controls::edit_notes(app, crate::i18n::t("Articulation"), |n| {
            let mut values = current.get(&n.id).cloned().unwrap_or_else(|| names(n));
            for name in &mut values {
                if name.starts_with("Trill ") { *name = if major {"Trill Major"} else {"Trill Minor"}.into(); }
            }
            write(n, values);
        });
    }
}

pub(super) fn panel(app: &mut App, ui: &mut Ui) {
    let supported = supported(app);
    for group in visible_groups(app) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(super::native_label(group.label)).color(MUTED()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| { technique(app, ui, group, 120.0); });
        });
    }
    for (name, icon, description) in TOGGLES.into_iter().filter(|(name, ..)| shown(&supported, name)) {
        let is_enabled = enabled(app, name);
        let is_chosen = chosen(app, name);
        let response = ui.add_enabled_ui(is_enabled, |ui| {
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::click());
            if response.hovered() || is_chosen { ui.painter().rect_filled(rect, 3, BUTTON()); }
            let color = crate::ui::track_color::TrackColors::new(app.editor.current_track()).accent
                .gamma_multiply(if is_enabled {1.0} else {0.35});
            icon.paint(ui, Rect::from_center_size(rect.left_center()+vec2(16.0,0.0),vec2(24.0,24.0)),color);
            ui.painter().text(rect.min+vec2(45.0,8.0),Align2::LEFT_TOP,
                label(name),FontId::proportional(13.0),
                if is_enabled {TEXT()} else {MUTED()});
            ui.painter().text(rect.min+vec2(45.0,29.0),Align2::LEFT_TOP,
                crate::i18n::t(description),FontId::proportional(12.0),MUTED());
            response
        }).inner;
        if response.clicked() { toggle(app, name); }
    }
    if trill_supported(app) { interval(app, ui); }
}

pub fn note_symbols(app:&App, reference:u64, ui: &Ui, note: &Note, rect: Rect, clip: Rect, start_x: f32, color: Color32) {
    let names = super::smart::articulations(app,reference,note);
    let mut x = start_x;
    for (name,icon,_) in TOGGLES {
        if contains(&names,name) && x+14.0 < rect.right() {
            let icon_rect=Rect::from_center_size(pos2(x+7.0,rect.center().y),vec2(14.0,14.0));
            if clip.contains_rect(icon_rect) { icon.paint(ui,icon_rect,color); }
            x+=16.0;
        }
    }
}
