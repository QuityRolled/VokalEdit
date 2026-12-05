use crate::{
    app::{App, FirstRun},
    i18n::t,
    synthesis::install::apps::{Family, FoundApp},
};
use eframe::egui::*;

const FOUND: Color32 = Color32::from_rgb(127, 201, 143);
const WARNING: Color32 = Color32::from_rgb(240, 192, 132);
const DIALOG_WIDTH: f32 = 520.0;
const ROW_INDENT: f32 = 24.0;
const MARK_SIZE: f32 = 14.0;

enum Action {
    Continue,
    Skip,
    AddDurationModels,
}

enum Status {
    Count(usize),
    Present(bool),
}

/// Renders the first-open setup prompt while `app.first_run` is set.
pub fn show(app: &mut App, ctx: &Context) {
    if app.error.is_some() {
        return;
    }
    let Some(setup) = app.first_run.as_mut() else {
        return;
    };
    match dialog(ctx, setup) {
        Some(Action::Continue) => app.apply_first_run(ctx),
        Some(Action::Skip) => app.finish_first_run(),
        Some(Action::AddDurationModels) => {
            if let Some(files) = rfd::FileDialog::new().add_filter(t("Duration models"), &["dnni"]).pick_files() {
                app.add_duration_models(files);
            }
        }
        None => {}
    }
}

fn dialog(ctx: &Context, setup: &mut FirstRun) -> Option<Action> {
    let mut action = None;
    let busy = setup.busy();
    let modal = Modal::new(Id::new("first-run-setup"))
        .frame(Frame::new().fill(crate::ui::theme::DIALOG()).corner_radius(6).inner_margin(24))
        .show(ctx, |ui| {
            ui.set_width(DIALOG_WIDTH);
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(RichText::new(t("Set up voices and instruments")).size(17.0).strong());
            ui.add_space(4.0);
            if setup.apps.is_empty() {
                ui.label(crate::lformat!(
                    "RynthVX didn't find Synthesizer V Studio or Instrument X on this computer. You can add voice and instrument folders in {}.",
                    resources_location()
                ));
                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, t("OK"), true).clicked() {
                        action = Some(Action::Skip);
                    }
                });
                return;
            }
            ui.label(t(
                "RynthVX found these apps on this computer. Select the apps whose voices and instruments you want to use in RynthVX.",
            ));
            for error in &setup.duration_detection_errors {
                ui.colored_label(Color32::LIGHT_RED, crate::i18n::message(error));
            }
            ui.add_space(10.0);
            ui.add_enabled_ui(!busy, |ui| {
                let duration_models = setup.duration_models;
                for choice in &mut setup.apps {
                    if app_section(ui, &mut choice.selected, &choice.app, duration_models) {
                        action = Some(Action::AddDurationModels);
                    }
                }
                divider(ui);
                ui.add_space(10.0);
                placement(ui, setup);
            });
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(crate::lformat!("You can change this later in {}.", resources_location()))
                        .size(12.0)
                        .color(crate::ui::theme::MUTED()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, t("Continue"), !busy).clicked() {
                        action = Some(Action::Continue);
                    }
                    if ui.add_enabled(!busy, Button::new(t("Skip for now")).min_size(vec2(0.0, 30.0))).clicked() {
                        action = Some(Action::Skip);
                    }
                    if busy {
                        ui.spinner();
                        ui.label(t("Copying files…"));
                    }
                });
            });
        });

    if !busy && modal.is_top_modal && !modal.any_popup_open {
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            action = Some(Action::Skip);
        } else if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter)) {
            action = Some(Action::Continue);
        }
    }
    action
}

/// Draws one app with its checkbox and found resources. Returns whether the user asked to add
/// duration models.
fn app_section(ui: &mut Ui, selected: &mut bool, app: &FoundApp, duration_models: usize) -> bool {
    divider(ui);
    ui.add_space(8.0);
    ui.checkbox(selected, RichText::new(&app.name).size(14.0).strong());
    ui.horizontal(|ui| {
        ui.add_space(ROW_INDENT);
        ui.add(
            Label::new(RichText::new(app.install.display().to_string()).size(12.0).color(crate::ui::theme::MUTED()))
                .truncate(),
        );
    });
    ui.add_space(4.0);
    let mut add_duration_models = false;
    match app.family {
        Family::Studio2 => {
            status_row(ui, t("Voices"), Status::Count(app.items.len()));
            status_row(ui, t("Phoneme data"), Status::Present(app.phoneme_data.is_some()));
            status_row(ui, t("Duration models"), Status::Count(duration_models));
            if duration_models == 0 {
                add_duration_models = missing_duration_models(ui);
            }
        }
        Family::Studio1 => {
            status_row(ui, t("Voices"), Status::Count(app.items.len()));
            status_row(ui, t("Phoneme data"), Status::Present(app.phoneme_data.is_some()));
        }
        Family::InstrumentX => {
            status_row(ui, t("Instruments"), Status::Count(app.items.len()));
            status_row(ui, t("Room models"), Status::Present(app.room_pack.is_some()));
        }
    }
    ui.add_space(8.0);
    add_duration_models
}

