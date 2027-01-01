fn draw_title_bar(
    ui: &mut egui::Ui,
    rect: Rect,
    title: &str,
    banner: &egui::TextureHandle,
    minimize: bool,
) -> (bool, bool) {
    let painter = ui.painter();
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(rect.width(), 44.0)),
        CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 },
        SURFACE,
    );
    let banner_size = Vec2::new(20.0 * 513.0 / 136.0, 20.0);
    let banner_rect = Rect::from_min_size(rect.min + Vec2::new(20.0, 12.0), banner_size);
    painter.image(
        banner.id(),
        banner_rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
    draw_text(
        painter,
        rect.min + Vec2::new(20.0 + banner_size.x + 12.0, 14.0),
        title,
        13.0,
        MUTED,
        false,
    );
    let mut close = false;
    let mut min = false;
    let close_rect = Rect::from_min_size(rect.min + Vec2::new(rect.width() - 44.0, 0.0), Vec2::new(44.0, 44.0));
    let close_resp = ui.interact(close_rect, ui.make_persistent_id("installer-close"), Sense::click());
    if close_resp.hovered() {
        ui.painter().rect_filled(close_rect.shrink(8.0), 6.0, SURFACE2);
    }
    draw_text(
        ui.painter(),
        close_rect.center() - Vec2::new(5.0, 10.0),
        "×",
        20.0,
        if close_resp.hovered() { TEXT } else { MUTED },
        false,
    );
    if close_resp.clicked() {
        close = true;
    }
    if minimize {
        let min_rect = Rect::from_min_size(rect.min + Vec2::new(rect.width() - 88.0, 0.0), Vec2::new(44.0, 44.0));
        let min_resp = ui.interact(min_rect, ui.make_persistent_id("installer-min"), Sense::click());
        if min_resp.hovered() {
            ui.painter().rect_filled(min_rect.shrink(8.0), 6.0, SURFACE2);
        }
        draw_text(
            ui.painter(),
            min_rect.center() - Vec2::new(5.0, 10.0),
            "–",
            20.0,
            if min_resp.hovered() { TEXT } else { MUTED },
            false,
        );
        if min_resp.clicked() {
            min = true;
        }
    }
    // Drag the frameless window from the title bar.
    let drag_rect = Rect::from_min_size(rect.min, Vec2::new((rect.width() - 96.0).max(0.0), 44.0));
    let drag = ui.interact(drag_rect, ui.make_persistent_id("installer-drag"), Sense::drag());
    if drag.dragged() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    (min, close)
}

fn footer_bar(painter: &egui::Painter, rect: Rect) {
    let bar = Rect::from_min_size(
        Pos2::new(rect.left(), rect.bottom() - 76.0),
        Vec2::new(rect.width(), 76.0),
    );
    painter.rect_filled(
        bar,
        CornerRadius { nw: 0, ne: 0, sw: 12, se: 12 },
        SURFACE,
    );
    painter.line_segment(
        [bar.left_top(), bar.right_top()],
        Stroke::new(1.0, BORDER),
    );
}

