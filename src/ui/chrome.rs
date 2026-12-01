pub(crate) mod edit;
use super::state::Column;
use crate::{
    app::{App, FileAction, MidiImportMode},
    model::*,
};
use eframe::egui::*;

pub(crate) fn item(ui: &mut Ui, text: &str, shortcut: &str, enabled: bool) -> bool {
    let response = ui.add_enabled(
        enabled,
        Button::new(text)
            .shortcut_text(shortcut_text(shortcut))
            .min_size(vec2(180.0, 22.0)),
    );
    if response.clicked() {
        ui.close();
        true
    } else {
        false
    }
}

fn section_header(ui: &mut Ui, title: &str) {
    ui.add_space(2.0);
    ui.label(
        RichText::new(crate::i18n::t(title))
            .size(11.0)
            .color(super::theme::MUTED),
    );
}
/// Menu labels name the platform's primary modifier. Shortcuts are registered
/// with [`Modifiers::COMMAND`], which egui maps to ⌘ on macOS and Ctrl elsewhere,
/// so the hint text has to follow the same mapping.
pub(crate) fn shortcut_text(shortcut: &str) -> String {
    if cfg!(target_os = "macos") {
        shortcut
            .replace("Ctrl+", "⌘")
            .replace("Shift+", "⇧")
            .replace("Alt+", "⌥")
    } else {
        shortcut.to_owned()
    }
}

fn recent_menu(app: &mut App, ui: &mut Ui, ctx: &Context) {
    let enabled = !app.preferences.recent_projects.is_empty();
    ui.add_enabled_ui(enabled, |ui| {
        ui.menu_button(crate::i18n::t("Open Recent"), |ui| {
            for path in app.preferences.recent_projects.clone() {
                let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
                let exists = path.exists();
                let response = ui
                    .add_enabled(exists, Button::new(name).min_size(vec2(220.0, 22.0)))
                    .on_hover_text(path.display().to_string())
                    .on_disabled_hover_text(crate::lformat!("文件不存在：{}", path.display()));
                if response.clicked() {
                    ui.close();
                    app.request_file(FileAction::OpenPath(path), ctx);
                }
            }
            ui.separator();
            if ui.button(crate::i18n::t("Clear Recent Projects")).clicked() {
                app.preferences.recent_projects.clear();
                ui.close();
            }
        });
    });
}