fn status_row(ui: &mut Ui, label: &str, status: Status) {
    let (text, found) = match status {
        Status::Count(0) | Status::Present(false) => (t("None found").to_owned(), false),
        Status::Count(count) => (crate::lformat!("{} found", count), true),
        Status::Present(true) => (t("Found").to_owned(), true),
    };
    ui.horizontal(|ui| {
        ui.add_space(ROW_INDENT);
        ui.label(RichText::new(label).color(crate::ui::theme::MUTED()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            status_mark(ui, found);
            ui.label(RichText::new(text).color(if found { crate::ui::theme::TEXT() } else { WARNING }));
        });
    });
}

fn status_mark(ui: &mut Ui, found: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(MARK_SIZE), Sense::hover());
    if !found {
        super::icons::Icon::Warning.paint(ui, rect, WARNING);
        return;
    }
    let painter = ui.painter();
    let stroke = Stroke::new(1.5, FOUND);
    painter.circle_stroke(rect.center(), MARK_SIZE / 2.0 - 0.75, stroke);
    let point = |x: f32, y: f32| rect.min + vec2(x, y) * MARK_SIZE;
    painter.line_segment([point(0.3, 0.52), point(0.45, 0.66)], stroke);
    painter.line_segment([point(0.45, 0.66), point(0.71, 0.37)], stroke);
}

/// Returns whether the user clicked the button to add duration models.
fn missing_duration_models(ui: &mut Ui) -> bool {
    ui.horizontal(|ui| {
        ui.add_space(ROW_INDENT);
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            let clicked = ui.button(t("Add File…")).clicked();
            ui.add(
                Label::new(
                    RichText::new(t("RynthVX can't load Synthesizer V Studio 2 voices without a duration model."))
                        .size(12.0)
                        .color(WARNING),
                )
                .wrap(),
            );
            clicked
        })
        .inner
    })
    .inner
}

fn placement(ui: &mut Ui, setup: &mut FirstRun) {
    let copy_size = size_label(setup.selected_bytes());
    ui.label(t("How should RynthVX use the files from the selected apps?"));
    ui.add_space(4.0);
    option(
        ui,
        &mut setup.copy,
        false,
        t("Read them from their current folders").to_owned(),
        t("Voices and instruments stay in their current folders. Anything you install in those apps later also appears in RynthVX."),
    );
    option(
        ui,
        &mut setup.copy,
        true,
        crate::lformat!("Copy them into RynthVX ({})", copy_size),
        t("Use this if you plan to uninstall those apps. Anything you install in them afterwards isn't copied."),
    );
}

fn option(ui: &mut Ui, copy: &mut bool, value: bool, title: String, detail: &str) {
    ui.radio_value(copy, value, title);
    ui.horizontal(|ui| {
        ui.add_space(ROW_INDENT);
        ui.add(Label::new(RichText::new(detail).size(12.0).color(crate::ui::theme::MUTED())).wrap());
    });
    ui.add_space(4.0);
}

fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, crate::ui::theme::DIVIDER()));
}

fn primary_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let accent = crate::ui::theme::accent(ui);
    let button = Button::new(RichText::new(text).color(crate::ui::theme::CANVAS())).corner_radius(4);
    let width = ui.fonts_mut(|fonts| fonts.layout_no_wrap(text.to_owned(), FontId::proportional(13.0), Color32::WHITE).size().x);
    super::prompt::action_button(ui, button, vec2(width.max(72.0) + 28.0, 30.0), enabled, accent)
}

fn resources_location() -> String {
    format!("{} > {}", t("Settings"), t("Resources"))
}

fn size_label(bytes: u64) -> String {
    const MEGABYTE: f64 = 1024.0 * 1024.0;
    const GIGABYTE: f64 = MEGABYTE * 1024.0;
    let bytes = bytes as f64;
    if bytes >= GIGABYTE {
        format!("{:.1} GB", bytes / GIGABYTE)
    } else {
        format!("{:.0} MB", (bytes / MEGABYTE).ceil())
    }
}
