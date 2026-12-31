use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Open,
    Save,
    SaveAs,
    Undo,
    Redo,
    Exit,
    Crop,
    Resize,
    AutoTone,
    BrightnessContrast,
    Rotate,
    RotateRight,
    RotateLeft,
    Rotate180,
    RemoveBg,
    Watermark,
}

/// Draws a crisp vector glyph centered inside `rect`.
pub fn draw_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let p = |x: f32, y: f32| Pos2::new(c.x + x * s, c.y + y * s);
    let sw = (s * 0.085).max(1.8);
    let stroke = Stroke::new(sw, color);
    let thin = Stroke::new((s * 0.065).max(1.4), color);

    match icon {
        Icon::Open => {
            // Classic open folder outline
            let pts = vec![
                p(-0.42, -0.28),
                p(-0.10, -0.28),
                p(0.00, -0.15),
                p(0.38, -0.15),
                p(0.38, 0.00),
            ];
            painter.add(egui::Shape::line(pts, stroke));
            let front = vec![
                p(-0.42, -0.28),
                p(-0.42, 0.30),
                p(0.32, 0.30),
                p(0.45, 0.00),
                p(-0.28, 0.00),
                p(-0.42, 0.30),
            ];
            painter.add(egui::Shape::line(front, stroke));
        }
        Icon::Save => {
            // Classic floppy disk (instantly recognizable)
            let body = vec![
                p(-0.36, -0.36),
                p(0.22, -0.36),
                p(0.36, -0.22),
                p(0.36, 0.36),
                p(-0.36, 0.36),
                p(-0.36, -0.36),
            ];
            painter.add(egui::Shape::line(body, stroke));
            // Top metal shutter
            let top_box = Rect::from_min_max(p(-0.20, -0.36), p(0.14, -0.10));
            painter.rect_stroke(top_box, 1.0, thin, egui::StrokeKind::Middle);
            // Bottom label area
            let bot_box = Rect::from_min_max(p(-0.22, 0.04), p(0.22, 0.36));
            painter.rect_stroke(bot_box, 1.0, thin, egui::StrokeKind::Middle);
        }
        Icon::SaveAs => {
            // Floppy disk shifted slightly left + small plus/pencil spark
            let body = vec![
                p(-0.40, -0.34),
                p(0.12, -0.34),
                p(0.24, -0.22),
                p(0.24, 0.34),
                p(-0.40, 0.34),
                p(-0.40, -0.34),
            ];
            painter.add(egui::Shape::line(body, stroke));
            let top_box = Rect::from_min_max(p(-0.26, -0.34), p(0.06, -0.12));
            painter.rect_stroke(top_box, 1.0, thin, egui::StrokeKind::Middle);
            // Small '+' badge bottom right
            painter.line_segment([p(0.28, 0.20), p(0.46, 0.20)], stroke);
            painter.line_segment([p(0.37, 0.11), p(0.37, 0.29)], stroke);
        }
        Icon::Undo => {
            // Curved arrow pointing left
            let pts = vec![
                p(-0.32, -0.06),
                p(0.10, -0.06),
                p(0.26, 0.00),
                p(0.32, 0.14),
                p(0.26, 0.28),
                p(0.10, 0.34),
                p(-0.08, 0.34),
            ];
            painter.add(egui::Shape::line(pts, stroke));
            // Arrowhead
            painter.line_segment([p(-0.34, -0.06), p(-0.14, -0.26)], stroke);
            painter.line_segment([p(-0.34, -0.06), p(-0.14, 0.14)], stroke);
        }
        Icon::Redo => {
            // Curved arrow pointing right
            let pts = vec![
                p(0.32, -0.06),
                p(-0.10, -0.06),
                p(-0.26, 0.00),
                p(-0.32, 0.14),
                p(-0.26, 0.28),
                p(-0.10, 0.34),
                p(0.08, 0.34),
            ];
            painter.add(egui::Shape::line(pts, stroke));
            // Arrowhead
            painter.line_segment([p(0.34, -0.06), p(0.14, -0.26)], stroke);
            painter.line_segment([p(0.34, -0.06), p(0.14, 0.14)], stroke);
        }
        Icon::Exit => {
            // Door frame on left
            let door = vec![
                p(0.06, -0.34),
                p(-0.34, -0.34),
                p(-0.34, 0.34),
                p(0.06, 0.34),
            ];
            painter.add(egui::Shape::line(door, stroke));
            // Right-pointing exit arrow
            painter.line_segment([p(-0.08, 0.00), p(0.38, 0.00)], stroke);
            painter.line_segment([p(0.38, 0.00), p(0.20, -0.18)], stroke);
            painter.line_segment([p(0.38, 0.00), p(0.20, 0.18)], stroke);
        }
        Icon::Crop => {
            // Classic Photoshop-style interlocking crop brackets
            // Vertical-left to horizontal-bottom
            painter.line_segment([p(-0.20, -0.40), p(-0.20, 0.20)], stroke);
            painter.line_segment([p(-0.20, 0.20), p(0.40, 0.20)], stroke);
            // Horizontal-top to vertical-right
            painter.line_segment([p(-0.40, -0.20), p(0.20, -0.20)], stroke);
            painter.line_segment([p(0.20, -0.20), p(0.20, 0.40)], stroke);
            // Subtle diagonal guide
            painter.line_segment(
                [p(-0.18, 0.18), p(0.34, -0.34)],
                Stroke::new((s * 0.05).max(1.2), color.gamma_multiply(0.65)),
            );
        }
        Icon::Resize => {
            // Outer dashed/solid frame + inner smaller frame + diagonal arrow
            let outer = Rect::from_min_max(p(-0.38, -0.38), p(0.38, 0.38));
            painter.rect_stroke(outer, 2.0, thin, egui::StrokeKind::Middle);
            let inner = Rect::from_min_max(p(-0.38, 0.02), p(-0.02, 0.38));
            painter.rect_filled(inner, 1.0, color.gamma_multiply(0.30));
            painter.rect_stroke(inner, 1.0, thin, egui::StrokeKind::Middle);
            // Expand arrow pointing top-right
            painter.line_segment([p(-0.02, 0.02), p(0.26, -0.26)], stroke);
            painter.line_segment([p(0.26, -0.26), p(0.06, -0.26)], stroke);
            painter.line_segment([p(0.26, -0.26), p(0.26, -0.06)], stroke);
        }
        Icon::AutoTone => {
            // Magic wand + 3 sparkles
            painter.line_segment([p(-0.36, 0.36), p(0.18, -0.18)], stroke);
            // Bright wand tip
            painter.line_segment(
                [p(0.04, -0.04), p(0.18, -0.18)],
                Stroke::new(sw * 1.4, color),
            );
            // Sparkle 1 (top right)
            draw_sparkle(painter, p(0.24, -0.26), s * 0.15, thin);
            // Sparkle 2 (top)
            draw_sparkle(painter, p(-0.06, -0.30), s * 0.11, thin);
            // Sparkle 3 (right)
            draw_sparkle(painter, p(0.30, 0.06), s * 0.11, thin);
        }
        Icon::BrightnessContrast => {
            // Classic sun/contrast circle: left half filled, right half outline + outer sun rays
            let radius = s * 0.23;
            painter.circle_stroke(c, radius, stroke);
            // Fill left semicircle with polygon
            let mut semi = Vec::with_capacity(18);
            for i in 0..=16 {
                let angle = std::f32::consts::FRAC_PI_2
                    + std::f32::consts::PI * (i as f32 / 16.0);
                semi.push(c + Vec2::new(angle.cos() * radius, angle.sin() * radius));
            }
            painter.add(egui::Shape::convex_polygon(semi, color, Stroke::NONE));

            // 8 clean short rays around the circle
            for i in 0..8 {
                let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
                let dir = Vec2::new(angle.cos(), angle.sin());
                painter.line_segment(
                    [c + dir * (s * 0.32), c + dir * (s * 0.42)],
                    thin,
                );
            }
        }
        Icon::Rotate | Icon::RotateRight => {
            // Circular clockwise arrow: starts bottom-left, sweeps over top to right, pointing down-right
            let radius = s * 0.31;
            draw_arc_arrow(
                painter,
                c,
                radius,
                std::f32::consts::PI * 0.60,
                std::f32::consts::PI * 1.95,
                s * 0.16,
                stroke,
                false,
            );
        }
        Icon::RotateLeft => {
            // Mirror of RotateRight: sweeps over top to left, pointing down-left (counter-clockwise)
            let radius = s * 0.31;
            draw_arc_arrow(
                painter,
                c,
                radius,
                std::f32::consts::PI * 0.60,
                std::f32::consts::PI * 1.95,
                s * 0.16,
                stroke,
                true,
            );
        }
        Icon::Rotate180 => {
            // Two opposing semicircular arrows (clear 180° rotation glyph)
            let radius = s * 0.31;
            draw_arc_arrow(
                painter,
                c,
                radius,
                std::f32::consts::PI * 1.12,
                std::f32::consts::PI * 1.88,
                s * 0.14,
                stroke,
                false,
            );
            draw_arc_arrow(
                painter,
                c,
                radius,
                std::f32::consts::PI * 0.12,
                std::f32::consts::PI * 0.88,
                s * 0.14,
                stroke,
                false,
            );
        }
        Icon::RemoveBg => {
            // Frame with subtle checkered/removed background dots + crisp foreground object silhouette
            let frame = Rect::from_min_max(p(-0.38, -0.38), p(0.38, 0.38));
            painter.rect_stroke(frame, 2.0, thin, egui::StrokeKind::Middle);
            // Small checkerboard squares in top-left & top-right background corners
            let sq = s * 0.11;
            let muted = color.gamma_multiply(0.40);
            for (gx, gy) in [(-0.32, -0.32), (-0.16, -0.32), (0.20, -0.32), (-0.32, -0.16)] {
                painter.rect_filled(Rect::from_center_size(p(gx, gy), Vec2::splat(sq)), 0.0, muted);
            }
            // Crisp central subject (head + shoulders / vase-like silhouette)
            painter.circle_filled(p(0.0, -0.08), s * 0.13, color);
            let base = Rect::from_min_max(p(-0.22, 0.10), p(0.22, 0.34));
            painter.rect_filled(base, s * 0.09, color);
        }
        Icon::Watermark => {
            // Photo frame + stamp/badge in bottom-right corner
            let frame = Rect::from_min_max(p(-0.38, -0.34), p(0.38, 0.34));
            painter.rect_stroke(frame, 2.0, stroke, egui::StrokeKind::Middle);
            // Faint photo mountain line inside
            let mtn = vec![
                p(-0.32, 0.18),
                p(-0.12, -0.06),
                p(0.04, 0.10),
                p(0.16, -0.02),
            ];
            painter.add(egui::Shape::line(
                mtn,
                Stroke::new((s * 0.055).max(1.2), color.gamma_multiply(0.55)),
            ));
            // Bold watermark stamp circle in bottom-right corner
            painter.circle_filled(p(0.22, 0.18), s * 0.16, color);
            painter.circle_stroke(
                p(0.22, 0.18),
                s * 0.08,
                Stroke::new((s * 0.05).max(1.2), Color32::from_rgb(38, 41, 48)),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_arc_arrow(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    start_angle: f32,
    end_angle: f32,
    head_len: f32,
    stroke: Stroke,
    mirror_x: bool,
) {
    let steps = 20usize;
    let sx = if mirror_x { -1.0 } else { 1.0 };
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let a = start_angle + (end_angle - start_angle) * (i as f32 / steps as f32);
        pts.push(center + Vec2::new(a.cos() * radius * sx, a.sin() * radius));
    }
    let tip = *pts.last().unwrap();
    painter.add(egui::Shape::line(pts, stroke));

    // Exact tangent at end_angle pointing in travel direction
    let dir = Vec2::new(-end_angle.sin() * sx, end_angle.cos()).normalized();
    let back = -dir;
    let spread = 0.65_f32; // ~37 degrees
    let (sin_s, cos_s) = spread.sin_cos();
    let wing1 = Vec2::new(back.x * cos_s - back.y * sin_s, back.x * sin_s + back.y * cos_s);
    let wing2 = Vec2::new(back.x * cos_s + back.y * sin_s, -back.x * sin_s + back.y * cos_s);

    painter.line_segment([tip, tip + wing1 * head_len], stroke);
    painter.line_segment([tip, tip + wing2 * head_len], stroke);
}

fn draw_sparkle(painter: &egui::Painter, center: Pos2, radius: f32, stroke: Stroke) {
    painter.line_segment(
        [
            Pos2::new(center.x - radius, center.y),
            Pos2::new(center.x + radius, center.y),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - radius),
            Pos2::new(center.x, center.y + radius),
        ],
        stroke,
    );
}
