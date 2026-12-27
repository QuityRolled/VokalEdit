struct InstallerApp {
    kind: PlatformKind,
    lang: Lang,
    screen: Screen,
    target: PathBuf,
    target_input: String,
    desktop: bool,
    start_menu: bool,
    launch_after: bool,
    progress: ProgressState,
    rx: Option<Receiver<InstallEvent>>,
    cancel: Arc<AtomicBool>,
    confirm_cancel: bool,
    error: Option<String>,
    payload: Arc<Vec<u8>>,
    source: Option<Arc<PathBuf>>,
    payload_size: u64,
    free_space: u64,
    purge: bool,
    purged: bool,
    banner: egui::TextureHandle,
    logo: egui::TextureHandle,
}

impl InstallerApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        kind: PlatformKind,
        lang: Lang,
        uninstall_mode: bool,
        purge_arg: bool,
        target: PathBuf,
        payload: Arc<Vec<u8>>,
        source: Option<Arc<PathBuf>>,
        payload_size: u64,
    ) -> Self {
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        cc.egui_ctx.style_mut_of(egui::Theme::Dark, |style| {
            style.visuals.extreme_bg_color = SURFACE2;
            style.visuals.selection.bg_fill = PRIMARY;
            style.visuals.selection.stroke = Stroke::new(1.0, ON_PRIMARY);
            style.visuals.widgets.inactive.corner_radius = CornerRadius::same(10);
            style.visuals.widgets.hovered.corner_radius = CornerRadius::same(10);
            style.visuals.widgets.active.corner_radius = CornerRadius::same(10);
            style.spacing.item_spacing = Vec2::splat(8.0);
        });
        let banner = load_texture(&cc.egui_ctx, "installer-banner", BANNER_PNG);
        let logo = load_texture(&cc.egui_ctx, "installer-logo", LOGO_PNG);
        Self {
            kind,
            lang,
            screen: if uninstall_mode {
                Screen::Uninstall
            } else {
                Screen::Welcome
            },
            target_input: target.display().to_string(),
            target,
            desktop: true,
            start_menu: true,
            launch_after: true,
            progress: ProgressState::default(),
            rx: None,
            cancel: Arc::new(AtomicBool::new(false)),
            confirm_cancel: false,
            error: None,
            payload,
            source,
            payload_size,
            free_space: 0,
            purge: uninstall_mode && purge_arg,
            purged: false,
            banner,
            logo,
        }
    }

    fn begin_install(&mut self, ctx: &egui::Context) {
        let text = self.target_input.trim();
        let target = PathBuf::from(expand_home(text));
        if target.as_os_str().is_empty() {
            self.error = Some("Install folder is empty.".into());
            return;
        }
        self.target = target;
        self.error = None;
        self.confirm_cancel = false;
        self.progress = ProgressState {
            done: 0,
            total: self.payload_size.max(1),
            step: 0,
            started: Instant::now(),
        };
        self.cancel = Arc::new(AtomicBool::new(false));
        self.screen = Screen::Installing;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let payload = self.payload.clone();
        let source = self.source.clone();
        let target = self.target.clone();
        let options = InstallOptions {
            desktop_shortcut: self.desktop,
            start_menu: self.start_menu,
            launch: self.launch_after,
            silent: false,
        };
        let kind = self.kind;
        let cancel = self.cancel.clone();
        let repaint_ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut progress = |done: u64, total: u64, step: u8| {
                let _ = tx.send(InstallEvent::Progress { done, total, step });
                repaint_ctx.request_repaint();
            };
            let result = run_install(
                kind,
                &payload,
                source.as_deref().map(PathBuf::as_path),
                &target,
                &options,
                &mut progress,
                &cancel,
            )
            .map(|_| target);
            let _ = tx.send(InstallEvent::Done(result));
            repaint_ctx.request_repaint();
        });
    }

    fn poll_install(&mut self) {
        let Some(rx) = self.rx.take() else {
            return;
        };
        let mut keep = true;
        while let Ok(event) = rx.try_recv() {
            match event {
                InstallEvent::Progress { done, total, step } => {
                    self.progress.done = done;
                    self.progress.total = total.max(1);
                    self.progress.step = step;
                }
                InstallEvent::Done(result) => {
                    keep = false;
                    match result {
                        Ok(path) => {
                            self.target = path;
                            self.target_input = self.target.display().to_string();
                            self.screen = Screen::Finished;
                            self.purged = false;
                        }
                        Err(error) if error == CANCEL_MARKER => {
                            self.screen = Screen::Folder;
                            self.error = Some(t(self.lang, "installing.cancelled").to_owned());
                            self.confirm_cancel = false;
                        }
                        Err(error) => {
                            self.error = Some(error);
                            self.confirm_cancel = false;
                        }
                    }
                }
            }
        }
        if keep {
            self.rx = Some(rx);
        }
    }
}