pub fn menus(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    MenuBar::new().ui(ui, |ui| {
        ui.spacing_mut().button_padding = vec2(11.0, 4.0);
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.menu_button(crate::i18n::t("文件"), |ui| {
            if item(ui, crate::i18n::t("新建"), "Ctrl+N", true) {
                app.request_file(FileAction::New, &ctx);
            }
            if item(ui, crate::i18n::t("打开…"), "Ctrl+O", true) {
                app.request_file(FileAction::Open, &ctx);
            }
            recent_menu(app, ui, &ctx);
            ui.separator();
            if item(ui, crate::i18n::t("保存"), "Ctrl+S", true) {
                app.save_project(false);
            }
            if item(ui, crate::i18n::t("另存为…"), "Ctrl+Shift+S", app.can_save_project_as()) {
                app.save_project(true);
            }
            ui.separator();
            if item(ui, crate::i18n::t("导入…"), "Ctrl+Shift+I", true) {
                app.request_file(FileAction::ImportMidi, &ctx);
            }
            if item(ui, crate::i18n::t("作为音轨导入…"), "", true) {
                app.begin_midi_import(MidiImportMode::Tracks, &ctx);
            }
            if item(ui, crate::i18n::t("导入音频…"), "", true) {
                app.import_audio(None, &ctx);
            }
            item(ui, crate::i18n::t("导出音频"), "", false);
        });
        ui.menu_button(crate::i18n::t("编辑"), |ui| {
            if item(
                ui,
                &crate::lformat!("撤销 {}", crate::i18n::message(app.editor.undo_label())),
                "Ctrl+Z",
                app.editor.can_undo(),
            ) {
                app.editor.undo();
            }
            if item(ui, crate::i18n::t("重做"), "Ctrl+Y", app.editor.can_redo()) {
                app.editor.redo();
            }
            ui.separator();
            if item(ui, crate::i18n::t("全选"), "Ctrl+A", true) {
                edit::select_all(app);
            }
            ui.checkbox(&mut app.preferences.sync_note_parameters,crate::i18n::t("Sync Parameters with Note Movement"));
            if item(ui, crate::i18n::t("取消选择"), "Esc", true) {
                edit::clear(app);
            }
            let selected = edit::selected(app);
            if item(ui, crate::i18n::t("删除所选内容"), "Delete", selected) {
                edit::delete(app);
            }
            ui.separator();
            if item(ui, crate::i18n::t("复制"), "Ctrl+C", selected && !app.editor.track_focus) {
                edit::copy(app, &ctx);
            }
            if item(ui, crate::i18n::t("剪切"), "Ctrl+X", selected && !app.editor.track_focus) {
                edit::cut(app, &ctx);
            }
            if item(ui, crate::i18n::t("粘贴"), "Ctrl+V", edit::can_paste(app)) {
                edit::paste(app, &ctx);
            }
        });
        ui.menu_button(crate::i18n::t("查看"), |ui| {
            ui.checkbox(&mut app.show_time_tracks, crate::i18n::t("显示曲速和拍号轨"));
            if ui
                .checkbox(&mut app.view.arrangement_collapsed, crate::i18n::t("折叠编排"))
                .clicked()
            {
                ui.close();
            }
            ui.checkbox(&mut app.view.arrangement_first, crate::i18n::t("编排位于上方"));
            ui.separator();
            for column in Column::PANELS {
                let mut active = app.view.columns.contains(&column);
                if ui.checkbox(&mut active, column.label()).clicked() {
                    app.view.toggle(column);
                }
            }
            ui.separator();
            if item(ui, crate::i18n::t("设置"), "", true) {
                app.settings = true;
            }
        });
        ui.menu_button(crate::i18n::t("修改"), |ui| {
            let notes = edit::notes_selected(app);
            let vocal = edit::vocal_notes_selected(app);
            section_header(ui, "Notes");
            if item(ui, crate::i18n::t("填入歌词…"), "Ctrl+L", vocal) {
                super::fill_lyrics::open(app);
            }
            if item(ui, crate::i18n::t("Shift Lyrics to the Right"), "Ctrl+Shift+→", vocal) {
                app.commit_lyric();
                app.editor.shift_lyrics(1);
            }
            if item(ui, crate::i18n::t("Shift Lyrics to the Left"), "Ctrl+Shift+←", vocal) {
                app.commit_lyric();
                app.editor.shift_lyrics(-1);
            }
            ui.separator();
            if item(ui, crate::i18n::t("Reset Phonemes"), "", vocal) {
                app.commit_lyric();
                app.editor.reset_phonemes();
            }
            if item(ui, crate::i18n::t("Reset Pitch"), "", vocal) {
                app.commit_lyric();
                app.editor.reset_pitch();
            }
            if item(ui, crate::i18n::t("Reset Timing and Phonemes"), "", vocal) {
                app.commit_lyric();
                app.editor.reset_timing_and_phonemes();
            }
            if item(ui, crate::i18n::t(edit::mute_label(app)), "Ctrl+M", edit::can_toggle_mute(app)) {
                edit::toggle_mute(app);
            }
            if item(ui, crate::i18n::t("Reset Detuned Notes"), "", notes) {
                app.commit_lyric();
                app.editor.reset_detuned_notes();
            }
            ui.separator();
            section_header(ui, "Parameters");
            if item(ui, crate::i18n::t("Simplify Parameters"), "Alt+S", super::lanes::can_simplify(app)) {
                super::lanes::simplify_selected(app);
            }
            if item(ui, crate::i18n::t("Create Anchor Points"), "Alt+A", vocal) {
                edit::create_anchor_points(app);
            }
            if item(ui, crate::i18n::t("Trace Pitch into Control Points"), "", vocal) {
                super::modify_dialogs::open_trace_pitch(app);
            }
            ui.separator();
            section_header(ui, "Score Making");
            if item(ui, crate::i18n::t("Snap to Grid"), "Ctrl+G", edit::can_snap_to_grid(app)) {
                edit::snap_to_grid(app);
            }
            if item(ui, crate::i18n::t("Smart Quantization..."), "", notes) {
                super::modify_dialogs::open_smart_quantize(app);
            }
            if item(ui, crate::i18n::t("Remove Short Silences..."), "", notes) {
                super::modify_dialogs::open_remove_silences(app);
            }
            ui.separator();
            let can_transpose = edit::can_transpose(app);
            if item(ui, crate::i18n::t("Transpose..."), "Ctrl+T", can_transpose) {
                super::modify_dialogs::open_transpose(app);
            }
            if item(ui, crate::i18n::t("Shift Up by one semitone"), "↑", can_transpose) {
                edit::transpose_semitones(app, 1);
            }
            if item(ui, crate::i18n::t("Shift Down by one semitone"), "↓", can_transpose) {
                edit::transpose_semitones(app, -1);
            }
            if item(ui, crate::i18n::t("升高八度"), "Ctrl+↑", can_transpose) {
                edit::transpose(app, true);
            }
            if item(ui, crate::i18n::t("降低八度"), "Ctrl+↓", can_transpose) {
                edit::transpose(app, false);
            }
            ui.separator();
            if item(ui, crate::i18n::t("Merge Groups"), "", app.editor.can_merge_groups()) {
                app.commit_lyric();
                app.editor.merge_selected_groups();
            }
            if item(ui, crate::i18n::t("解除组链接"), "", edit::can_unlink_groups(app)) {
                edit::unlink_groups(app);
            }
        });
        ui.menu_button(crate::i18n::t("自动处理"), |ui| {
            section_header(ui, "Melody");
            if item(ui, crate::i18n::t("Ornament Selected Notes..."), "", edit::vocal_notes_selected(app)) {
                super::modify_dialogs::open_ornament(app);
            }
            ui.separator();
            section_header(ui, "AI Retakes");
            super::retakes::commands(app, ui);
            ui.separator();
            section_header(ui, "Audio Analysis");
            let audio_track = app.target_audio_track();
            let can_analyze = audio_track.is_some() && !app.editor.is_editing();
            if item(ui, crate::i18n::t("从音频提取音符…"), "", can_analyze) {
                if let Some(track_id) = audio_track {
                    app.open_extract_notes(track_id, ui.ctx());
                }
            }
            if item(ui, crate::i18n::t("检测曲速"), "", can_analyze) {
                if let Some(track_id) = audio_track {
                    app.detect_track_tempo(track_id, ui.ctx());
                }
            }
        });
        ui.menu_button(crate::i18n::t("项目"), |ui| {
            if item(ui, crate::i18n::t("添加歌声音轨…"), "", true) {
                app.editor.add_track();
            }
            if item(ui,crate::i18n::t("Add Instrument Track..."),"",true){app.editor.add_instrument_track();}
            if item(
                ui,
                crate::i18n::t("在走带处插入新组"),
                "",
                !app.editor.current_track().is_instrumental(),
            ) {
                app.editor.add_group();
            }
            if item(ui, crate::i18n::t("添加音频音轨…"), "", true) {
                let id = app.editor.add_instrumental_track();
                app.import_audio(Some(id), &ctx);
            }
            item(ui, crate::i18n::t("设置歌声"), "", false);
        });
        ui.menu_button(crate::i18n::t("走带控制"), |ui| {
            if item(ui, crate::i18n::t("播放 / 暂停"), "Space", true) {
                app.editor.transport.toggle();
            }
            if item(ui, crate::i18n::t("停止"), "Ctrl+Space", true) {
                app.editor.transport.stop();
            }
            if ui
                .checkbox(&mut app.editor.transport.looping, crate::i18n::t("循环播放"))
                .changed()
            {
                app.preferences.looping = app.editor.transport.looping;
            }
            ui.checkbox(
                &mut app.preferences.follow_playhead,
                crate::i18n::t("Follow Playhead"),
            );
            if item(ui, crate::i18n::t("跳到开头"), "", true) {
                app.editor.transport.position = 0;
            }
            if item(ui, crate::i18n::t("跳到结尾"), "Ctrl+End", true) {
                app.editor.transport.position = app.editor.project.end();
            }
        });
        ui.menu_button(crate::i18n::t("脚本"), |ui| {
            super::scripts::menu(app,ui);
        });
        ui.menu_button(crate::i18n::t("其他"), |ui| {
            if item(ui, crate::i18n::t("关于 RynthV"), "", true) {
                app.about = true;
            }
        });
    });
}
pub fn shortcuts(app: &mut App, ctx: &Context) {
    if app.editor.has_performance_edit() {
        return;
    }
    if app.audio_drag.is_some() {
        return;
    }
    if app.view_pan.is_active() {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            app.view_pan.cancel(ctx);
        }
        return;
    }
    if !ctx.text_edit_focused()
        && app.lyric.is_none()
        && app.gesture.is_none()
        && app.group_gesture.is_none()
        && edit::clipboard_events(app, ctx)
    {
        return;
    }
    if ctx.egui_wants_keyboard_input() || app.lyric.is_some() {
        return;
    }
    let command = |key, modifiers| ctx.input_mut(|i| i.consume_key(modifiers, key));
    // COMMAND is ⌘ on macOS and Ctrl elsewhere; matching the platform's
    // primary modifier keeps the registered shortcuts consistent with the
    // hints shown in the menus.
    let ctrl = Modifiers::COMMAND;
    let shift = Modifiers::COMMAND | Modifiers::SHIFT;
    if matches!(app.gesture, Some(super::piano::Gesture::Anchor(_)))
        && super::piano::anchor_keyboard(app, ctx)
    {
        return;
    }
    if app.gesture.is_some() || app.group_gesture.is_some() {
        if command(Key::Escape, Modifiers::NONE) {
            app.editor.cancel();
            app.gesture = None;
            app.group_gesture = None;
        }
        return;
    }
    if command(Key::S, shift) {
        app.save_project(true);
    } else if command(Key::S, ctrl) {
        app.save_project(false);
    }
    if command(Key::I, shift) {
        app.request_file(FileAction::ImportMidi, ctx);
        return;
    }
    if command(Key::N, ctrl) {
        app.request_file(FileAction::New, ctx);
    }
    if command(Key::O, ctrl) {
        app.request_file(FileAction::Open, ctx);
    }
    if command(Key::Z, shift) || command(Key::Y, ctrl) {
        app.editor.redo();
    } else if command(Key::Z, ctrl) {
        app.editor.undo();
    }
    if !app.editor.current_track().is_instrument() && !super::lanes::parameter_active(app) && !super::phonemes::phoneme_active(app)
        && super::piano::anchor_keyboard(app, ctx) {
        return;
    }
    if command(Key::T, Modifiers::ALT | Modifiers::SHIFT) {
        super::retakes::prune(app);
        return;
    } else if command(Key::T, Modifiers::ALT) {
        super::retakes::create(app, RetakeComponent::All);
        return;
    }
    if command(Key::A, ctrl) {
        edit::select_all(app);
    }
    if command(Key::D, ctrl) {
        edit::duplicate(app);
    }
    if !super::lanes::parameter_active(app) && !super::phonemes::phoneme_active(app)
        && !app.editor.current_track().is_instrument() && app.piano_tool != super::piano::Tool::PitchAnchor && command(Key::L, ctrl) {
        super::fill_lyrics::open(app);
        return;
    }
    if (app.editor.group_focus
        || (!super::lanes::parameter_active(app)
            && !super::phonemes::phoneme_active(app)
            && app.piano_tool != super::piano::Tool::PitchAnchor))
        && command(Key::M, ctrl)
    {
        edit::toggle_mute(app);
    }
    if command(Key::B, ctrl) {
        app.view.toggle(Column::Note);
    }
    if edit::vocal_notes_selected(app) {
        if command(Key::ArrowRight, shift) {
            app.commit_lyric();
            app.editor.shift_lyrics(1);
        }
        if command(Key::ArrowLeft, shift) {
            app.commit_lyric();
            app.editor.shift_lyrics(-1);
        }
        if command(Key::A, Modifiers::ALT) {
            edit::create_anchor_points(app);
        }
    }
    if super::lanes::can_simplify(app) && command(Key::S, Modifiers::ALT) {
        super::lanes::simplify_selected(app);
    }
    if edit::can_snap_to_grid(app) && command(Key::G, ctrl) {
        edit::snap_to_grid(app);
    }
    if edit::can_transpose(app) && command(Key::T, ctrl) {
        super::modify_dialogs::open_transpose(app);
        return;
    }
    if command(Key::ArrowUp, ctrl) {
        edit::transpose(app,true);
    }
    if command(Key::ArrowDown, ctrl) {
        edit::transpose(app,false);
    }
    if command(Key::Delete, Modifiers::NONE) {
        edit::delete(app);
    }
    if command(Key::Escape, Modifiers::NONE) {
        edit::clear(app);
    }
    if command(Key::Num1, Modifiers::ALT) {
        app.piano_tool = super::piano::Tool::NoteSelect;
        app.status.clear();
    }
    if command(Key::Num2, Modifiers::ALT) {
        app.piano_tool = super::piano::Tool::NoteDraw;
        app.status.clear();
    }
    if !app.editor.current_track().is_instrument() && command(Key::Num3, Modifiers::ALT) {
        app.commit_lyric();
        app.editor.selected.clear();
        app.piano_tool = super::piano::Tool::PitchAnchor;
        app.show_pitch = true;
        app.status.clear();
    }
    if !app.editor.current_track().is_instrument() && command(Key::Num4, Modifiers::ALT) {
        app.commit_lyric();
        app.piano_tool = super::piano::Tool::PitchDraw;
        app.show_pitch = true;
        app.status.clear();
    }
    if super::lanes::parameter_keyboard(app,ctx) {return;}
    if edit::notes_selected(app) {
        for (key, delta) in [(Key::ArrowUp, 1), (Key::ArrowDown, -1)] {
            if command(key, Modifiers::NONE) {
                edit::transpose_semitones(app, delta);
            }
        }
    }
    for (key, direction) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1)] {
        if command(key, Modifiers::NONE) {
            app.editor.transport.position =
                (app.editor.transport.position + direction * ticks(app.view.step())).max(0);
        }
    }
}
