use std::{
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

use egui::{
    Align, Color32, ComboBox, Layout, RichText, Rounding, ScrollArea, Stroke, TextEdit,
    TextureHandle, Vec2, ViewportCommand, WindowLevel,
};

use crate::{
    capture,
    clipboard::{self, LoadedImage},
    ocr::{self, OcrLanguage, OcrOutput},
    snip_overlay::{SnipAction, SnipOverlay},
};

const VI_INSTALL_CMD: &str = "Add-WindowsCapability -Online -Name Language.OCR~~~vi-VN~0.0.1.0";

enum WorkerMessage {
    OcrFinished {
        job_id: u64,
        result: Result<OcrOutput, String>,
    },
    ScreenCaptured(Result<LoadedImage, String>),
}

pub struct SnapOcrApp {
    // OCR language state
    languages: Vec<OcrLanguage>,
    selected_lang: Option<String>,
    show_vi_hint: bool,

    // Image & preview state
    current_image: Option<LoadedImage>,
    preview_texture: Option<TextureHandle>,

    // Recognized text state
    recognized_text: String,
    last_elapsed_ms: Option<u128>,
    auto_copy: bool,
    copy_flash_until: Option<Instant>,

    // Status & background worker
    status_message: String,
    status_is_error: bool,
    is_processing_ocr: bool,
    next_job_id: u64,
    active_job_id: u64,
    rx: Receiver<WorkerMessage>,
    tx: mpsc::Sender<WorkerMessage>,

    // Fullscreen snip mode
    snip_overlay: Option<SnipOverlay>,
    waiting_for_snip_capture: bool,
}

impl SnapOcrApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let languages = ocr::list_available_languages();
        let selected_lang = ocr::pick_default_language(&languages);
        let show_vi_hint = !ocr::has_vietnamese_pack(&languages);
        let (tx, rx) = mpsc::channel();

        let status_message = if languages.is_empty() {
            "Không tìm thấy gói Windows OCR nào trên máy.".to_string()
        } else {
            "Sẵn sàng — Dán ảnh (Ctrl+V), kéo-thả file hoặc bấm Chụp màn hình.".to_string()
        };

        Self {
            languages,
            selected_lang,
            show_vi_hint,
            current_image: None,
            preview_texture: None,
            recognized_text: String::new(),
            last_elapsed_ms: None,
            auto_copy: true,
            copy_flash_until: None,
            status_message,
            status_is_error: false,
            is_processing_ocr: false,
            next_job_id: 1,
            active_job_id: 0,
            rx,
            tx,
            snip_overlay: None,
            waiting_for_snip_capture: false,
        }
    }

    fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_message = msg.into();
        self.status_is_error = is_error;
    }

    fn refresh_languages(&mut self) {
        let langs = ocr::list_available_languages();
        self.show_vi_hint = !ocr::has_vietnamese_pack(&langs);

        let keep_current = self
            .selected_lang
            .as_ref()
            .is_some_and(|cur| langs.iter().any(|l| &l.tag == cur));

        let should_upgrade_to_vi = ocr::has_vietnamese_pack(&langs)
            && !self
                .selected_lang
                .as_deref()
                .unwrap_or("")
                .to_ascii_lowercase()
                .starts_with("vi");

        if !keep_current || should_upgrade_to_vi {
            self.selected_lang = ocr::pick_default_language(&langs);
        }

        let count = langs.len();
        self.languages = langs;
        self.set_status(
            format!("Đã tải lại danh sách ({count} ngôn ngữ Windows OCR)."),
            false,
        );
    }

    fn load_and_run_ocr(&mut self, ctx: &egui::Context, img: LoadedImage) {
        let color_image = egui::ColorImage::from_rgba_unmultiplied(
            [img.width as usize, img.height as usize],
            &img.rgba,
        );
        self.preview_texture =
            Some(ctx.load_texture("ocr_preview", color_image, egui::TextureOptions::LINEAR));
        self.current_image = Some(img);
        self.trigger_ocr_on_current_image(ctx);
    }

    fn trigger_ocr_on_current_image(&mut self, ctx: &egui::Context) {
        let Some(img) = self.current_image.clone() else {
            return;
        };

        let job_id = self.next_job_id;
        self.next_job_id += 1;
        self.active_job_id = job_id;
        self.is_processing_ocr = true;
        self.set_status("Đang nhận diện chữ trong ảnh...", false);

        let lang_tag = self.selected_lang.clone();
        let tx = self.tx.clone();
        let repaint_ctx = ctx.clone();

        thread::spawn(move || {
            let result = ocr::recognize_rgba(img.width, img.height, &img.rgba, lang_tag.as_deref());
            let _ = tx.send(WorkerMessage::OcrFinished { job_id, result });
            repaint_ctx.request_repaint();
        });
    }

    fn start_screen_snip(&mut self, ctx: &egui::Context) {
        if self.waiting_for_snip_capture || self.snip_overlay.is_some() {
            return;
        }
        self.waiting_for_snip_capture = true;
        self.set_status("Đang chụp màn hình...", false);

        // Hide main window before capturing so it doesn't cover the target text
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));

        let tx = self.tx.clone();
        let repaint_ctx = ctx.clone();

        thread::spawn(move || {
            thread::sleep(Duration::from_millis(220));
            let res = capture::capture_primary_screen();
            let _ = tx.send(WorkerMessage::ScreenCaptured(res));
            // Wake hidden Windows/winit window so `update()` is guaranteed to run
            repaint_ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            repaint_ctx.request_repaint();
        });
    }

    fn exit_snip_mode(&mut self, ctx: &egui::Context) {
        self.snip_overlay = None;
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        ctx.send_viewport_cmd(ViewportCommand::Decorations(true));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    fn paste_from_clipboard(&mut self, ctx: &egui::Context) {
        match clipboard::read_image_from_clipboard() {
            Ok(img) => self.load_and_run_ocr(ctx, img),
            Err(err) => self.set_status(err, true),
        }
    }

    fn open_file_dialog(&mut self, ctx: &egui::Context) {
        let picked = rfd::FileDialog::new()
            .set_title("Chọn ảnh cần copy chữ")
            .add_filter(
                "Ảnh (PNG, JPG, BMP, WEBP)",
                &["png", "jpg", "jpeg", "bmp", "webp"],
            )
            .pick_file();

        if let Some(path) = picked {
            match clipboard::load_image_from_path(&path) {
                Ok(img) => self.load_and_run_ocr(ctx, img),
                Err(err) => self.set_status(err, true),
            }
        }
    }

    fn copy_recognized_text(&mut self) {
        if self.recognized_text.is_empty() {
            self.set_status("Chưa có chữ để copy.", true);
            return;
        }
        match clipboard::copy_text_to_clipboard(&self.recognized_text) {
            Ok(()) => {
                self.copy_flash_until = Some(Instant::now() + Duration::from_secs(2));
                self.set_status("Đã copy văn bản vào Clipboard.", false);
            }
            Err(err) => self.set_status(err, true),
        }
    }

    fn poll_worker(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                WorkerMessage::OcrFinished { job_id, result } => {
                    if job_id != self.active_job_id {
                        continue;
                    }
                    self.is_processing_ocr = false;
                    match result {
                        Ok(out) => {
                            self.recognized_text = out.text;
                            self.last_elapsed_ms = Some(out.elapsed_ms);

                            if self.recognized_text.is_empty() {
                                self.set_status(
                                    format!(
                                        "Không phát hiện chữ trong ảnh ({} ms).",
                                        out.elapsed_ms
                                    ),
                                    false,
                                );
                            } else if self.auto_copy {
                                match clipboard::copy_text_to_clipboard(&self.recognized_text) {
                                    Ok(()) => {
                                        self.copy_flash_until =
                                            Some(Instant::now() + Duration::from_secs(2));
                                        self.set_status(
                                            format!(
                                                "Đã nhận diện {} dòng & tự động copy vào Clipboard ({} ms).",
                                                out.line_count, out.elapsed_ms
                                            ),
                                            false,
                                        );
                                    }
                                    Err(err) => self.set_status(err, true),
                                }
                            } else {
                                self.set_status(
                                    format!(
                                        "Đã nhận diện {} dòng ({} ms).",
                                        out.line_count, out.elapsed_ms
                                    ),
                                    false,
                                );
                            }
                        }
                        Err(err) => self.set_status(err, true),
                    }
                }
                WorkerMessage::ScreenCaptured(res) => {
                    self.waiting_for_snip_capture = false;
                    match res {
                        Ok(screen_img) => {
                            self.snip_overlay = Some(SnipOverlay::new(ctx, screen_img));
                            ctx.send_viewport_cmd(ViewportCommand::Decorations(false));
                            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(
                                WindowLevel::AlwaysOnTop,
                            ));
                            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
                            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                            ctx.send_viewport_cmd(ViewportCommand::Focus);
                        }
                        Err(err) => {
                            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                            ctx.send_viewport_cmd(ViewportCommand::Focus);
                            self.set_status(err, true);
                        }
                    }
                }
            }
        }
    }

    fn handle_global_inputs(&mut self, ctx: &egui::Context) {
        // Handle drag & drop image files
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(file) = dropped.first()
            && let Some(path) = &file.path
        {
            match clipboard::load_image_from_path(path) {
                Ok(img) => self.load_and_run_ocr(ctx, img),
                Err(err) => self.set_status(err, true),
            }
        }

        // Ctrl+Shift+S -> Screen Snip
        let snip_shortcut =
            ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::S));
        if snip_shortcut {
            self.start_screen_snip(ctx);
            return;
        }

        // Ctrl+V -> Paste image when text editor is not actively focused
        let wants_keyboard = ctx.wants_keyboard_input();
        let paste_pressed = ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::V));
        if paste_pressed && !wants_keyboard {
            self.paste_from_clipboard(ctx);
        }
    }
}