fn load_texture(ctx: &egui::Context, name: &str, png: &[u8]) -> egui::TextureHandle {
    if let Ok(image) = image::load_from_memory(png) {
        let rgba = image.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
        ctx.load_texture(name, color, egui::TextureOptions::LINEAR)
    } else {
        ctx.load_texture(
            name,
            egui::ColorImage::new([1, 1], vec![Color32::TRANSPARENT]),
            egui::TextureOptions::LINEAR,
        )
    }
}

fn gradient_rect(painter: &egui::Painter, rect: Rect, c1: Color32, c2: Color32, horizontal: bool) {
    let mut mesh = egui::Mesh::default();
    let (tl, tr, bl, br) = if horizontal {
        (c1, c2, c1, c2)
    } else {
        (c1, c1, c2, c2)
    };
    let base = mesh.vertices.len() as u32;
    for (pos, color) in [
        (rect.left_top(), tl),
        (rect.right_top(), tr),
        (rect.left_bottom(), bl),
        (rect.right_bottom(), br),
    ] {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: egui::epaint::WHITE_UV,
            color,
        });
    }
    mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base + 1, base + 3, base + 2]);
    painter.add(egui::Shape::mesh(mesh));
}

fn draw_text(
    painter: &egui::Painter,
    pos: Pos2,
    text: &str,
    size: f32,
    color: Color32,
    strong: bool,
) {
    let _ = strong;
    painter.text(
        pos,
        Align2::LEFT_TOP,
        text,
        FontId::proportional(size),
        color,
    );
}

fn draw_wrapped(
    painter: &egui::Painter,
    pos: Pos2,
    width: f32,
    text: &str,
    size: f32,
    color: Color32,
) -> f32 {
    let galley = painter.layout(
        text.to_owned(),
        FontId::proportional(size),
        color,
        width.max(32.0),
    );
    let height = galley.size().y;
    painter.galley(pos, galley, color);
    height
}

fn draw_button(
    ui: &mut egui::Ui,
    rect: Rect,
    text: &str,
    primary: bool,
    arrow: bool,
    enabled: bool,
) -> egui::Response {
    let id = ui.make_persistent_id(("installer-button", rect.left() as i32, rect.top() as i32, text));
    let response = ui.interact(rect, id, Sense::click());
    let hovered = response.hovered() && enabled;
    let painter = ui.painter();
    if primary {
        let fill = if !enabled {
            PRIMARY.gamma_multiply(0.4)
        } else if hovered {
            Color32::from_rgb(0xff, 0x96, 0xc6)
        } else {
            PRIMARY
        };
        painter.rect_filled(rect, 10.0, fill);
        let label = if arrow {
            format!("{text}  →")
        } else {
            text.to_owned()
        };
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(14.0),
            ON_PRIMARY,
        );
    } else {
        let fill = if hovered { SURFACE2 } else { Color32::TRANSPARENT };
        painter.rect_filled(rect, 10.0, fill);
        painter.rect_stroke(rect, 10.0, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(14.0),
            if enabled { TEXT } else { MUTED },
        );
    }
    response
}

