use egui::{
    Align2, Color32, CursorIcon, FontId, PointerButton, Pos2, Rect, Rounding, Sense, Stroke,
    TextureHandle, Vec2,
};

use crate::{capture::crop_rgba_by_corners, clipboard::LoadedImage};

/// Action produced by the fullscreen snip overlay on each frame.
pub enum SnipAction {
    Continue,
    Cancelled,
    Captured(Result<LoadedImage, String>),
}

/// Holds the frozen desktop screenshot and drag state during region selection.
pub struct SnipOverlay {
    screenshot: LoadedImage,
    texture: TextureHandle,
    drag_start: Option<Pos2>,
    drag_current: Option<Pos2>,
}

impl SnipOverlay {
    pub fn new(ctx: &egui::Context, screenshot: LoadedImage) -> Self {
        let color_image = egui::ColorImage::from_rgba_unmultiplied(
            [screenshot.width as usize, screenshot.height as usize],
            &screenshot.rgba,
        );
        let texture = ctx.load_texture(
            "snip_fullscreen_capture",
            color_image,
            egui::TextureOptions::LINEAR,
        );
        Self {
            screenshot,
            texture,
            drag_start: None,
            drag_current: None,
        }
    }

    /// Render the fullscreen screenshot overlay and return whether the user cancelled or completed a snip.
    pub fn show(&mut self, ctx: &egui::Context) -> SnipAction {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape) || i.pointer.secondary_pressed()) {
            return SnipAction::Cancelled;
        }

        let mut action = SnipAction::Continue;

        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                let screen_rect = ui.max_rect();
                let response = ui.allocate_rect(screen_rect, Sense::click_and_drag());
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);

                // Draw frozen screenshot across entire viewport
                let painter = ui.painter();
                painter.image(
                    self.texture.id(),
                    screen_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );

                // Track primary-button drag only (right-click cancels above)
                if response.drag_started_by(PointerButton::Primary) {
                    if let Some(pos) = response.interact_pointer_pos() {
                        self.drag_start = Some(pos);
                        self.drag_current = Some(pos);
                    }
                } else if response.dragged_by(PointerButton::Primary)
                    && let Some(pos) = response.interact_pointer_pos()
                {
                    self.drag_current = Some(pos);
                }

                let scrim = Color32::from_black_alpha(125);

                if let (Some(start), Some(curr)) = (self.drag_start, self.drag_current) {
                    let sel = Rect::from_two_pos(start, curr).intersect(screen_rect);

                    // Draw 4 dark scrim panels outside the selected region
                    let top = Rect::from_min_max(
                        screen_rect.min,
                        Pos2::new(screen_rect.max.x, sel.min.y),
                    );
                    let bottom = Rect::from_min_max(
                        Pos2::new(screen_rect.min.x, sel.max.y),
                        screen_rect.max,
                    );
                    let left = Rect::from_min_max(
                        Pos2::new(screen_rect.min.x, sel.min.y),
                        Pos2::new(sel.min.x, sel.max.y),
                    );
                    let right = Rect::from_min_max(
                        Pos2::new(sel.max.x, sel.min.y),
                        Pos2::new(screen_rect.max.x, sel.max.y),
                    );

                    for r in [top, bottom, left, right] {
                        if r.width() > 0.0 && r.height() > 0.0 {
                            painter.rect_filled(r, Rounding::ZERO, scrim);
                        }
                    }

                    // Highlight border
                    painter.rect_stroke(
                        sel,
                        Rounding::ZERO,
                        Stroke::new(2.0_f32, Color32::from_rgb(56, 189, 248)),
                    );

                    // Show pixel size badge
                    let (px0, py0, px1, py1) = map_rect_to_pixels(
                        sel,
                        screen_rect,
                        self.screenshot.width,
                        self.screenshot.height,
                    );
                    let pw = (px1 - px0).abs().round() as u32;
                    let ph = (py1 - py0).abs().round() as u32;

                    let badge_text = format!("{pw} × {ph} px");
                    let badge_pos = Pos2::new(sel.min.x, (sel.min.y - 26.0).max(8.0));
                    let badge_rect = Rect::from_min_size(badge_pos, Vec2::new(112.0, 22.0));
                    painter.rect_filled(
                        badge_rect,
                        Rounding::same(4.0),
                        Color32::from_black_alpha(200),
                    );
                    painter.text(
                        badge_rect.center(),
                        Align2::CENTER_CENTER,
                        badge_text,
                        FontId::proportional(12.5),
                        Color32::WHITE,
                    );

                    if response.drag_stopped_by(PointerButton::Primary) {
                        let cropped = crop_rgba_by_corners(&self.screenshot, px0, py0, px1, py1);
                        action = SnipAction::Captured(cropped);
                    }
                } else {
                    // Full scrim + floating hint pill before user drags
                    painter.rect_filled(screen_rect, Rounding::ZERO, scrim);

                    let pill_w = 430.0;
                    let pill_h = 36.0;
                    let pill_rect = Rect::from_center_size(
                        Pos2::new(screen_rect.center().x, screen_rect.min.y + 42.0),
                        Vec2::new(pill_w, pill_h),
                    );
                    painter.rect_filled(
                        pill_rect,
                        Rounding::same(18.0),
                        Color32::from_black_alpha(210),
                    );
                    painter.rect_stroke(
                        pill_rect,
                        Rounding::same(18.0),
                        Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248)),
                    );
                    painter.text(
                        pill_rect.center(),
                        Align2::CENTER_CENTER,
                        "Kéo chuột để chọn vùng chữ  ·  Esc hoặc chuột phải để hủy",
                        FontId::proportional(14.0),
                        Color32::WHITE,
                    );
                }
            });

        action
    }
}

/// Map a selection rectangle in UI points onto pixel coordinates of the captured screenshot.
fn map_rect_to_pixels(
    sel: Rect,
    screen_rect: Rect,
    img_w: u32,
    img_h: u32,
) -> (f32, f32, f32, f32) {
    let sx = if screen_rect.width() > 0.0 {
        img_w as f32 / screen_rect.width()
    } else {
        1.0
    };
    let sy = if screen_rect.height() > 0.0 {
        img_h as f32 / screen_rect.height()
    } else {
        1.0
    };

    let x0 = (sel.min.x - screen_rect.min.x) * sx;
    let y0 = (sel.min.y - screen_rect.min.y) * sy;
    let x1 = (sel.max.x - screen_rect.min.x) * sx;
    let y1 = (sel.max.y - screen_rect.min.y) * sy;
    (x0, y0, x1, y1)
}