impl eframe::App for SnapOcrApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_worker(ctx);

        // If fullscreen snip overlay is active, render only the overlay
        if let Some(overlay) = self.snip_overlay.as_mut() {
            match overlay.show(ctx) {
                SnipAction::Continue => return,
                SnipAction::Cancelled => {
                    self.exit_snip_mode(ctx);
                    self.set_status("Đã hủy chụp màn hình.", false);
                    return;
                }
                SnipAction::Captured(result) => {
                    self.exit_snip_mode(ctx);
                    match result {
                        Ok(cropped) => self.load_and_run_ocr(ctx, cropped),
                        Err(err) => self.set_status(err, true),
                    }
                    return;
                }
            }
        }

        self.handle_global_inputs(ctx);

        // Keep repainting briefly while copy confirmation badge is visible
        let show_copied_badge = self
            .copy_flash_until
            .is_some_and(|until| Instant::now() < until);
        if show_copied_badge {
            ctx.request_repaint_after(Duration::from_millis(120));
        }

        // Top toolbar
        egui::TopBottomPanel::top("toolbar")
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .inner_margin(egui::Margin::symmetric(12.0, 10.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);

                    if ui
                        .add_enabled(
                            !self.waiting_for_snip_capture,
                            egui::Button::new(
                                RichText::new("Chụp màn hình")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(Color32::from_rgb(14, 116, 144))
                            .rounding(Rounding::same(6.0)),
                        )
                        .on_hover_text("Khoanh vùng màn hình để copy chữ (Ctrl+Shift+S)")
                        .clicked()
                    {
                        self.start_screen_snip(ctx);
                    }

                    if ui
                        .button("Dán ảnh (Ctrl+V)")
                        .on_hover_text("Lấy ảnh trực tiếp từ Clipboard")
                        .clicked()
                    {
                        self.paste_from_clipboard(ctx);
                    }

                    if ui
                        .button("Mở ảnh...")
                        .on_hover_text("Chọn file PNG, JPG, BMP, WEBP từ máy")
                        .clicked()
                    {
                        self.open_file_dialog(ctx);
                    }

                    ui.separator();

                    ui.label("Ngôn ngữ:");
                    let selected_label = self
                        .selected_lang
                        .as_deref()
                        .and_then(|tag| {
                            self.languages
                                .iter()
                                .find(|l| l.tag == tag)
                                .map(|l| format!("{} ({})", l.display_name, l.tag))
                        })
                        .unwrap_or_else(|| "Mặc định".to_string());

                    let mut lang_changed = false;
                    ComboBox::from_id_source("ocr_lang_combo")
                        .selected_text(selected_label)
                        .width(190.0)
                        .show_ui(ui, |ui| {
                            for lang in &self.languages {
                                let label = format!("{} ({})", lang.display_name, lang.tag);
                                if ui
                                    .selectable_value(
                                        &mut self.selected_lang,
                                        Some(lang.tag.clone()),
                                        label,
                                    )
                                    .changed()
                                {
                                    lang_changed = true;
                                }
                            }
                        });

                    if lang_changed && self.current_image.is_some() {
                        self.trigger_ocr_on_current_image(ctx);
                    }

                    if ui
                        .button("Tải lại")
                        .on_hover_text("Quét lại các gói ngôn ngữ Windows OCR vừa cài thêm")
                        .clicked()
                    {
                        self.refresh_languages();
                    }

                    ui.separator();

                    ui.checkbox(&mut self.auto_copy, "Tự động copy")
                        .on_hover_text(
                            "Tự động copy kết quả vào Clipboard ngay khi nhận diện xong",
                        );
                });
            });

        // Optional helper banner if Vietnamese OCR pack is not installed yet
        if self.show_vi_hint {
            egui::TopBottomPanel::top("vi_hint_banner")
                .frame(
                    egui::Frame::none()
                        .fill(Color32::from_rgb(46, 38, 18))
                        .inner_margin(egui::Margin::symmetric(12.0, 7.0)),
                )
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(
                                "Lưu ý: Windows chưa cài gói OCR Tiếng Việt (vi-VN). Để nhận diện tiếng Việt có dấu chuẩn, hãy chạy lệnh cài bằng PowerShell Admin hoặc thêm Tiếng Việt trong Windows Settings.",
                            )
                            .color(Color32::from_rgb(253, 224, 71))
                            .size(12.5),
                        );
                        if ui.small_button("Copy lệnh cài vi-VN").clicked() {
                            match clipboard::copy_text_to_clipboard(VI_INSTALL_CMD) {
                                Ok(()) => self.set_status(
                                    "Đã copy lệnh PowerShell cài gói OCR Tiếng Việt (chạy bằng Run as Administrator).",
                                    false,
                                ),
                                Err(err) => self.set_status(err, true),
                            }
                        }
                        if ui.small_button("Ẩn").clicked() {
                            self.show_vi_hint = false;
                        }
                    });
                });
        }

        // Bottom status bar
        egui::TopBottomPanel::bottom("status_bar")
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .inner_margin(egui::Margin::symmetric(12.0, 6.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if self.is_processing_ocr {
                        ui.spinner();
                    }
                    let color = if self.status_is_error {
                        Color32::from_rgb(248, 113, 113)
                    } else {
                        ui.visuals().text_color()
                    };
                    ui.label(RichText::new(&self.status_message).color(color).size(12.5));

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let char_count = self.recognized_text.chars().count();
                        let line_count = self.recognized_text.lines().count();
                        let timing = self
                            .last_elapsed_ms
                            .map(|ms| format!(" · {ms} ms"))
                            .unwrap_or_default();
                        ui.label(
                            RichText::new(format!(
                                "{char_count} ký tự · {line_count} dòng{timing}",
                            ))
                            .weak()
                            .size(12.0),
                        );
                    });
                });
            });

        // Main 2-column content area
        egui::CentralPanel::default().show(ctx, |ui| {
            let available = ui.available_size();
            let left_width = (available.x * 0.48).clamp(240.0, 560.0);

            ui.columns(2, |columns| {
                // Left column: Image preview / drop zone
                columns[0].set_min_width(left_width.min(columns[0].available_width()));
                columns[0].horizontal(|ui| {
                    ui.heading("Ảnh đầu vào");
                    if let Some(img) = &self.current_image {
                        ui.label(
                            RichText::new(format!("{} ({}×{})", img.source_label, img.width, img.height))
                                .weak()
                                .size(12.0),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("Xóa").clicked() {
                                self.active_job_id = self.next_job_id;
                                self.next_job_id += 1;
                                self.is_processing_ocr = false;
                                self.current_image = None;
                                self.preview_texture = None;
                                self.recognized_text.clear();
                                self.last_elapsed_ms = None;
                                self.set_status("Đã xóa ảnh.", false);
                            }
                        });
                    }
                });
                columns[0].add_space(6.0);

                let preview_frame = egui::Frame::none()
                    .fill(columns[0].visuals().extreme_bg_color)
                    .stroke(Stroke::new(1.0_f32, columns[0].visuals().widgets.noninteractive.bg_stroke.color))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(10.0));

                preview_frame.show(&mut columns[0], |ui| {
                    let box_size = ui.available_size();
                    if let Some(tex) = &self.preview_texture {
                        let tex_size = tex.size_vec2();
                        let scale = (box_size.x / tex_size.x)
                            .min(box_size.y / tex_size.y)
                            .min(1.0);
                        let display_size = tex_size * scale;
                        ui.centered_and_justified(|ui| {
                            ui.image((tex.id(), display_size));
                        });
                    } else {
                        ui.allocate_ui_with_layout(
                            box_size,
                            Layout::centered_and_justified(egui::Direction::TopDown),
                            |ui| {
                                ui.vertical_centered(|ui| {
                                    ui.add_space((box_size.y * 0.34).max(16.0));
                                    ui.label(
                                        RichText::new("Chưa có ảnh")
                                            .size(18.0)
                                            .strong(),
                                    );
                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new(
                                            "• Kéo-thả file ảnh vào cửa sổ này\n• Nhấn Ctrl+V để dán ảnh từ Clipboard\n• Hoặc bấm \"Chụp màn hình\" để khoanh vùng chữ",
                                        )
                                        .weak()
                                        .size(13.5),
                                    );
                                });
                            },
                        );
                    }
                });

                // Right column: Recognized text editor & actions
                columns[1].horizontal(|ui| {
                    ui.heading("Chữ nhận diện được");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let copy_label = if show_copied_badge {
                            "Đã copy!"
                        } else {
                            "Copy chữ"
                        };
                        let copy_btn = egui::Button::new(
                            RichText::new(copy_label).strong().color(Color32::WHITE),
                        )
                        .fill(if show_copied_badge {
                            Color32::from_rgb(22, 163, 74)
                        } else {
                            Color32::from_rgb(37, 99, 235)
                        })
                        .rounding(Rounding::same(6.0));

                        if ui
                            .add_enabled(!self.recognized_text.is_empty(), copy_btn)
                            .clicked()
                        {
                            self.copy_recognized_text();
                        }

                        if ui
                            .add_enabled(
                                !self.recognized_text.is_empty(),
                                egui::Button::new("Nối 1 dòng"),
                            )
                            .on_hover_text("Gộp các dòng ngắt thành một đoạn liên tục")
                            .clicked()
                        {
                            self.recognized_text = ocr::collapse_lines(&self.recognized_text);
                            if self.auto_copy {
                                self.copy_recognized_text();
                            }
                        }

                        if ui
                            .add_enabled(
                                self.current_image.is_some() && !self.is_processing_ocr,
                                egui::Button::new("Quét lại"),
                            )
                            .clicked()
                        {
                            self.trigger_ocr_on_current_image(ctx);
                        }
                    });
                });
                columns[1].add_space(6.0);

                let text_frame = egui::Frame::none()
                    .fill(columns[1].visuals().extreme_bg_color)
                    .stroke(Stroke::new(1.0_f32, columns[1].visuals().widgets.noninteractive.bg_stroke.color))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(8.0));

                text_frame.show(&mut columns[1], |ui| {
                    ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add_sized(
                                ui.available_size(),
                                TextEdit::multiline(&mut self.recognized_text)
                                    .hint_text("Kết quả chữ sẽ hiện ở đây (bạn có thể sửa trực tiếp trước khi copy)...")
                                    .frame(false)
                                    .font(egui::FontId::proportional(15.0)),
                            );
                        });
                });
            });
        });

        // Subtle drag-and-drop overlay when hovering files over window
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let screen = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("drop_hover_overlay"),
            ));
            painter.rect_filled(
                screen,
                Rounding::ZERO,
                Color32::from_rgba_unmultiplied(14, 116, 144, 120),
            );
            painter.text(
                screen.center(),
                egui::Align2::CENTER_CENTER,
                "Thả ảnh vào đây để nhận diện chữ",
                egui::FontId::proportional(24.0),
                Color32::WHITE,
            );
        }
    }
}