fn draw_checkbox(ui: &mut egui::Ui, rect: Rect, checked: &mut bool, label: &str) -> bool {
    let id = ui.make_persistent_id(("installer-check", rect.left() as i32, rect.top() as i32));
    let response = ui.interact(rect, id, Sense::click());
    if response.clicked() {
        *checked = !*checked;
    }
    let box_rect = Rect::from_min_size(rect.min + Vec2::new(0.0, 2.0), Vec2::splat(18.0));
    let painter = ui.painter();
    if *checked {
        painter.rect_filled(box_rect, 4.0, PRIMARY);
        draw_check(painter, box_rect.center(), 5.0, ON_PRIMARY);
    } else {
        painter.rect_filled(box_rect, 4.0, SURFACE);
        painter.rect_stroke(box_rect, 4.0, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
    }
    draw_text(
        painter,
        Pos2::new(rect.left() + 28.0, rect.top() + 1.0),
        label,
        14.0,
        TEXT,
        false,
    );
    response.clicked()
}

fn draw_check(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let stroke = Stroke::new(2.0, color);
    let a = center + Vec2::new(-radius * 0.65, 0.0);
    let b = center + Vec2::new(-radius * 0.15, radius * 0.55);
    let c = center + Vec2::new(radius * 0.75, -radius * 0.55);
    painter.line_segment([a, b], stroke);
    painter.line_segment([b, c], stroke);
}

fn draw_check_circle(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32, filled: bool) {
    if filled {
        painter.circle_filled(center, radius, color);
        draw_check(painter, center, radius * 0.55, ON_PRIMARY);
    } else {
        painter.circle_stroke(center, radius, Stroke::new(1.5, color));
        draw_check(painter, center, radius * 0.55, color);
    }
}

fn draw_folder_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let r = Rect::from_center_size(center, Vec2::new(18.0, 14.0));
    painter.rect_stroke(r, 2.0, Stroke::new(1.8, color), egui::StrokeKind::Inside);
    painter.line_segment(
        [r.left_top(), r.left_top() + Vec2::new(6.0, 0.0)],
        Stroke::new(2.0, color),
    );
    painter.line_segment(
        [r.left_top() + Vec2::new(6.0, 0.0), r.left_top() + Vec2::new(8.0, 3.0)],
        Stroke::new(1.8, color),
    );
}

fn draw_shield_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let points = vec![
        center + Vec2::new(0.0, -8.0),
        center + Vec2::new(7.0, -4.5),
        center + Vec2::new(6.0, 3.0),
        center + Vec2::new(0.0, 8.0),
        center + Vec2::new(-6.0, 3.0),
        center + Vec2::new(-7.0, -4.5),
    ];
    painter.add(egui::Shape::convex_polygon(points, Color32::TRANSPARENT, Stroke::new(1.6, color)));
}

fn draw_download_icon(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let stroke = Stroke::new(2.0, color);
    painter.line_segment([center + Vec2::new(0.0, -radius), center + Vec2::new(0.0, radius * 0.45)], stroke);
    painter.line_segment([center + Vec2::new(-radius * 0.55, 0.0), center + Vec2::new(0.0, radius * 0.5)], stroke);
    painter.line_segment([center + Vec2::new(radius * 0.55, 0.0), center + Vec2::new(0.0, radius * 0.5)], stroke);
    painter.line_segment(
        [center + Vec2::new(-radius * 0.8, radius * 0.85), center + Vec2::new(radius * 0.8, radius * 0.85)],
        stroke,
    );
}

fn draw_badge(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, 16.0, PRIMARY);
    let inner = rect.shrink(1.0);
    // Four-corner diagonal blend approximates the 135deg gradient.
    let mix = Color32::from_rgb(
        ((u16::from(PRIMARY.r()) + u16::from(ACCENT.r())) / 2) as u8,
        ((u16::from(PRIMARY.g()) + u16::from(ACCENT.g())) / 2) as u8,
        ((u16::from(PRIMARY.b()) + u16::from(ACCENT.b())) / 2) as u8,
    );
    let mut mesh = egui::Mesh::default();
    let base = mesh.vertices.len() as u32;
    for (pos, color) in [
        (inner.left_top(), PRIMARY),
        (inner.right_top(), mix),
        (inner.left_bottom(), mix),
        (inner.right_bottom(), ACCENT),
    ] {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: egui::epaint::WHITE_UV,
            color,
        });
    }
    mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base + 1, base + 3, base + 2]);
    painter.add(egui::Shape::mesh(mesh));
}

fn draw_progress_bar(painter: &egui::Painter, rect: Rect, fraction: f32) {
    painter.rect_filled(rect, rect.height() / 2.0, TRACK);
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction > 0.0 {
        let fill = Rect::from_min_size(rect.min, Vec2::new(rect.width() * fraction, rect.height()));
        let clipped = painter.with_clip_rect(fill);
        gradient_rect(&clipped, fill, PRIMARY, ACCENT, true);
    }
}
