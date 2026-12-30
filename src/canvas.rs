use crate::document::TabDocument;
use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AspectPreset {
    Free,
    Square,
    Photo4x3,
    Wide16x9,
}

impl AspectPreset {
    pub fn ratio(self) -> Option<f32> {
        match self {
            Self::Free => None,
            Self::Square => Some(1.0),
            Self::Photo4x3 => Some(4.0 / 3.0),
            Self::Wide16x9 => Some(16.0 / 9.0),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Free => "Libre",
            Self::Square => "Cuadrado (1:1)",
            Self::Photo4x3 => "Foto (4:3)",
            Self::Wide16x9 => "Panorámica (16:9)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CropDragHandle {
    Move,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Debug, Clone)]
pub struct CropState {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub aspect: AspectPreset,
    active_handle: Option<CropDragHandle>,
}

impl CropState {
    pub fn new_for_image(img_w: u32, img_h: u32) -> Self {
        let fw = img_w.max(1) as f32;
        let fh = img_h.max(1) as f32;
        // Start slightly inset (8% margin) so the crop frame and dimmed outside area are immediately obvious
        let margin_x = (fw * 0.08).min(fw * 0.25);
        let margin_y = (fh * 0.08).min(fh * 0.25);
        Self {
            x: margin_x,
            y: margin_y,
            w: (fw - 2.0 * margin_x).max(1.0),
            h: (fh - 2.0 * margin_y).max(1.0),
            aspect: AspectPreset::Free,
            active_handle: None,
        }
    }

    pub fn apply_aspect_preset(&mut self, preset: AspectPreset, img_w: u32, img_h: u32) {
        self.aspect = preset;
        let Some(ratio) = preset.ratio() else {
            return;
        };
        let fw = img_w as f32;
        let fh = img_h as f32;
        let cx = self.x + self.w * 0.5;
        let cy = self.y + self.h * 0.5;

        let mut new_w = self.w;
        let mut new_h = new_w / ratio;
        if new_h > fh {
            new_h = fh * 0.85;
            new_w = new_h * ratio;
        }
        if new_w > fw {
            new_w = fw * 0.85;
            new_h = new_w / ratio;
        }
        self.w = new_w.max(4.0).min(fw);
        self.h = new_h.max(4.0).min(fh);
        self.x = (cx - self.w * 0.5).clamp(0.0, (fw - self.w).max(0.0));
        self.y = (cy - self.h * 0.5).clamp(0.0, (fh - self.h).max(0.0));
    }

    pub fn as_pixels(&self, img_w: u32, img_h: u32) -> (u32, u32, u32, u32) {
        let x = (self.x.round() as i64).clamp(0, img_w.saturating_sub(1) as i64) as u32;
        let y = (self.y.round() as i64).clamp(0, img_h.saturating_sub(1) as i64) as u32;
        let w = (self.w.round() as i64).clamp(1, (img_w - x) as i64) as u32;
        let h = (self.h.round() as i64).clamp(1, (img_h - y) as i64) as u32;
        (x, y, w, h)
    }

    fn clamp_to_bounds(&mut self, img_w: f32, img_h: f32) {
        let min_size = 8.0_f32.min(img_w).min(img_h).max(1.0);
        self.w = self.w.clamp(min_size, img_w);
        self.h = self.h.clamp(min_size, img_h);
        self.x = self.x.clamp(0.0, (img_w - self.w).max(0.0));
        self.y = self.y.clamp(0.0, (img_h - self.h).max(0.0));
    }
}

/// Manages the checkerboard texture used behind transparent PNG/WEBP images.
pub struct CanvasRenderer {
    checker_tex: Option<egui::TextureHandle>,
}

impl Default for CanvasRenderer {
    fn default() -> Self {
        Self { checker_tex: None }
    }
}

impl CanvasRenderer {
    fn checker_texture(&mut self, ctx: &egui::Context) -> &egui::TextureHandle {
        self.checker_tex.get_or_insert_with(|| {
            let size = 16usize;
            let half = size / 2;
            let mut pixels = vec![Color32::TRANSPARENT; size * size];
            let light = Color32::from_rgb(206, 206, 206);
            let dark = Color32::from_rgb(154, 154, 154);
            for y in 0..size {
                for x in 0..size {
                    let is_light = ((x / half) + (y / half)) % 2 == 0;
                    pixels[y * size + x] = if is_light { light } else { dark };
                }
            }
            let color_image = egui::ColorImage {
                size: [size, size],
                pixels,
            };
            ctx.load_texture(
                "papashop_checker",
                color_image,
                egui::TextureOptions {
                    magnification: egui::TextureFilter::Nearest,
                    minification: egui::TextureFilter::Nearest,
                    wrap_mode: egui::TextureWrapMode::Repeat,
                    ..Default::default()
                },
            )
        })
    }