impl eframe::App for InstallerApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // The frameless installer draws its own rounded panel; keep the corners
        // outside it fully transparent instead of a dark square.
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let rect = ui.max_rect();
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 12.0, BG);
        self.poll_install();
        if matches!(self.screen, Screen::Installing) && self.rx.is_some() {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        let title = match self.screen {
            Screen::Uninstall | Screen::UninstallDone => t(self.lang, "title.uninstall"),
            _ => t(self.lang, "title.setup"),
        };
        let minimize = matches!(self.screen, Screen::Welcome | Screen::Folder | Screen::Installing | Screen::Finished);
        let (min, close) = draw_title_bar(ui, rect, title, &self.banner, minimize);
        if min {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        if close {
            if self.screen == Screen::Installing {
                self.cancel.store(true, Ordering::Relaxed);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        match self.screen {
            Screen::Welcome => self.welcome(ui, rect),
            Screen::Folder => self.folder(ui, rect),
            Screen::Installing => self.installing(ui, rect),
            Screen::Finished => self.finished(ui, rect),
            Screen::Uninstall => self.uninstall_screen(ui, rect),
            Screen::UninstallDone => self.uninstall_done(ui, rect),
            Screen::Update => {}
        }
    }
}

impl InstallerApp {
    fn welcome(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let painter = ui.painter();
        // Left brand panel, 240px wide, from y=44 to y=444.
        let brand = Rect::from_min_size(rect.min + Vec2::new(0.0, 44.0), Vec2::new(240.0, 400.0));
        gradient_rect(painter, brand, Color32::from_rgb(0x1b, 0x23, 0x38), Color32::from_rgb(0x0e, 0x13, 0x20), false);
        painter.line_segment([brand.right_top(), brand.right_bottom()], Stroke::new(1.0, BORDER));
        painter.line_segment([brand.left_bottom(), brand.right_bottom()], Stroke::new(1.0, BORDER));
        let banner_w = 184.0;
        let banner_rect = Rect::from_min_size(
            brand.min + Vec2::new(28.0, 28.0),
            Vec2::new(banner_w, banner_w * 136.0 / 513.0),
        );
        painter.image(
            self.banner.id(),
            banner_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        draw_text(
            painter,
            brand.min + Vec2::new(28.0, 92.0),
            t(self.lang, "brand.subtitle"),
            12.0,
            MUTED,
            false,
        );
        let version_text = version_label(self.lang);
        let pill = Rect::from_min_size(brand.min + Vec2::new(28.0, 126.0), Vec2::new(128.0, 28.0));
        painter.rect_filled(pill, 14.0, SURFACE2);
        painter.rect_stroke(pill, 14.0, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
        painter.text(pill.center(), Align2::CENTER_CENTER, version_text, FontId::proportional(12.0), TEXT);

        // Right content.
        let x = rect.left() + 240.0 + 40.0;
        let width = 520.0 - 80.0;
        let mut y = rect.top() + 44.0 + 40.0;
        draw_text(painter, Pos2::new(x, y), t(self.lang, "welcome.heading"), 24.0, TEXT, true);
        y += 42.0;
        y += draw_wrapped(
            painter,
            Pos2::new(x, y),
            width,
            t(self.lang, "welcome.body"),
            14.0,
            MUTED,
        ) + 18.0;
        let location = location_line(self.lang, &self.target);
        let rows = [t(self.lang, "welcome.bundle"), location.as_str(), t(self.lang, "welcome.safe")];
        for (index, text) in rows.iter().enumerate() {
            let center = Pos2::new(x + 9.0, y + 10.0);
            match index {
                0 => draw_check_circle(painter, center, 9.0, PRIMARY, false),
                1 => draw_folder_icon(painter, center, PRIMARY),
                _ => draw_shield_icon(painter, center, PRIMARY),
            }
            draw_wrapped(painter, Pos2::new(x + 32.0, y), width - 32.0, text, 14.0, TEXT);
            y += 34.0;
        }
        if let Some(error) = &self.error {
            draw_wrapped(painter, Pos2::new(x, y + 8.0), width, error, 13.0, Color32::from_rgb(0xff, 0x9a, 0x9a));
        }
        self.install_footer(ui, rect, t(self.lang, "footer.welcome"), t(self.lang, "cancel"), t(self.lang, "next"), 1);
    }

    fn folder(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let x = rect.left() + 44.0;
        let width = 672.0;
        let mut y = rect.top() + 44.0 + 38.0;
        let painter = ui.painter().clone();
        draw_text(&painter, Pos2::new(x, y), t(self.lang, "folder.heading"), 24.0, TEXT, true);
        y += 42.0;
        y += draw_wrapped(&painter, Pos2::new(x, y), width, t(self.lang, "folder.body"), 14.0, MUTED) + 24.0;
        draw_text(&painter, Pos2::new(x, y), t(self.lang, "folder.destination"), 12.0, MUTED, false);
        y += 24.0;
        let input_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(520.0, 42.0));
        painter.rect_filled(input_rect, 10.0, SURFACE2);
        painter.rect_stroke(input_rect, 10.0, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(input_rect.shrink2(Vec2::new(12.0, 8.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let edit = egui::TextEdit::singleline(&mut self.target_input)
            .frame(egui::Frame::NONE)
            .text_color(TEXT)
            .font(FontId::proportional(14.0));
        child.add_sized([496.0, 26.0], edit);
        let browse_rect = Rect::from_min_size(Pos2::new(input_rect.right() + 12.0, y), Vec2::new(140.0, 42.0));
        let browse = draw_button(ui, browse_rect, t(self.lang, "browse"), false, false, true);
        if browse.clicked() {
            let start = PathBuf::from(expand_home(self.target_input.trim()));
            let start = if start.is_dir() {
                start
            } else {
                start.parent().map(Path::to_path_buf).unwrap_or(start)
            };
            if let Some(folder) = rfd::FileDialog::new().set_directory(start).pick_folder() {
                self.target_input = folder.display().to_string();
                self.free_space = free_space_bytes(self.kind, &folder);
            }
        }
        y += 56.0;
        draw_text(
            &painter,
            Pos2::new(x, y),
            &format_space_line(self.payload_size, self.free_space, self.lang),
            12.0,
            MUTED,
            false,
        );
        y += 38.0;
        let menu_label = if self.kind == PlatformKind::Windows {
            t(self.lang, "folder.menu.windows")
        } else {
            t(self.lang, "folder.menu.linux")
        };
        let desktop_label = t(self.lang, "folder.desktop");
        let launch_label = t(self.lang, "folder.launch");
        draw_checkbox(ui, Rect::from_min_size(Pos2::new(x, y), Vec2::new(620.0, 24.0)), &mut self.desktop, desktop_label);
        y += 32.0;
        draw_checkbox(ui, Rect::from_min_size(Pos2::new(x, y), Vec2::new(620.0, 24.0)), &mut self.start_menu, menu_label);
        y += 32.0;
        draw_checkbox(ui, Rect::from_min_size(Pos2::new(x, y), Vec2::new(620.0, 24.0)), &mut self.launch_after, launch_label);
        y += 36.0;
        if let Some(error) = &self.error {
            draw_wrapped(&painter, Pos2::new(x, y), width, error, 13.0, Color32::from_rgb(0xff, 0x9a, 0x9a));
        }
        let note = if self.kind == PlatformKind::Windows {
            t(self.lang, "folder.silent.windows")
        } else {
            t(self.lang, "folder.silent.linux")
        };
        self.install_footer(ui, rect, note, t(self.lang, "back"), t(self.lang, "install"), 0);
    }

    fn installing(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let x = rect.left() + 44.0;
        let width = 672.0;
        let mut y = rect.top() + 44.0 + 46.0;
        let painter = ui.painter().clone();
        draw_text(&painter, Pos2::new(x, y), t(self.lang, "installing.heading"), 24.0, TEXT, true);
        y += 44.0;
        let step_text = match self.progress.step {
            0 => t(self.lang, "installing.step.files"),
            1 => t(self.lang, "installing.step.resources"),
            2 => t(self.lang, "installing.step.shortcuts"),
            _ => t(self.lang, "installing.step.shortcuts"),
        };
        let step_text = if self.error.is_some() {
            t(self.lang, "installing.error")
        } else if self.confirm_cancel {
            t(self.lang, "installing.confirm")
        } else {
            step_text
        };
        let color = if self.error.is_some() { Color32::from_rgb(0xff, 0x9a, 0x9a) } else { MUTED };
        y += draw_wrapped(&painter, Pos2::new(x, y), width, step_text, 14.0, color) + 28.0;
        let fraction = percent(self.progress.done, self.progress.total) as f32 / 100.0;
        let bar = Rect::from_min_size(Pos2::new(x, y), Vec2::new(width, 10.0));
        draw_progress_bar(&painter, bar, fraction);
        y += 26.0;
        let pct = format!("%{}", percent(self.progress.done, self.progress.total));
        draw_text(&painter, Pos2::new(x, y), &pct, 14.0, PRIMARY, true);
        let detail = format_progress_detail(
            self.progress.done,
            self.progress.total,
            self.progress.started.elapsed(),
            self.lang,
        );
        painter.text(
            Pos2::new(x + width, y),
            Align2::RIGHT_TOP,
            detail,
            FontId::proportional(12.0),
            MUTED,
        );
        y += 42.0;
        let labels = [
            t(self.lang, "installing.row.files"),
            t(self.lang, "installing.row.resources"),
            t(self.lang, "installing.row.shortcuts"),
        ];
        for (index, label) in labels.iter().enumerate() {
            let center = Pos2::new(x + 10.0, y + 10.0);
            let index = index as u8;
            if self.progress.step > index || (self.progress.step == index && fraction >= 1.0) {
                draw_check_circle(&painter, center, 8.0, ACCENT, true);
            } else if self.progress.step == index {
                draw_download_icon(&painter, center, 8.0, PRIMARY);
            } else {
                draw_check_circle(&painter, center, 8.0, MUTED, false);
            }
            draw_text(&painter, Pos2::new(x + 30.0, y + 2.0), label, 14.0, if self.progress.step == index { TEXT } else { MUTED }, false);
            y += 32.0;
        }
        if let Some(error) = &self.error {
            draw_wrapped(&painter, Pos2::new(x, y + 8.0), width, error, 13.0, Color32::from_rgb(0xff, 0x9a, 0x9a));
        }
        if self.confirm_cancel {
            self.install_footer(ui, rect, t(self.lang, "installing.footer"), t(self.lang, "installing.confirm.keep"), t(self.lang, "installing.confirm.cancel"), 2);
        } else if self.error.is_some() {
            self.install_footer(ui, rect, t(self.lang, "installing.footer"), t(self.lang, "back"), t(self.lang, "close"), 3);
        } else {
            self.install_footer(ui, rect, t(self.lang, "installing.footer"), t(self.lang, "cancel"), "", 4);
        }
    }

    fn finished(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let x = rect.left() + 44.0;
        let width = 672.0;
        let mut y = rect.top() + 44.0 + 24.0;
        let painter = ui.painter().clone();
        let banner_h = 34.0;
        let banner_rect = Rect::from_min_size(
            Pos2::new(x, y),
            Vec2::new(banner_h * 513.0 / 136.0, banner_h),
        );
        painter.image(
            self.banner.id(),
            banner_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        y += banner_h + 16.0;
        let badge = Rect::from_min_size(Pos2::new(x, y), Vec2::splat(56.0));
        draw_badge(&painter, badge);
        draw_check(&painter, badge.center(), 15.0, ON_PRIMARY);
        y += 78.0;
        draw_text(&painter, Pos2::new(x, y), t(self.lang, "finished.heading"), 24.0, TEXT, true);
        y += 44.0;
        y += draw_wrapped(&painter, Pos2::new(x, y), width, t(self.lang, "finished.body"), 14.0, MUTED) + 28.0;
        draw_checkbox(ui, Rect::from_min_size(Pos2::new(x, y), Vec2::new(400.0, 24.0)), &mut self.launch_after, t(self.lang, "finished.launch"));
        y += 36.0;
        if let Some(error) = &self.error {
            draw_wrapped(&painter, Pos2::new(x, y), width, error, 13.0, Color32::from_rgb(0xff, 0x9a, 0x9a));
        }
        let note = footer_folder_line(self.lang, &self.target);
        self.install_footer(ui, rect, &note, "", t(self.lang, "finish"), 5);
    }

    /// action: 0 back/install, 1 cancel/next, 2 keep/cancel-confirm,
    /// 3 back/close, 4 cancel only, 5 finish.
    fn install_footer(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        note: &str,
        ghost: &str,
        primary: &str,
        action: u8,
    ) {
        let painter = ui.painter().clone();
        footer_bar(&painter, rect);
        draw_text(
            &painter,
            Pos2::new(rect.left() + 36.0, rect.bottom() - 43.0),
            note,
            12.0,
            MUTED,
            false,
        );
        let mut cursor = rect.right() - 36.0;
        let primary_width = if primary.is_empty() {
            0.0
        } else if action == 5 { 100.0 } else if action == 0 || action == 1 { 118.0 } else { 140.0 };
        if !primary.is_empty() {
            let p_rect = Rect::from_min_size(
                Pos2::new(cursor - primary_width, rect.bottom() - 56.0),
                Vec2::new(primary_width, 38.0),
            );
            let arrow = action == 1;
            let enabled = action != 4;
            if draw_button(ui, p_rect, primary, true, arrow, enabled).clicked() && enabled {
                match action {
                    0 => self.begin_install(&ui.ctx().clone()),
                    1 => {
                        self.target = PathBuf::from(expand_home(self.target_input.trim()));
                        self.free_space = free_space_bytes(self.kind, &self.target);
                        self.error = None;
                        self.screen = Screen::Folder;
                    }
                    2 => {
                        self.confirm_cancel = true;
                        self.cancel.store(true, Ordering::Relaxed);
                    }
                    3 => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                    5 => {
                        if self.launch_after {
                            let app = self.target.join(self.kind.app_binary());
                            let mut command = Command::new(&app);
                            command.current_dir(&self.target);
                            if let Err(error) = command.spawn() {
                                self.error = Some(format!("{}: {error}", t(self.lang, "finished.launch")));
                            }
                        }
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    _ => {}
                }
            }
            cursor -= primary_width + 12.0;
        }
        if !ghost.is_empty() {
            let ghost_width = if action == 2 { 130.0 } else if action == 1 || action == 0 { 96.0 } else if action == 4 { 100.0 } else { 96.0 };
            let g_rect = Rect::from_min_size(
                Pos2::new(cursor - ghost_width, rect.bottom() - 56.0),
                Vec2::new(ghost_width, 38.0),
            );
            if draw_button(ui, g_rect, ghost, false, false, true).clicked() {
                match action {
                    0 => {
                        if self.rx.is_none() {
                            self.screen = Screen::Folder;
                        }
                    }
                    1 => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                    2 => self.confirm_cancel = false,
                    3 => {
                        if self.rx.is_none() {
                            self.screen = Screen::Folder;
                        }
                    }
                    4 => {
                        self.confirm_cancel = true;
                    }
                    _ => {}
                }
            }
        }
    }

    fn uninstall_screen(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let x = rect.left() + 44.0;
        let width = 672.0;
        let mut y = rect.top() + 44.0 + 36.0;
        let painter = ui.painter().clone();
        draw_text(&painter, Pos2::new(x, y), t(self.lang, "uninstall.heading"), 24.0, TEXT, true);
        y += 42.0;
        y += draw_wrapped(&painter, Pos2::new(x, y), width, t(self.lang, "uninstall.body"), 14.0, MUTED) + 20.0;
        let info = Rect::from_min_size(Pos2::new(x, y), Vec2::new(width, 44.0));
        painter.rect_filled(info, 10.0, SURFACE);
        painter.rect_stroke(info, 10.0, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
        draw_shield_icon(&painter, Pos2::new(info.left() + 22.0, info.center().y), ACCENT);
        draw_text(
            &painter,
            Pos2::new(info.left() + 42.0, info.center().y - 9.0),
            if self.kind == PlatformKind::Windows {
                t(self.lang, "uninstall.info.windows")
            } else {
                t(self.lang, "uninstall.info.linux")
            },
            13.0,
            MUTED,
            false,
        );
        y += 62.0;
        draw_checkbox(ui, Rect::from_min_size(Pos2::new(x, y), Vec2::new(600.0, 24.0)), &mut self.purge, t(self.lang, "uninstall.purge"));
        y += 36.0;
        if let Some(error) = &self.error {
            draw_wrapped(&painter, Pos2::new(x, y), width, error, 13.0, Color32::from_rgb(0xff, 0x9a, 0x9a));
        }
        footer_bar(&painter, rect);
        draw_text(
            &painter,
            Pos2::new(rect.left() + 36.0, rect.bottom() - 43.0),
            t(self.lang, "uninstall.footer"),
            12.0,
            MUTED,
            false,
        );
        let primary_rect = Rect::from_min_size(Pos2::new(rect.right() - 36.0 - 124.0, rect.bottom() - 56.0), Vec2::new(124.0, 38.0));
        let ghost_rect = Rect::from_min_size(Pos2::new(primary_rect.left() - 12.0 - 96.0, rect.bottom() - 56.0), Vec2::new(96.0, 38.0));
        if draw_button(ui, ghost_rect, t(self.lang, "cancel"), false, false, true).clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if draw_button(ui, primary_rect, t(self.lang, "uninstall"), true, false, true).clicked() {
            let plan = uninstall_plan(self.purge, self.purge, false);
            self.purged = plan.purge_user_data;
            match run_uninstall(self.kind, &self.target, plan.purge_user_data) {
                Ok(()) => {
                    self.error = None;
                    if cfg!(windows) {
                        // The detached cleanup removes this running uninstaller
                        // after the window closes.
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    } else {
                        self.screen = Screen::UninstallDone;
                    }
                }
                Err(error) => self.error = Some(error),
            }
        }
    }

    fn uninstall_done(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let x = rect.left() + 44.0;
        let width = 672.0;
        let mut y = rect.top() + 44.0 + 24.0;
        let painter = ui.painter().clone();
        let banner_h = 34.0;
        let banner_rect = Rect::from_min_size(
            Pos2::new(x, y),
            Vec2::new(banner_h * 513.0 / 136.0, banner_h),
        );
        painter.image(
            self.banner.id(),
            banner_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        y += banner_h + 16.0;
        let badge = Rect::from_min_size(Pos2::new(x, y), Vec2::splat(56.0));
        draw_badge(&painter, badge);
        draw_check(&painter, badge.center(), 15.0, ON_PRIMARY);
        y += 78.0;
        draw_text(&painter, Pos2::new(x, y), t(self.lang, "uninstall.done.heading"), 24.0, TEXT, true);
        y += 44.0;
        let body = if self.purged {
            t(self.lang, "uninstall.done.purged")
        } else {
            t(self.lang, "uninstall.done.body")
        };
        draw_wrapped(&painter, Pos2::new(x, y), width, body, 14.0, MUTED);
        footer_bar(&painter, rect);
        let close_rect = Rect::from_min_size(Pos2::new(rect.right() - 36.0 - 100.0, rect.bottom() - 56.0), Vec2::new(100.0, 38.0));
        if draw_button(ui, close_rect, t(self.lang, "close"), true, false, true).clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}