    /// Renders the canvas and returns `true` if the user double-clicked on the image during Crop mode.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        doc: &mut TabDocument,
        crop_state: &mut Option<CropState>,
    ) -> bool {
        let available = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(available, Sense::click_and_drag());
        let painter = ui.painter_at(available);

        // Dark comfortable workspace backdrop
        painter.rect_filled(available, 0.0, Color32::from_rgb(30, 32, 36));

        if doc.needs_fit {
            doc.fit_to_rect(available);
        }

        let ctx = ui.ctx().clone();
        let space_held = ctx.input(|i| i.key_down(egui::Key::Space));

        // Smooth mouse wheel zoom anchored to pointer position (Photoshop-style)
        if response.hovered() {
            let (scroll_y, pointer_pos) = ctx.input(|i| {
                (i.smooth_scroll_delta.y + i.raw_scroll_delta.y * 0.5, i.pointer.hover_pos())
            });
            if scroll_y.abs() > 0.1 {
                let old_zoom = doc.zoom;
                let zoom_factor = 1.0022_f32.powf(scroll_y).clamp(0.75, 1.35);
                let new_zoom = (old_zoom * zoom_factor).clamp(0.05, 16.0);
                if (new_zoom - old_zoom).abs() > f32::EPSILON {
                    let canvas_center = available.center();
                    let anchor = pointer_pos.unwrap_or(canvas_center);
                    let img_center = canvas_center + doc.pan;
                    let rel = anchor - img_center;
                    let ratio = new_zoom / old_zoom;
                    doc.pan += rel * (1.0 - ratio);
                    doc.zoom = new_zoom;
                }
            }
        }

        // Determine if user is panning (Space + Left drag, Middle drag, or Left drag when not cropping)
        let middle_drag = response.dragged_by(egui::PointerButton::Middle);
        let primary_drag = response.dragged_by(egui::PointerButton::Primary);
        let pan_mode = middle_drag || (space_held && primary_drag) || (crop_state.is_none() && primary_drag);

        if pan_mode {
            doc.pan += response.drag_delta();
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        } else if space_held && response.hovered() {
            ctx.set_cursor_icon(CursorIcon::Grab);
        } else if crop_state.is_none() && response.hovered() {
            ctx.set_cursor_icon(CursorIcon::Grab);
        }

        // Compute image screen rectangle
        let (img_w, img_h) = doc.visible_image().dimensions();
        let display_size = Vec2::new(img_w as f32 * doc.zoom, img_h as f32 * doc.zoom);
        let img_rect = Rect::from_center_size(available.center() + doc.pan, display_size);

        // Subtle drop shadow behind the image
        painter.rect_filled(
            img_rect.translate(Vec2::new(3.0, 4.0)),
            0.0,
            Color32::from_black_alpha(95),
        );

        // Draw tiled checkerboard behind the image so alpha transparency is always clear
        let checker_id = self.checker_texture(&ctx).id();
        let uv_repeat = Rect::from_min_max(
            Pos2::ZERO,
            Pos2::new(
                (img_rect.width() / 16.0).max(1.0),
                (img_rect.height() / 16.0).max(1.0),
            ),
        );
        painter.image(checker_id, img_rect, uv_repeat, Color32::WHITE);

        // Draw actual image texture
        let tex_id = doc.texture(&ctx).id();
        let full_uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        painter.image(tex_id, img_rect, full_uv, Color32::WHITE);

        // Crisp subtle outline around the image boundary
        painter.rect_stroke(
            img_rect,
            0.0,
            Stroke::new(1.0_f32, Color32::from_rgb(90, 96, 108)),
            egui::StrokeKind::Outside,
        );

        // Interactive Crop overlay
        let mut crop_double_clicked = false;
        if let Some(crop) = crop_state.as_mut() {
            draw_and_handle_crop(
                &ctx,
                &painter,
                &response,
                img_rect,
                img_w,
                img_h,
                doc.zoom,
                space_held,
                crop,
            );
            if !space_held && response.double_clicked_by(egui::PointerButton::Primary) {
                if let Some(pos) = response.interact_pointer_pos() {
                    if img_rect.contains(pos) {
                        crop_double_clicked = true;
                    }
                }
            }
        }

        crop_double_clicked
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_and_handle_crop(
    ctx: &egui::Context,
    painter: &egui::Painter,
    response: &egui::Response,
    img_rect: Rect,
    img_w: u32,
    img_h: u32,
    zoom: f32,
    space_held: bool,
    crop: &mut CropState,
) {
    let fw = img_w as f32;
    let fh = img_h as f32;
    crop.clamp_to_bounds(fw, fh);

    let to_screen = |ix: f32, iy: f32| -> Pos2 {
        Pos2::new(img_rect.min.x + ix * zoom, img_rect.min.y + iy * zoom)
    };

    let crop_screen = Rect::from_min_max(
        to_screen(crop.x, crop.y),
        to_screen(crop.x + crop.w, crop.y + crop.h),
    );

    // Handle hit-testing and dragging (when not holding Space to pan)
    if !space_held {
        let hit_radius = 18.0; // Large forgiving hit target for 80-year-old user
        let detect_handle = |pos: Pos2| -> Option<CropDragHandle> {
            let near = |target: Pos2| pos.distance(target) <= hit_radius;
            if near(crop_screen.left_top()) {
                return Some(CropDragHandle::TopLeft);
            }
            if near(crop_screen.right_top()) {
                return Some(CropDragHandle::TopRight);
            }
            if near(crop_screen.left_bottom()) {
                return Some(CropDragHandle::BottomLeft);
            }
            if near(crop_screen.right_bottom()) {
                return Some(CropDragHandle::BottomRight);
            }
            // Edge handles
            let edge_band = 14.0;
            if (pos.y - crop_screen.top()).abs() <= edge_band
                && pos.x >= crop_screen.left()
                && pos.x <= crop_screen.right()
            {
                return Some(CropDragHandle::Top);
            }
            if (pos.y - crop_screen.bottom()).abs() <= edge_band
                && pos.x >= crop_screen.left()
                && pos.x <= crop_screen.right()
            {
                return Some(CropDragHandle::Bottom);
            }
            if (pos.x - crop_screen.left()).abs() <= edge_band
                && pos.y >= crop_screen.top()
                && pos.y <= crop_screen.bottom()
            {
                return Some(CropDragHandle::Left);
            }
            if (pos.x - crop_screen.right()).abs() <= edge_band
                && pos.y >= crop_screen.top()
                && pos.y <= crop_screen.bottom()
            {
                return Some(CropDragHandle::Right);
            }
            if crop_screen.contains(pos) {
                return Some(CropDragHandle::Move);
            }
            None
        };

        if response.drag_started_by(egui::PointerButton::Primary) {
            if let Some(pos) = response.interact_pointer_pos() {
                crop.active_handle = detect_handle(pos);
            }
        }
        if response.drag_stopped() || !ctx.input(|i| i.pointer.primary_down()) {
            crop.active_handle = None;
        }

        // Update hover cursor
        let active_or_hover = crop.active_handle.or_else(|| {
            response
                .hover_pos()
                .and_then(detect_handle)
        });
        if let Some(h) = active_or_hover {
            let icon = match h {
                CropDragHandle::TopLeft | CropDragHandle::BottomRight => CursorIcon::ResizeNwSe,
                CropDragHandle::TopRight | CropDragHandle::BottomLeft => CursorIcon::ResizeNeSw,
                CropDragHandle::Top | CropDragHandle::Bottom => CursorIcon::ResizeVertical,
                CropDragHandle::Left | CropDragHandle::Right => CursorIcon::ResizeHorizontal,
                CropDragHandle::Move => CursorIcon::Move,
            };
            ctx.set_cursor_icon(icon);
        }

        // Apply drag delta in image pixels
        if response.dragged_by(egui::PointerButton::Primary) {
            if let Some(handle) = crop.active_handle {
                let delta = response.drag_delta() / zoom;
                let min_s = 12.0_f32.min(fw).min(fh).max(1.0);
                let mut left = crop.x;
                let mut top = crop.y;
                let mut right = crop.x + crop.w;
                let mut bottom = crop.y + crop.h;

                match handle {
                    CropDragHandle::Move => {
                        let new_x = (crop.x + delta.x).clamp(0.0, (fw - crop.w).max(0.0));
                        let new_y = (crop.y + delta.y).clamp(0.0, (fh - crop.h).max(0.0));
                        left = new_x;
                        top = new_y;
                        right = new_x + crop.w;
                        bottom = new_y + crop.h;
                    }
                    CropDragHandle::Left => {
                        left = (left + delta.x).clamp(0.0, right - min_s);
                    }
                    CropDragHandle::Right => {
                        right = (right + delta.x).clamp(left + min_s, fw);
                    }
                    CropDragHandle::Top => {
                        top = (top + delta.y).clamp(0.0, bottom - min_s);
                    }
                    CropDragHandle::Bottom => {
                        bottom = (bottom + delta.y).clamp(top + min_s, fh);
                    }
                    CropDragHandle::TopLeft => {
                        left = (left + delta.x).clamp(0.0, right - min_s);
                        top = (top + delta.y).clamp(0.0, bottom - min_s);
                    }
                    CropDragHandle::TopRight => {
                        right = (right + delta.x).clamp(left + min_s, fw);
                        top = (top + delta.y).clamp(0.0, bottom - min_s);
                    }
                    CropDragHandle::BottomLeft => {
                        left = (left + delta.x).clamp(0.0, right - min_s);
                        bottom = (bottom + delta.y).clamp(top + min_s, fh);
                    }
                    CropDragHandle::BottomRight => {
                        right = (right + delta.x).clamp(left + min_s, fw);
                        bottom = (bottom + delta.y).clamp(top + min_s, fh);
                    }
                }

                // Enforce locked aspect ratio if selected
                if handle != CropDragHandle::Move {
                    if let Some(ratio) = crop.aspect.ratio() {
                        let w = right - left;
                        let h = bottom - top;
                        match handle {
                            CropDragHandle::Top | CropDragHandle::Bottom => {
                                let target_w = (h * ratio).clamp(min_s, fw);
                                let cx = (left + right) * 0.5;
                                left = (cx - target_w * 0.5).clamp(0.0, (fw - target_w).max(0.0));
                                right = left + target_w;
                            }
                            CropDragHandle::Left | CropDragHandle::Right => {
                                let target_h = (w / ratio).clamp(min_s, fh);
                                let cy = (top + bottom) * 0.5;
                                top = (cy - target_h * 0.5).clamp(0.0, (fh - target_h).max(0.0));
                                bottom = top + target_h;
                            }
                            CropDragHandle::TopLeft => {
                                let target_h = (w / ratio).clamp(min_s, bottom);
                                top = (bottom - target_h).max(0.0);
                                let actual_w = (bottom - top) * ratio;
                                left = (right - actual_w).max(0.0);
                            }
                            CropDragHandle::TopRight => {
                                let target_h = (w / ratio).clamp(min_s, bottom);
                                top = (bottom - target_h).max(0.0);
                                let actual_w = (bottom - top) * ratio;
                                right = (left + actual_w).min(fw);
                            }
                            CropDragHandle::BottomLeft => {
                                let target_h = (w / ratio).clamp(min_s, fh - top);
                                bottom = (top + target_h).min(fh);
                                let actual_w = (bottom - top) * ratio;
                                left = (right - actual_w).max(0.0);
                            }
                            CropDragHandle::BottomRight => {
                                let target_h = (w / ratio).clamp(min_s, fh - top);
                                bottom = (top + target_h).min(fh);
                                let actual_w = (bottom - top) * ratio;
                                right = (left + actual_w).min(fw);
                            }
                            CropDragHandle::Move => {}
                        }
                    }
                }

                crop.x = left;
                crop.y = top;
                crop.w = (right - left).max(1.0);
                crop.h = (bottom - top).max(1.0);
                crop.clamp_to_bounds(fw, fh);
            }
        }
    }

    // Recompute screen rect after potential drag update
    let crop_screen = Rect::from_min_max(
        to_screen(crop.x, crop.y),
        to_screen(crop.x + crop.w, crop.y + crop.h),
    );

    // Dim the 4 outer areas outside the crop box
    let shade = Color32::from_black_alpha(155);
    // Top strip
    if crop_screen.top() > img_rect.top() {
        painter.rect_filled(
            Rect::from_min_max(img_rect.left_top(), Pos2::new(img_rect.right(), crop_screen.top())),
            0.0,
            shade,
        );
    }
    // Bottom strip
    if crop_screen.bottom() < img_rect.bottom() {
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(img_rect.left(), crop_screen.bottom()), img_rect.right_bottom()),
            0.0,
            shade,
        );
    }
    // Left strip
    if crop_screen.left() > img_rect.left() {
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(img_rect.left(), crop_screen.top()),
                Pos2::new(crop_screen.left(), crop_screen.bottom()),
            ),
            0.0,
            shade,
        );
    }
    // Right strip
    if crop_screen.right() < img_rect.right() {
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(crop_screen.right(), crop_screen.top()),
                Pos2::new(img_rect.right(), crop_screen.bottom()),
            ),
            0.0,
            shade,
        );
    }

    // Rule-of-thirds guides
    let guide_stroke = Stroke::new(1.0_f32, Color32::from_white_alpha(115));
    for i in 1..=2 {
        let t = i as f32 / 3.0;
        let gx = crop_screen.left() + crop_screen.width() * t;
        let gy = crop_screen.top() + crop_screen.height() * t;
        painter.line_segment(
            [Pos2::new(gx, crop_screen.top()), Pos2::new(gx, crop_screen.bottom())],
            guide_stroke,
        );
        painter.line_segment(
            [Pos2::new(crop_screen.left(), gy), Pos2::new(crop_screen.right(), gy)],
            guide_stroke,
        );
    }

    // High-contrast crop border
    painter.rect_stroke(
        crop_screen,
        0.0,
        Stroke::new(2.0_f32, Color32::WHITE),
        egui::StrokeKind::Middle,
    );

    // Bold L-shaped corner handles + edge bars (very easy to see and grab!)
    let handle_len = 20.0_f32.min(crop_screen.width() * 0.3).min(crop_screen.height() * 0.3);
    let corner_stroke = Stroke::new(4.5_f32, Color32::from_rgb(255, 200, 70));
    let corners = [
        (crop_screen.left_top(), 1.0, 1.0),
        (crop_screen.right_top(), -1.0, 1.0),
        (crop_screen.left_bottom(), 1.0, -1.0),
        (crop_screen.right_bottom(), -1.0, -1.0),
    ];
    for (pt, dx, dy) in corners {
        painter.line_segment([pt, pt + Vec2::new(dx * handle_len, 0.0)], corner_stroke);
        painter.line_segment([pt, pt + Vec2::new(0.0, dy * handle_len)], corner_stroke);
    }

    // Mid-edge grip bars
    let bar_half = 12.0_f32.min(crop_screen.width() * 0.2).min(crop_screen.height() * 0.2);
    let bar_stroke = Stroke::new(4.0_f32, Color32::WHITE);
    let cx = crop_screen.center().x;
    let cy = crop_screen.center().y;
    painter.line_segment(
        [Pos2::new(cx - bar_half, crop_screen.top()), Pos2::new(cx + bar_half, crop_screen.top())],
        bar_stroke,
    );
    painter.line_segment(
        [Pos2::new(cx - bar_half, crop_screen.bottom()), Pos2::new(cx + bar_half, crop_screen.bottom())],
        bar_stroke,
    );
    painter.line_segment(
        [Pos2::new(crop_screen.left(), cy - bar_half), Pos2::new(crop_screen.left(), cy + bar_half)],
        bar_stroke,
    );
    painter.line_segment(
        [Pos2::new(crop_screen.right(), cy - bar_half), Pos2::new(crop_screen.right(), cy + bar_half)],
        bar_stroke,
    );

    // Live dimensions pill badge at top of crop frame
    let (_, _, pw, ph) = crop.as_pixels(img_w, img_h);
    let dim_text = format!("{pw} × {ph} px");
    let galley = painter.layout_no_wrap(
        dim_text,
        egui::FontId::proportional(15.0),
        Color32::WHITE,
    );
    let pill_size = galley.size() + Vec2::new(16.0, 8.0);
    let pill_pos = Pos2::new(
        crop_screen.center().x - pill_size.x * 0.5,
        (crop_screen.top() - pill_size.y - 8.0).max(img_rect.top() + 8.0),
    );
    let pill_rect = Rect::from_min_size(pill_pos, pill_size);
    painter.rect_filled(pill_rect, 6.0, Color32::from_rgba_unmultiplied(20, 22, 26, 225));
    painter.rect_stroke(
        pill_rect,
        6.0,
        Stroke::new(1.0_f32, Color32::from_rgb(255, 200, 70)),
        egui::StrokeKind::Inside,
    );
    painter.galley(pill_rect.min + Vec2::new(8.0, 4.0), galley, Color32::WHITE);
}
