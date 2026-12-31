use crate::bg_remove::{self, BgMode};
use crate::canvas::{AspectPreset, CanvasRenderer, CropState};
use crate::dialogs::{
    show_error_dialog, AfterSaveAction, JpgDialogOutcome, JpgQualityDialog, UnsavedOutcome,
    UnsavedPrompt,
};
use crate::document::TabDocument;
use crate::icons::{draw_icon, Icon};
use crate::image_ops::{self, SaveFormat, WatermarkPosition};
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Sense, Stroke, Vec2};
use image::{GrayImage, RgbaImage};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

const ORANGE_MODIFIED: Color32 = Color32::from_rgb(255, 162, 42);
const ACCENT_BLUE: Color32 = Color32::from_rgb(56, 132, 224);
const GREEN_CONFIRM: Color32 = Color32::from_rgb(38, 138, 72);

#[derive(Debug, Clone)]
struct ResizeState {
    width_text: String,
    height_text: String,
    lock_aspect: bool,
    orig_w: u32,
    orig_h: u32,
}

impl ResizeState {
    fn new(w: u32, h: u32) -> Self {
        Self {
            width_text: w.to_string(),
            height_text: h.to_string(),
            lock_aspect: true,
            orig_w: w.max(1),
            orig_h: h.max(1),
        }
    }

    fn parsed_dimensions(&self) -> Option<(u32, u32)> {
        let w = self.width_text.trim().parse::<u32>().ok()?;
        let h = self.height_text.trim().parse::<u32>().ok()?;
        if w == 0 || h == 0 || w > 16384 || h > 16384 {
            return None;
        }
        Some((w, h))
    }

    fn set_from_width(&mut self, new_w: u32) {
        let w = new_w.clamp(1, 16384);
        self.width_text = w.to_string();
        if self.lock_aspect {
            let h = ((w as f64 * self.orig_h as f64) / self.orig_w as f64)
                .round()
                .clamp(1.0, 16384.0) as u32;
            self.height_text = h.to_string();
        }
    }

    fn set_from_height(&mut self, new_h: u32) {
        let h = new_h.clamp(1, 16384);
        self.height_text = h.to_string();
        if self.lock_aspect {
            let w = ((h as f64 * self.orig_w as f64) / self.orig_h as f64)
                .round()
                .clamp(1.0, 16384.0) as u32;
            self.width_text = w.to_string();
        }
    }

    fn set_scale_percent(&mut self, percent: f64) {
        let w = ((self.orig_w as f64) * percent / 100.0)
            .round()
            .clamp(1.0, 16384.0) as u32;
        let h = ((self.orig_h as f64) * percent / 100.0)
            .round()
            .clamp(1.0, 16384.0) as u32;
        self.width_text = w.to_string();
        self.height_text = h.to_string();
    }

    fn set_max_side(&mut self, max_side: u32) {
        let longest = self.orig_w.max(self.orig_h) as f64;
        let scale = (max_side as f64 / longest).min(1.0);
        let w = ((self.orig_w as f64) * scale).round().clamp(1.0, 16384.0) as u32;
        let h = ((self.orig_h as f64) * scale).round().clamp(1.0, 16384.0) as u32;
        self.width_text = w.to_string();
        self.height_text = h.to_string();
    }
}

#[derive(Debug, Clone)]
struct BrightnessContrastState {
    brightness: i32,
    contrast: i32,
    last_applied_b: i32,
    last_applied_c: i32,
    comparing_original: bool,
}

impl Default for BrightnessContrastState {
    fn default() -> Self {
        Self {
            brightness: 0,
            contrast: 0,
            last_applied_b: 0,
            last_applied_c: 0,
            comparing_original: false,
        }
    }
}

struct RemoveBgState {
    pending: Option<Receiver<Result<GrayImage, String>>>,
    mask: Option<GrayImage>,
    error: Option<String>,
    mode: BgMode,
    edge_shift: i32,
    auto_crop: bool,
    comparing_original: bool,
    preview_dirty: bool,
    started_at: Instant,
}

struct WatermarkState {
    path: Option<PathBuf>,
    image: Option<RgbaImage>,
    position: WatermarkPosition,
    size_pct: u32,
    opacity_pct: u32,
    comparing_original: bool,
    preview_dirty: bool,
}

impl WatermarkState {
    fn load_with_saved_prefs() -> Self {
        let mut state = Self {
            path: None,
            image: None,
            position: WatermarkPosition::BottomRight,
            size_pct: 22,
            opacity_pct: 55,
            comparing_original: false,
            preview_dirty: false,
        };

        if let Some(cfg_path) = watermark_config_path() {
            if let Ok(content) = std::fs::read_to_string(cfg_path) {
                let mut lines = content.lines();
                if let Some(p) = lines.next().filter(|s| !s.trim().is_empty()) {
                    let pb = PathBuf::from(p.trim());
                    if pb.is_file() {
                        if let Ok((img, _)) = image_ops::load_image(&pb) {
                            state.path = Some(pb);
                            state.image = Some(img);
                            state.preview_dirty = true;
                        }
                    }
                }
                if let Some(pos_line) = lines.next() {
                    state.position = WatermarkPosition::from_key(pos_line);
                }
                if let Some(sz_line) = lines.next() {
                    if let Ok(v) = sz_line.trim().parse::<u32>() {
                        state.size_pct = v.clamp(5, 80);
                    }
                }
                if let Some(op_line) = lines.next() {
                    if let Ok(v) = op_line.trim().parse::<u32>() {
                        state.opacity_pct = v.clamp(10, 100);
                    }
                }
            }
        }

        state
    }

    fn save_prefs(&self) {
        if let Some(cfg_path) = watermark_config_path() {
            if let Some(parent) = cfg_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let path_str = self
                .path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            let content = format!(
                "{}\n{}\n{}\n{}\n",
                path_str,
                self.position.as_key(),
                self.size_pct,
                self.opacity_pct
            );
            let _ = std::fs::write(cfg_path, content);
        }
    }
}

fn watermark_config_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|d| d.join("PapaShop").join("watermark.cfg"))
}

enum ActiveTool {
    None,
    Crop(CropState),
    Resize(ResizeState),
    BrightnessContrast(BrightnessContrastState),
    Rotate,
    RemoveBg(RemoveBgState),
    Watermark(WatermarkState),
}

struct ToastMessage {
    text: String,
    created: Instant,
    duration: Duration,
}

pub struct PapaShopApp {
    tabs: Vec<TabDocument>,
    active_tab: Option<usize>,
    next_doc_id: u64,
    active_tool: ActiveTool,
    canvas: CanvasRenderer,
    jpg_dialog: Option<JpgQualityDialog>,
    unsaved_prompt: Option<UnsavedPrompt>,
    error_message: Option<String>,
    toast: Option<ToastMessage>,
    allow_close: bool,
    pending_save_all_exit: bool,
}

impl PapaShopApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_files: Vec<PathBuf>) -> Self {
        configure_accessible_style(&cc.egui_ctx);

        let mut app = Self {
            tabs: Vec::new(),
            active_tab: None,
            next_doc_id: 1,
            active_tool: ActiveTool::None,
            canvas: CanvasRenderer::default(),
            jpg_dialog: None,
            unsaved_prompt: None,
            error_message: None,
            toast: None,
            allow_close: false,
            pending_save_all_exit: false,
        };

        for path in initial_files {
            app.open_path(path);
        }

        app
    }

    fn show_toast(&mut self, text: impl Into<String>) {
        self.toast = Some(ToastMessage {
            text: text.into(),
            created: Instant::now(),
            duration: Duration::from_secs(3),
        });
    }

    fn cancel_active_tool(&mut self) {
        if let Some(idx) = self.active_tab {
            if let Some(doc) = self.tabs.get_mut(idx) {
                doc.clear_preview();
            }
        }
        self.active_tool = ActiveTool::None;
    }

    fn open_path(&mut self, path: PathBuf) {
        // If already open, switch to that tab
        if let Some(existing_idx) = self
            .tabs
            .iter()
            .position(|t| t.path.as_deref() == Some(path.as_path()))
        {
            self.cancel_active_tool();
            self.active_tab = Some(existing_idx);
            self.show_toast("Esta imagen ya estaba abierta");
            return;
        }

        let id = self.next_doc_id;
        self.next_doc_id += 1;
        match TabDocument::from_file(id, path) {
            Ok(doc) => {
                let name = doc.display_name();
                self.cancel_active_tool();
                self.tabs.push(doc);
                self.active_tab = Some(self.tabs.len() - 1);
                self.show_toast(format!("Imagen abierta: {name}"));
            }
            Err(err) => {
                self.error_message = Some(err);
            }
        }
    }

    fn open_files_dialog(&mut self) {
        let files = rfd::FileDialog::new()
            .set_title("Abrir imagen")
            .add_filter(
                "Imágenes compatibles (JPG, PNG, WEBP, BMP)",
                &["jpg", "jpeg", "png", "webp", "bmp"],
            )
            .add_filter("JPG (*.jpg, *.jpeg)", &["jpg", "jpeg"])
            .add_filter("PNG (*.png)", &["png"])
            .add_filter("WEBP (*.webp)", &["webp"])
            .add_filter("BMP (*.bmp)", &["bmp"])
            .pick_files();

        if let Some(paths) = files {
            for p in paths {
                self.open_path(p);
            }
        }
    }

    fn save_tab_direct(&mut self, tab_idx: usize, after_save: AfterSaveAction) -> bool {
        let Some(doc) = self.tabs.get(tab_idx) else {
            return false;
        };
        if let Some(path) = doc.path.clone() {
            let format = doc.format;
            let quality = doc.last_jpeg_quality;
            match image_ops::save_image(&doc.image, &path, format, quality) {
                Ok(()) => {
                    let name = doc.display_name();
                    if let Some(doc_mut) = self.tabs.get_mut(tab_idx) {
                        doc_mut.mark_saved(path, format, quality);
                    }
                    self.show_toast(format!("Guardado correctamente: {name}"));
                    self.finish_after_save(after_save);
                    true
                }
                Err(e) => {
                    self.error_message = Some(e);
                    false
                }
            }
        } else {
            self.save_tab_as_dialog(tab_idx, after_save)
        }
    }

    fn save_tab_as_dialog(&mut self, tab_idx: usize, after_save: AfterSaveAction) -> bool {
        let Some(doc) = self.tabs.get(tab_idx) else {
            return false;
        };

        // Default filename always suggests .jpg (default output format)
        let default_stem = doc
            .path
            .as_ref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .unwrap_or("imagen");
        let default_name = format!("{default_stem}.jpg");

        let mut dialog = rfd::FileDialog::new()
            .set_title("Guardar imagen como...")
            .set_file_name(&default_name)
            .add_filter("Imagen JPG — Recomendada (*.jpg)", &["jpg", "jpeg"])
            .add_filter("Imagen PNG — Con transparencia (*.png)", &["png"])
            .add_filter("Imagen WEBP — Con transparencia (*.webp)", &["webp"])
            .add_filter("Imagen BMP (*.bmp)", &["bmp"]);

        if let Some(parent) = doc.path.as_ref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(parent);
        }

        let Some(mut chosen_path) = dialog.save_file() else {
            return false;
        };

        let format = match SaveFormat::from_path(&chosen_path) {
            Some(fmt) => fmt,
            None => {
                // Default to JPG if user omitted an extension
                chosen_path.set_extension("jpg");
                SaveFormat::Jpeg
            }
        };

        if format == SaveFormat::Jpeg {
            let quality = doc.last_jpeg_quality;
            self.jpg_dialog = Some(JpgQualityDialog::new(
                tab_idx,
                chosen_path,
                quality,
                &doc.image,
                after_save,
            ));
            true
        } else {
            match image_ops::save_image(&doc.image, &chosen_path, format, 90) {
                Ok(()) => {
                    let saved_name = chosen_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("imagen")
                        .to_string();
                    if let Some(doc_mut) = self.tabs.get_mut(tab_idx) {
                        doc_mut.mark_saved(chosen_path, format, 90);
                    }
                    self.show_toast(format!("Guardado como: {saved_name}"));
                    self.finish_after_save(after_save);
                    true
                }
                Err(e) => {
                    self.error_message = Some(e);
                    false
                }
            }
        }
    }

    fn finish_after_save(&mut self, action: AfterSaveAction) {
        match action {
            AfterSaveAction::None => {}
            AfterSaveAction::CloseTab(idx) => {
                self.close_tab_immediately(idx);
            }
            AfterSaveAction::ContinueExit => {
                self.pending_save_all_exit = true;
            }
        }
    }

    fn request_close_tab(&mut self, idx: usize) {
        let Some(doc) = self.tabs.get(idx) else {
            return;
        };
        if doc.modified {
            self.unsaved_prompt = Some(UnsavedPrompt::CloseTab {
                tab_index: idx,
                name: doc.display_name(),
            });
        } else {
            self.close_tab_immediately(idx);
        }
    }

    fn close_tab_immediately(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        if self.active_tab == Some(idx) {
            self.cancel_active_tool();
        }
        self.tabs.remove(idx);
        if self.tabs.is_empty() {
            self.active_tab = None;
        } else if let Some(active) = self.active_tab {
            if active >= self.tabs.len() {
                self.active_tab = Some(self.tabs.len() - 1);
            } else if idx < active {
                self.active_tab = Some(active - 1);
            }
        }
    }

    fn request_exit(&mut self, ctx: &egui::Context) {
        let dirty_names: Vec<String> = self
            .tabs
            .iter()
            .filter(|t| t.modified)
            .map(|t| t.display_name())
            .collect();

        if dirty_names.is_empty() {
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            self.unsaved_prompt = Some(UnsavedPrompt::CloseApp { dirty_names });
        }
    }

    fn process_save_all_and_exit(&mut self, ctx: &egui::Context) {
        if !self.pending_save_all_exit || self.jpg_dialog.is_some() {
            return;
        }
        if let Some(dirty_idx) = self.tabs.iter().position(|t| t.modified) {
            self.active_tab = Some(dirty_idx);
            let started = self.save_tab_direct(dirty_idx, AfterSaveAction::ContinueExit);
            if !started {
                // User cancelled saving a file -> abort exit cleanly
                self.pending_save_all_exit = false;
            }
        } else {
            self.pending_save_all_exit = false;
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn trigger_auto_tone(&mut self) {
        self.cancel_active_tool();
        let Some(idx) = self.active_tab else {
            return;
        };
        if let Some(doc) = self.tabs.get_mut(idx) {
            let enhanced = image_ops::auto_tone_and_color(&doc.image);
            doc.apply_edit(enhanced);
            self.show_toast("Tono y color automático aplicado (podés Deshacer arriba)");
        }
    }

    fn toggle_crop_tool(&mut self) {
        let already = matches!(self.active_tool, ActiveTool::Crop(_));
        self.cancel_active_tool();
        if !already {
            if let Some(idx) = self.active_tab {
                if let Some(doc) = self.tabs.get(idx) {
                    let (w, h) = doc.dimensions();
                    self.active_tool = ActiveTool::Crop(CropState::new_for_image(w, h));
                }
            }
        }
    }

    fn toggle_resize_tool(&mut self) {
        let already = matches!(self.active_tool, ActiveTool::Resize(_));
        self.cancel_active_tool();
        if !already {
            if let Some(idx) = self.active_tab {
                if let Some(doc) = self.tabs.get(idx) {
                    let (w, h) = doc.dimensions();
                    self.active_tool = ActiveTool::Resize(ResizeState::new(w, h));
                }
            }
        }
    }

    fn toggle_brightness_tool(&mut self) {
        let already = matches!(self.active_tool, ActiveTool::BrightnessContrast(_));
        self.cancel_active_tool();
        if !already && self.active_tab.is_some() {
            self.active_tool =
                ActiveTool::BrightnessContrast(BrightnessContrastState::default());
        }
    }

    fn toggle_rotate_tool(&mut self) {
        let already = matches!(self.active_tool, ActiveTool::Rotate);
        self.cancel_active_tool();
        if !already && self.active_tab.is_some() {
            self.active_tool = ActiveTool::Rotate;
        }
    }

    fn toggle_remove_bg_tool(&mut self, ctx: &egui::Context) {
        let already = matches!(self.active_tool, ActiveTool::RemoveBg(_));
        self.cancel_active_tool();
        if already {
            return;
        }
        let Some(idx) = self.active_tab else {
            return;
        };
        let Some(doc) = self.tabs.get(idx) else {
            return;
        };

        let img_clone = doc.image.clone();
        let ctx_clone = ctx.clone();
        let (tx, rx) = mpsc::channel();

        std::thread::spawn(move || {
            let res = bg_remove::predict_foreground_mask(&img_clone);
            let _ = tx.send(res);
            ctx_clone.request_repaint();
        });

        self.active_tool = ActiveTool::RemoveBg(RemoveBgState {
            pending: Some(rx),
            mask: None,
            error: None,
            mode: BgMode::White,
            edge_shift: 0,
            auto_crop: false,
            comparing_original: false,
            preview_dirty: false,
            started_at: Instant::now(),
        });
    }

    fn toggle_watermark_tool(&mut self) {
        let already = matches!(self.active_tool, ActiveTool::Watermark(_));
        self.cancel_active_tool();
        if !already && self.active_tab.is_some() {
            self.active_tool = ActiveTool::Watermark(WatermarkState::load_with_saved_prefs());
        }
    }

    fn apply_rotation(&mut self, degrees_cw: u16) {
        let Some(idx) = self.active_tab else {
            return;
        };
        if let Some(doc) = self.tabs.get_mut(idx) {
            let (rotated, msg) = match degrees_cw {
                90 => (
                    image_ops::rotate_90_cw(&doc.image),
                    "Foto rotada 90° a la derecha",
                ),
                270 => (
                    image_ops::rotate_90_ccw(&doc.image),
                    "Foto rotada 90° a la izquierda",
                ),
                _ => (image_ops::rotate_180(&doc.image), "Foto rotada 180°"),
            };
            doc.apply_edit(rotated);
            doc.needs_fit = true;
            self.show_toast(msg);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.jpg_dialog.is_some() || self.unsaved_prompt.is_some() || self.error_message.is_some() {
            return;
        }
        // Avoid triggering shortcuts while typing inside a text box (e.g. Resize width/height)
        let typing = ctx.wants_keyboard_input();

        // Consume Ctrl+Shift+Tab and Ctrl+Tab before egui's built-in Tab focus navigation
        let (prev_tab, next_tab) = ctx.input_mut(|i| {
            let prev = i.consume_key(
                egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
                egui::Key::Tab,
            );
            let next = i.consume_key(egui::Modifiers::CTRL, egui::Key::Tab);
            (prev, next)
        });

        if (prev_tab || next_tab) && self.tabs.len() > 1 {
            let len = self.tabs.len();
            let cur = self.active_tab.unwrap_or(0);
            let target = if prev_tab {
                (cur + len - 1) % len
            } else {
                (cur + 1) % len
            };
            self.cancel_active_tool();
            self.active_tab = Some(target);
        }

        let (open, save, save_as, undo, redo, zoom_fit, zoom_100, zoom_in, zoom_out, esc, enter) =
            ctx.input(|i| {
                let ctrl = i.modifiers.ctrl || i.modifiers.command;
                (
                    ctrl && i.key_pressed(egui::Key::O),
                    ctrl && !i.modifiers.shift && i.key_pressed(egui::Key::S),
                    ctrl && i.modifiers.shift && i.key_pressed(egui::Key::S),
                    ctrl && !typing && i.key_pressed(egui::Key::Z),
                    ctrl && !typing && i.key_pressed(egui::Key::Y),
                    ctrl && !typing && i.key_pressed(egui::Key::Num0),
                    ctrl && !typing && i.key_pressed(egui::Key::Num1),
                    ctrl && !typing && (i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals)),
                    ctrl && !typing && i.key_pressed(egui::Key::Minus),
                    !typing && i.key_pressed(egui::Key::Escape),
                    !typing && i.key_pressed(egui::Key::Enter),
                )
            });

        if open {
            self.open_files_dialog();
        }
        if save {
            if let Some(idx) = self.active_tab {
                self.cancel_active_tool();
                self.save_tab_direct(idx, AfterSaveAction::None);
            }
        }
        if save_as {
            if let Some(idx) = self.active_tab {
                self.cancel_active_tool();
                self.save_tab_as_dialog(idx, AfterSaveAction::None);
            }
        }
        if undo {
            self.cancel_active_tool();
            if let Some(idx) = self.active_tab {
                if let Some(doc) = self.tabs.get_mut(idx) {
                    if doc.undo() {
                        self.show_toast("Cambio deshecho");
                    }
                }
            }
        }
        if redo {
            self.cancel_active_tool();
            if let Some(idx) = self.active_tab {
                if let Some(doc) = self.tabs.get_mut(idx) {
                    if doc.redo() {
                        self.show_toast("Cambio rehecho");
                    }
                }
            }
        }
        if zoom_fit {
            if let Some(idx) = self.active_tab {
                if let Some(doc) = self.tabs.get_mut(idx) {
                    doc.needs_fit = true;
                }
            }
        }
        if zoom_100 {
            if let Some(idx) = self.active_tab {
                if let Some(doc) = self.tabs.get_mut(idx) {
                    doc.set_zoom_centered(1.0);
                    doc.pan = Vec2::ZERO;
                }
            }
        }
        if zoom_in {
            if let Some(idx) = self.active_tab {
                if let Some(doc) = self.tabs.get_mut(idx) {
                    let next = doc.zoom * 1.25;
                    doc.set_zoom_centered(next);
                }
            }
        }
        if zoom_out {
            if let Some(idx) = self.active_tab {
                if let Some(doc) = self.tabs.get_mut(idx) {
                    let next = doc.zoom / 1.25;
                    doc.set_zoom_centered(next);
                }
            }
        }
        if esc {
            self.cancel_active_tool();
        }
        if enter {
            if matches!(self.active_tool, ActiveTool::Crop(_)) {
                self.apply_crop();
            }
        }
    }

    fn apply_crop(&mut self) {
        let crop_copy = match &self.active_tool {
            ActiveTool::Crop(c) => c.clone(),
            _ => return,
        };
        if let Some(idx) = self.active_tab {
            if let Some(doc) = self.tabs.get_mut(idx) {
                let (w, h) = doc.dimensions();
                let (cx, cy, cw, ch) = crop_copy.as_pixels(w, h);
                let cropped = image_ops::crop_image(&doc.image, cx, cy, cw, ch);
                doc.apply_edit(cropped);
                doc.needs_fit = true;
                self.show_toast(format!("Imagen recortada a {cw} × {ch} px"));
            }
        }
        self.active_tool = ActiveTool::None;
    }

    fn show_top_bar(&mut self, ctx: &egui::Context) {
        let has_tab = self.active_tab.is_some();
        let (can_undo, can_redo) = self
            .active_tab
            .and_then(|i| self.tabs.get(i))
            .map(|d| (d.can_undo(), d.can_redo()))
            .unwrap_or((false, false));

        egui::TopBottomPanel::top("top_bar")
            .exact_height(60.0)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(38, 41, 48))
                    .inner_margin(Margin::symmetric(12, 8))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(58, 62, 72))),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;

                    if top_action_button(ui, Icon::Open, "Abrir", true, None)
                        .on_hover_text("Abrir una o más fotos (Ctrl+O)")
                        .clicked()
                    {
                        self.open_files_dialog();
                    }

                    if top_action_button(ui, Icon::Save, "Guardar", has_tab, None)
                        .on_hover_text("Guardar cambios en el archivo actual (Ctrl+S)")
                        .clicked()
                    {
                        if let Some(idx) = self.active_tab {
                            self.cancel_active_tool();
                            self.save_tab_direct(idx, AfterSaveAction::None);
                        }
                    }

                    if top_action_button(ui, Icon::SaveAs, "Guardar como", has_tab, None)
                        .on_hover_text("Guardar una copia eligiendo formato o calidad JPG (Ctrl+Mayús+S)")
                        .clicked()
                    {
                        if let Some(idx) = self.active_tab {
                            self.cancel_active_tool();
                            self.save_tab_as_dialog(idx, AfterSaveAction::None);
                        }
                    }

                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(6.0);

                    if top_action_button(ui, Icon::Undo, "Deshacer", can_undo, None)
                        .on_hover_text("Deshacer el último cambio (Ctrl+Z)")
                        .clicked()
                    {
                        self.cancel_active_tool();
                        if let Some(idx) = self.active_tab {
                            if let Some(doc) = self.tabs.get_mut(idx) {
                                if doc.undo() {
                                    self.show_toast("Cambio deshecho");
                                }
                            }
                        }
                    }

                    if top_action_button(ui, Icon::Redo, "Rehacer", can_redo, None)
                        .on_hover_text("Volver a aplicar el cambio deshecho (Ctrl+Y)")
                        .clicked()
                    {
                        self.cancel_active_tool();
                        if let Some(idx) = self.active_tab {
                            if let Some(doc) = self.tabs.get_mut(idx) {
                                if doc.redo() {
                                    self.show_toast("Cambio rehecho");
                                }
                            }
                        }
                    }

                    // Push "Salir" cleanly to the right edge
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if top_action_button(
                            ui,
                            Icon::Exit,
                            "Salir",
                            true,
                            Some(Color32::from_rgb(138, 48, 52)),
                        )
                        .on_hover_text("Cerrar PapaShop")
                        .clicked()
                        {
                            self.request_exit(ctx);
                        }
                    });
                });
            });
    }

    fn show_tab_bar(&mut self, ctx: &egui::Context) {
        if self.tabs.is_empty() {
            return;
        }

        let mut switch_to: Option<usize> = None;
        let mut close_req: Option<usize> = None;

        egui::TopBottomPanel::top("tab_bar")
            .exact_height(42.0)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(28, 30, 35))
                    .inner_margin(Margin {
                        left: 8,
                        right: 8,
                        top: 5,
                        bottom: 0,
                    }),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::horizontal()
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;

                            for (idx, doc) in self.tabs.iter().enumerate() {
                                let is_active = self.active_tab == Some(idx);
                                let bg = if is_active {
                                    Color32::from_rgb(48, 52, 62)
                                } else {
                                    Color32::from_rgb(35, 38, 44)
                                };
                                let border = if is_active {
                                    Color32::from_rgb(76, 84, 100)
                                } else {
                                    Color32::from_rgb(48, 51, 58)
                                };

                                let frame_resp = egui::Frame::NONE
                                    .fill(bg)
                                    .corner_radius(CornerRadius {
                                        nw: 6,
                                        ne: 6,
                                        sw: 0,
                                        se: 0,
                                    })
                                    .stroke(Stroke::new(1.0_f32, border))
                                    .inner_margin(Margin::symmetric(12, 6))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;

                                            // Filename button (clickable to activate tab)
                                            let name = doc.display_name();
                                            let name_color = if is_active {
                                                Color32::WHITE
                                            } else {
                                                Color32::from_rgb(185, 192, 204)
                                            };

                                            let label_resp = ui.add(
                                                egui::Label::new(
                                                    RichText::new(name)
                                                        .size(15.5)
                                                        .color(name_color)
                                                        .strong(),
                                                )
                                                .sense(Sense::click()),
                                            );
                                            if label_resp.clicked() {
                                                switch_to = Some(idx);
                                            }
                                            if label_resp.middle_clicked() {
                                                close_req = Some(idx);
                                            }

                                            // Orange asterisk indicator when modified
                                            if doc.modified {
                                                ui.label(
                                                    RichText::new("*")
                                                        .size(21.0)
                                                        .strong()
                                                        .color(ORANGE_MODIFIED),
                                                )
                                                .on_hover_text("Imagen con cambios sin guardar");
                                            }

                                            ui.add_space(4.0);

                                            // Vector-drawn close 'X' button per tab (never relies on font glyphs)
                                            let (x_rect, x_resp) = ui.allocate_exact_size(
                                                Vec2::splat(24.0),
                                                Sense::click(),
                                            );
                                            if ui.is_rect_visible(x_rect) {
                                                let hovered = x_resp.hovered();
                                                if hovered {
                                                    ui.painter().rect_filled(
                                                        x_rect,
                                                        5.0,
                                                        Color32::from_rgb(175, 58, 58),
                                                    );
                                                }
                                                let x_color = if hovered {
                                                    Color32::WHITE
                                                } else {
                                                    Color32::from_rgb(205, 212, 224)
                                                };
                                                let c = x_rect.center();
                                                let r = 5.0;
                                                let x_stroke = Stroke::new(2.0_f32, x_color);
                                                ui.painter().line_segment(
                                                    [
                                                        egui::Pos2::new(c.x - r, c.y - r),
                                                        egui::Pos2::new(c.x + r, c.y + r),
                                                    ],
                                                    x_stroke,
                                                );
                                                ui.painter().line_segment(
                                                    [
                                                        egui::Pos2::new(c.x + r, c.y - r),
                                                        egui::Pos2::new(c.x - r, c.y + r),
                                                    ],
                                                    x_stroke,
                                                );
                                            }
                                            if x_resp
                                                .on_hover_text("Cerrar esta pestaña")
                                                .clicked()
                                            {
                                                close_req = Some(idx);
                                            }
                                        });
                                    });

                                // Blue top highlight bar on active tab
                                if is_active {
                                    let r = frame_resp.response.rect;
                                    ui.painter().line_segment(
                                        [
                                            egui::Pos2::new(r.left() + 4.0, r.top() + 1.5),
                                            egui::Pos2::new(r.right() - 4.0, r.top() + 1.5),
                                        ],
                                        Stroke::new(3.0_f32, ACCENT_BLUE),
                                    );
                                }
                            }
                        });
                    });
            });

        if let Some(idx) = switch_to {
            if self.active_tab != Some(idx) {
                self.cancel_active_tool();
                self.active_tab = Some(idx);
            }
        }
        if let Some(idx) = close_req {
            self.request_close_tab(idx);
        }
    }

    fn show_left_toolbar(&mut self, ctx: &egui::Context) {
        let enabled = self.active_tab.is_some();
        let is_crop = matches!(self.active_tool, ActiveTool::Crop(_));
        let is_resize = matches!(self.active_tool, ActiveTool::Resize(_));
        let is_bc = matches!(self.active_tool, ActiveTool::BrightnessContrast(_));
        let is_rotate = matches!(self.active_tool, ActiveTool::Rotate);
        let is_remove_bg = matches!(self.active_tool, ActiveTool::RemoveBg(_));
        let is_watermark = matches!(self.active_tool, ActiveTool::Watermark(_));

        egui::SidePanel::left("vertical_toolbar")
            .exact_width(110.0)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(38, 41, 48))
                    .inner_margin(Margin::symmetric(8, 10))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(56, 60, 70))),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.spacing_mut().item_spacing.y = 10.0;

                            if vertical_tool_button(ui, Icon::Crop, "Recortar", is_crop, enabled)
                                .on_hover_text("Recortar una parte de la foto")
                                .clicked()
                            {
                                self.toggle_crop_tool();
                            }

                            if vertical_tool_button(ui, Icon::Resize, "Tamaño", is_resize, enabled)
                                .on_hover_text("Cambiar el ancho y alto de la foto")
                                .clicked()
                            {
                                self.toggle_resize_tool();
                            }

                            if vertical_tool_button(ui, Icon::AutoTone, "Tono\nAuto", false, enabled)
                                .on_hover_text("Mejorar automáticamente el tono y los colores en un clic")
                                .clicked()
                            {
                                self.trigger_auto_tone();
                            }

                            if vertical_tool_button(
                                ui,
                                Icon::BrightnessContrast,
                                "Brillo y\nContraste",
                                is_bc,
                                enabled,
                            )
                            .on_hover_text("Ajustar luz (brillo) y fuerza (contraste)")
                            .clicked()
                            {
                                self.toggle_brightness_tool();
                            }

                            if vertical_tool_button(ui, Icon::Rotate, "Rotar", is_rotate, enabled)
                                .on_hover_text("Girar la foto 90° a la derecha, 90° a la izquierda o 180°")
                                .clicked()
                            {
                                self.toggle_rotate_tool();
                            }

                            if vertical_tool_button(
                                ui,
                                Icon::RemoveBg,
                                "Quitar\nfondo",
                                is_remove_bg,
                                enabled,
                            )
                            .on_hover_text("Detectar el objeto principal y dejar el fondo blanco o transparente")
                            .clicked()
                            {
                                self.toggle_remove_bg_tool(ctx);
                            }

                            if vertical_tool_button(
                                ui,
                                Icon::Watermark,
                                "Marca\nde agua",
                                is_watermark,
                                enabled,
                            )
                            .on_hover_text("Agregar un logo o imagen PNG con transparencia en una esquina o el centro")
                            .clicked()
                            {
                                self.toggle_watermark_tool();
                            }
                        });
                    });
            });
    }

    fn show_tool_options_panel(&mut self, ctx: &egui::Context) {
        if matches!(self.active_tool, ActiveTool::None) || self.active_tab.is_none() {
            return;
        }
        let tab_idx = self.active_tab.unwrap();

        let mut action_apply_crop = false;
        let mut action_apply_resize: Option<(u32, u32)> = None;
        let mut action_apply_bc: Option<(i32, i32)> = None;
        let mut action_rotate_cw: Option<u16> = None;
        let mut action_apply_remove_bg = false;
        let mut action_apply_watermark = false;
        let mut action_cancel = false;

        egui::SidePanel::left("tool_options_panel")
            .exact_width(292.0)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(44, 47, 56))
                    .inner_margin(Margin::symmetric(14, 14))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(64, 68, 80))),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                let (img_w, img_h) = self.tabs[tab_idx].dimensions();

                match &mut self.active_tool {
                    ActiveTool::None => {}
                    ActiveTool::Crop(crop) => {
                        ui.label(RichText::new("Recortar foto").size(20.0).strong());
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Arrastrá las esquinas amarillas sobre la imagen para elegir qué conservar. Hacé doble clic sobre la foto o presioná «Aplicar recorte».",
                            )
                            .size(14.5)
                            .color(Color32::from_rgb(205, 212, 224)),
                        );
                        ui.add_space(14.0);

                        let (_, _, pw, ph) = crop.as_pixels(img_w, img_h);
                        egui::Frame::NONE
                            .fill(Color32::from_rgb(33, 36, 43))
                            .corner_radius(6.0)
                            .inner_margin(10.0)
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!("Recorte: {pw} × {ph} px"))
                                        .size(16.0)
                                        .strong()
                                        .color(Color32::from_rgb(255, 212, 95)),
                                );
                            });

                        ui.add_space(14.0);
                        ui.label(RichText::new("Proporción:").size(15.5).strong());
                        ui.add_space(6.0);

                        let presets = [
                            AspectPreset::Free,
                            AspectPreset::Square,
                            AspectPreset::Photo4x3,
                            AspectPreset::Wide16x9,
                        ];
                        for preset in presets {
                            let selected = crop.aspect == preset;
                            let btn = egui::Button::new(RichText::new(preset.label()).size(15.0))
                                .min_size(Vec2::new(240.0, 36.0))
                                .fill(if selected {
                                    ACCENT_BLUE
                                } else {
                                    Color32::from_rgb(56, 60, 70)
                                });
                            if ui.add(btn).clicked() {
                                crop.apply_aspect_preset(preset, img_w, img_h);
                            }
                            ui.add_space(4.0);
                        }

                        ui.add_space(8.0);
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Seleccionar todo").size(15.0))
                                    .min_size(Vec2::new(240.0, 36.0)),
                            )
                            .clicked()
                        {
                            crop.x = 0.0;
                            crop.y = 0.0;
                            crop.w = img_w as f32;
                            crop.h = img_h as f32;
                            crop.aspect = AspectPreset::Free;
                        }

                        ui.add_space(20.0);
                        ui.separator();
                        ui.add_space(12.0);

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Aplicar recorte")
                                        .size(17.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(GREEN_CONFIRM)
                                .min_size(Vec2::new(240.0, 46.0)),
                            )
                            .clicked()
                        {
                            action_apply_crop = true;
                        }

                        ui.add_space(8.0);
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Cancelar").size(16.0))
                                    .min_size(Vec2::new(240.0, 40.0)),
                            )
                            .clicked()
                        {
                            action_cancel = true;
                        }
                    }

                    ActiveTool::Resize(state) => {
                        ui.label(RichText::new("Cambiar tamaño").size(20.0).strong());
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "Tamaño actual: {} × {} px",
                                state.orig_w, state.orig_h
                            ))
                            .size(15.0)
                            .color(Color32::from_rgb(195, 205, 220)),
                        );
                        ui.add_space(14.0);

                        ui.checkbox(
                            &mut state.lock_aspect,
                            RichText::new("Mantener proporción").size(16.0),
                        );
                        ui.add_space(12.0);

                        // Width input
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Ancho (px):").size(16.0));
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut state.width_text)
                                    .desired_width(110.0)
                                    .font(egui::FontId::proportional(17.0)),
                            );
                            if resp.changed() {
                                state.width_text.retain(|c| c.is_ascii_digit());
                                if let Ok(w) = state.width_text.parse::<u32>() {
                                    if w > 0 {
                                        state.set_from_width(w);
                                    }
                                }
                            }
                        });

                        ui.add_space(8.0);

                        // Height input
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Alto (px):    ").size(16.0));
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut state.height_text)
                                    .desired_width(110.0)
                                    .font(egui::FontId::proportional(17.0)),
                            );
                            if resp.changed() {
                                state.height_text.retain(|c| c.is_ascii_digit());
                                if let Ok(h) = state.height_text.parse::<u32>() {
                                    if h > 0 {
                                        state.set_from_height(h);
                                    }
                                }
                            }
                        });

                        ui.add_space(16.0);
                        ui.label(RichText::new("Atajos rápidos:").size(15.5).strong());
                        ui.add_space(6.0);

                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("50%").size(15.5))
                                        .min_size(Vec2::new(115.0, 38.0)),
                                )
                                .clicked()
                            {
                                state.set_scale_percent(50.0);
                            }
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("75%").size(15.5))
                                        .min_size(Vec2::new(115.0, 38.0)),
                                )
                                .clicked()
                            {
                                state.set_scale_percent(75.0);
                            }
                        });
                        ui.add_space(6.0);

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Para WhatsApp / Mail (1280 px)").size(14.5),
                                )
                                .min_size(Vec2::new(238.0, 38.0)),
                            )
                            .clicked()
                        {
                            state.set_max_side(1280);
                        }
                        ui.add_space(6.0);

                        if ui
                            .add(
                                egui::Button::new(RichText::new("Full HD (1920 px)").size(14.5))
                                    .min_size(Vec2::new(238.0, 38.0)),
                            )
                            .clicked()
                        {
                            state.set_max_side(1920);
                        }
                        ui.add_space(6.0);

                        if ui
                            .add(
                                egui::Button::new(RichText::new("Volver al original").size(14.5))
                                    .min_size(Vec2::new(238.0, 36.0)),
                            )
                            .clicked()
                        {
                            state.width_text = state.orig_w.to_string();
                            state.height_text = state.orig_h.to_string();
                        }

                        ui.add_space(18.0);
                        ui.separator();
                        ui.add_space(12.0);

                        let parsed = state.parsed_dimensions();
                        if let Some((nw, nh)) = parsed {
                            ui.label(
                                RichText::new(format!("Nuevo tamaño: {nw} × {nh} px"))
                                    .size(15.5)
                                    .color(Color32::from_rgb(155, 225, 175)),
                            );
                        } else {
                            ui.label(
                                RichText::new("Ingresá valores válidos (entre 1 y 16384)")
                                    .size(14.0)
                                    .color(Color32::from_rgb(255, 130, 120)),
                            );
                        }

                        ui.add_space(10.0);

                        let apply_btn = egui::Button::new(
                            RichText::new("Aplicar tamaño")
                                .size(17.0)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(GREEN_CONFIRM)
                        .min_size(Vec2::new(240.0, 46.0));

                        if ui.add_enabled(parsed.is_some(), apply_btn).clicked() {
                            action_apply_resize = parsed;
                        }

                        ui.add_space(8.0);
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Cancelar").size(16.0))
                                    .min_size(Vec2::new(240.0, 40.0)),
                            )
                            .clicked()
                        {
                            action_cancel = true;
                        }
                    }

                    ActiveTool::BrightnessContrast(bc) => {
                        ui.label(RichText::new("Brillo y Contraste").size(20.0).strong());
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Mové los controles o usá los botones - y +.")
                                .size(14.5)
                                .color(Color32::from_rgb(200, 208, 220)),
                        );
                        ui.add_space(18.0);

                        // Brightness control
                        ui.label(
                            RichText::new(format!("Brillo: {:+}", bc.brightness))
                                .size(17.0)
                                .strong(),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(" - ").size(18.0).strong())
                                        .min_size(Vec2::new(36.0, 34.0)),
                                )
                                .clicked()
                            {
                                bc.brightness = (bc.brightness - 5).max(-100);
                            }
                            ui.spacing_mut().slider_width = 152.0;
                            ui.add(
                                egui::Slider::new(&mut bc.brightness, -100..=100)
                                    .show_value(false),
                            );
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(" + ").size(18.0).strong())
                                        .min_size(Vec2::new(36.0, 34.0)),
                                )
                                .clicked()
                            {
                                bc.brightness = (bc.brightness + 5).min(100);
                            }
                        });

                        ui.add_space(18.0);

                        // Contrast control
                        ui.label(
                            RichText::new(format!("Contraste: {:+}", bc.contrast))
                                .size(17.0)
                                .strong(),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(" - ").size(18.0).strong())
                                        .min_size(Vec2::new(36.0, 34.0)),
                                )
                                .clicked()
                            {
                                bc.contrast = (bc.contrast - 5).max(-100);
                            }
                            ui.spacing_mut().slider_width = 152.0;
                            ui.add(
                                egui::Slider::new(&mut bc.contrast, -100..=100).show_value(false),
                            );
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(" + ").size(18.0).strong())
                                        .min_size(Vec2::new(36.0, 34.0)),
                                )
                                .clicked()
                            {
                                bc.contrast = (bc.contrast + 5).min(100);
                            }
                        });

                        ui.add_space(18.0);

                        // Hold-to-compare original button (super helpful for 80-year-old user!)
                        let compare_btn = egui::Button::new(
                            RichText::new("Mantener para ver original").size(15.0),
                        )
                        .min_size(Vec2::new(240.0, 40.0));
                        let compare_resp = ui.add(compare_btn);
                        let is_comparing = compare_resp.is_pointer_button_down_on();

                        // Refresh live preview whenever slider values or compare toggle changed
                        let changed = bc.brightness != bc.last_applied_b
                            || bc.contrast != bc.last_applied_c
                            || is_comparing != bc.comparing_original;
                        if changed {
                            bc.last_applied_b = bc.brightness;
                            bc.last_applied_c = bc.contrast;
                            bc.comparing_original = is_comparing;

                            if is_comparing || (bc.brightness == 0 && bc.contrast == 0) {
                                self.tabs[tab_idx].clear_preview();
                            } else {
                                let preview = image_ops::adjust_brightness_contrast(
                                    &self.tabs[tab_idx].image,
                                    bc.brightness,
                                    bc.contrast,
                                );
                                self.tabs[tab_idx].set_preview(Some(preview));
                            }
                        }

                        ui.add_space(8.0);
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Reiniciar a 0").size(15.0))
                                    .min_size(Vec2::new(240.0, 36.0)),
                            )
                            .clicked()
                        {
                            bc.brightness = 0;
                            bc.contrast = 0;
                        }

                        ui.add_space(18.0);
                        ui.separator();
                        ui.add_space(12.0);

                        let has_change = bc.brightness != 0 || bc.contrast != 0;
                        let apply_btn = egui::Button::new(
                            RichText::new("Aplicar ajuste")
                                .size(17.0)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(GREEN_CONFIRM)
                        .min_size(Vec2::new(240.0, 46.0));

                        if ui.add_enabled(has_change, apply_btn).clicked() {
                            action_apply_bc = Some((bc.brightness, bc.contrast));
                        }

                        ui.add_space(8.0);
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Cancelar").size(16.0))
                                    .min_size(Vec2::new(240.0, 40.0)),
                            )
                            .clicked()
                        {
                            action_cancel = true;
                        }
                    }

                    ActiveTool::Rotate => {
                        ui.label(RichText::new("Rotar foto").size(20.0).strong());
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Tocá un botón para girar la foto. Si te pasás, podés girar hacia el otro lado o usar Deshacer arriba.",
                            )
                            .size(14.5)
                            .color(Color32::from_rgb(205, 212, 224)),
                        );
                        ui.add_space(18.0);

                        if panel_icon_button(ui, Icon::RotateRight, "90° a la derecha")
                            .on_hover_text("Girar un cuarto de vuelta en sentido horario")
                            .clicked()
                        {
                            action_rotate_cw = Some(90);
                        }

                        ui.add_space(10.0);

                        if panel_icon_button(ui, Icon::RotateLeft, "90° a la izquierda")
                            .on_hover_text("Girar un cuarto de vuelta en sentido antihorario")
                            .clicked()
                        {
                            action_rotate_cw = Some(270);
                        }

                        ui.add_space(10.0);

                        if panel_icon_button(ui, Icon::Rotate180, "180° (Dar vuelta)")
                            .on_hover_text("Dar vuelta la foto completamente (cabeza abajo)")
                            .clicked()
                        {
                            action_rotate_cw = Some(180);
                        }

                        ui.add_space(22.0);
                        ui.separator();
                        ui.add_space(12.0);

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Listo")
                                        .size(17.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(GREEN_CONFIRM)
                                .min_size(Vec2::new(240.0, 44.0)),
                            )
                            .clicked()
                        {
                            action_cancel = true;
                        }
                    }

                    ActiveTool::RemoveBg(state) => {
                        ui.label(RichText::new("Quitar fondo").size(20.0).strong());
                        ui.add_space(6.0);

                        // Poll background AI thread
                        if let Some(rx) = &state.pending {
                            match rx.try_recv() {
                                Ok(Ok(mask)) => {
                                    state.mask = Some(mask);
                                    state.pending = None;
                                    state.preview_dirty = true;
                                }
                                Ok(Err(err)) => {
                                    state.error = Some(err);
                                    state.pending = None;
                                }
                                Err(mpsc::TryRecvError::Empty) => {
                                    ctx.request_repaint_after(Duration::from_millis(80));
                                }
                                Err(mpsc::TryRecvError::Disconnected) => {
                                    state.error = Some("Se interrumpió el análisis de IA.".to_string());
                                    state.pending = None;
                                }
                            }
                        }

                        if state.pending.is_some() {
                            ui.add_space(16.0);
                            egui::Frame::NONE
                                .fill(Color32::from_rgb(33, 37, 46))
                                .corner_radius(8.0)
                                .inner_margin(16.0)
                                .show(ui, |ui| {
                                    ui.vertical_centered(|ui| {
                                        ui.add(egui::Spinner::new().size(38.0).color(ACCENT_BLUE));
                                        ui.add_space(12.0);
                                        ui.label(
                                            RichText::new("Buscando el objeto principal...")
                                                .size(16.5)
                                                .strong(),
                                        );
                                        ui.add_space(6.0);
                                        let secs = state.started_at.elapsed().as_secs();
                                        ui.label(
                                            RichText::new(format!(
                                                "Esperá unos segundos ({secs} s)."
                                            ))
                                            .size(14.5)
                                            .color(Color32::from_rgb(185, 195, 212)),
                                        );
                                    });
                                });

                            ui.add_space(18.0);
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("Cancelar").size(16.0))
                                        .min_size(Vec2::new(240.0, 42.0)),
                                )
                                .clicked()
                            {
                                action_cancel = true;
                            }
                        } else if let Some(err) = &state.error {
                            ui.add_space(8.0);
                            egui::Frame::NONE
                                .fill(Color32::from_rgb(76, 36, 38))
                                .corner_radius(8.0)
                                .inner_margin(12.0)
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(err)
                                            .size(14.5)
                                            .color(Color32::from_rgb(255, 215, 215)),
                                    );
                                });
                            ui.add_space(16.0);
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("Cerrar").size(16.0))
                                        .min_size(Vec2::new(240.0, 42.0)),
                                )
                                .clicked()
                            {
                                action_cancel = true;
                            }
                        } else if let Some(mask) = &state.mask {
                            ui.label(
                                RichText::new("Elegí el fondo y ajustá el borde si hace falta.")
                                    .size(14.5)
                                    .color(Color32::from_rgb(200, 208, 220)),
                            );
                            ui.add_space(14.0);

                            ui.label(RichText::new("Fondo nuevo:").size(15.5).strong());
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                let white_sel = state.mode == BgMode::White;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Fondo blanco")
                                                .size(15.0)
                                                .color(Color32::WHITE),
                                        )
                                        .fill(if white_sel {
                                            ACCENT_BLUE
                                        } else {
                                            Color32::from_rgb(56, 61, 72)
                                        })
                                        .min_size(Vec2::new(118.0, 40.0)),
                                    )
                                    .clicked()
                                    && !white_sel
                                {
                                    state.mode = BgMode::White;
                                    state.preview_dirty = true;
                                }

                                let trans_sel = state.mode == BgMode::Transparent;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Transparente")
                                                .size(15.0)
                                                .color(Color32::WHITE),
                                        )
                                        .fill(if trans_sel {
                                            ACCENT_BLUE
                                        } else {
                                            Color32::from_rgb(56, 61, 72)
                                        })
                                        .min_size(Vec2::new(118.0, 40.0)),
                                    )
                                    .clicked()
                                    && !trans_sel
                                {
                                    state.mode = BgMode::Transparent;
                                    state.preview_dirty = true;
                                }
                            });

                            ui.add_space(16.0);
                            ui.label(
                                RichText::new(format!("Limpieza de borde: {:+}", state.edge_shift))
                                    .size(15.5)
                                    .strong(),
                            );
                            ui.add_space(6.0);
                            let prev_edge = state.edge_shift;
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new(" - ").size(18.0).strong())
                                            .min_size(Vec2::new(36.0, 34.0)),
                                    )
                                    .clicked()
                                {
                                    state.edge_shift = (state.edge_shift - 5).max(-50);
                                }
                                ui.spacing_mut().slider_width = 152.0;
                                ui.add(
                                    egui::Slider::new(&mut state.edge_shift, -50..=50)
                                        .show_value(false),
                                );
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new(" + ").size(18.0).strong())
                                            .min_size(Vec2::new(36.0, 34.0)),
                                    )
                                    .clicked()
                                {
                                    state.edge_shift = (state.edge_shift + 5).min(50);
                                }
                            });
                            if state.edge_shift != prev_edge {
                                state.preview_dirty = true;
                            }

                            ui.add_space(14.0);
                            let prev_crop = state.auto_crop;
                            ui.checkbox(
                                &mut state.auto_crop,
                                RichText::new("Recortar y centrar objeto").size(15.5),
                            );
                            if state.auto_crop != prev_crop {
                                state.preview_dirty = true;
                            }

                            ui.add_space(14.0);
                            let compare_resp = ui.add(
                                egui::Button::new(
                                    RichText::new("Mantener para ver original").size(15.0),
                                )
                                .min_size(Vec2::new(240.0, 40.0)),
                            );
                            let is_comparing = compare_resp.is_pointer_button_down_on();
                            if is_comparing != state.comparing_original {
                                state.comparing_original = is_comparing;
                                state.preview_dirty = true;
                            }

                            if state.preview_dirty {
                                state.preview_dirty = false;
                                if state.comparing_original {
                                    self.tabs[tab_idx].clear_preview();
                                } else {
                                    let composed = bg_remove::compose_with_mask(
                                        &self.tabs[tab_idx].image,
                                        mask,
                                        state.mode,
                                        state.edge_shift,
                                        state.auto_crop,
                                    );
                                    self.tabs[tab_idx].set_preview(Some(composed));
                                }
                            }

                            ui.add_space(18.0);
                            ui.separator();
                            ui.add_space(12.0);

                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Aplicar recorte de fondo")
                                            .size(16.5)
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(GREEN_CONFIRM)
                                    .min_size(Vec2::new(240.0, 46.0)),
                                )
                                .clicked()
                            {
                                action_apply_remove_bg = true;
                            }

                            ui.add_space(8.0);
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("Cancelar").size(16.0))
                                        .min_size(Vec2::new(240.0, 40.0)),
                                )
                                .clicked()
                            {
                                action_cancel = true;
                            }
                        }
                    }

                    ActiveTool::Watermark(wm) => {
                        ui.label(RichText::new("Marca de agua").size(20.0).strong());
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Agregá un logo o imagen PNG sobre la foto. PapaShop recuerda el último logo elegido.",
                            )
                            .size(14.5)
                            .color(Color32::from_rgb(200, 208, 220)),
                        );
                        ui.add_space(12.0);

                        let pick_label = if wm.image.is_some() {
                            "Cambiar imagen PNG..."
                        } else {
                            "Elegir imagen PNG..."
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(pick_label)
                                        .size(16.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(ACCENT_BLUE)
                                .min_size(Vec2::new(240.0, 44.0)),
                            )
                            .clicked()
                        {
                            let mut dlg = rfd::FileDialog::new()
                                .set_title("Elegir imagen de marca de agua (PNG)")
                                .add_filter("Imagen PNG (*.png)", &["png"])
                                .add_filter(
                                    "Todas las imágenes (PNG, WEBP, JPG, BMP)",
                                    &["png", "webp", "jpg", "jpeg", "bmp"],
                                );
                            if let Some(parent) = wm.path.as_ref().and_then(|p| p.parent()) {
                                dlg = dlg.set_directory(parent);
                            }
                            if let Some(chosen) = dlg.pick_file() {
                                match image_ops::load_image(&chosen) {
                                    Ok((img, _)) => {
                                        wm.path = Some(chosen);
                                        wm.image = Some(img);
                                        wm.preview_dirty = true;
                                        wm.save_prefs();
                                    }
                                    Err(e) => {
                                        self.error_message = Some(e);
                                    }
                                }
                            }
                        }

                        if let Some(p) = &wm.path {
                            let fname = p
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("logo.png");
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format!("Logo: {fname}"))
                                    .size(14.5)
                                    .color(Color32::from_rgb(160, 222, 180)),
                            );
                        }

                        ui.add_space(14.0);
                        ui.label(RichText::new("Ubicación:").size(15.5).strong());
                        ui.add_space(6.0);

                        let prev_pos = wm.position;
                        let pos_btn = |ui: &mut egui::Ui,
                                       current: &mut WatermarkPosition,
                                       target: WatermarkPosition,
                                       label: &str,
                                       width: f32| {
                            let sel = *current == target;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(label).size(14.5).color(Color32::WHITE),
                                    )
                                    .fill(if sel {
                                        ACCENT_BLUE
                                    } else {
                                        Color32::from_rgb(56, 61, 72)
                                    })
                                    .min_size(Vec2::new(width, 38.0)),
                                )
                                .clicked()
                            {
                                *current = target;
                            }
                        };

                        ui.horizontal(|ui| {
                            pos_btn(ui, &mut wm.position, WatermarkPosition::TopLeft, "Arriba izq.", 116.0);
                            pos_btn(ui, &mut wm.position, WatermarkPosition::TopRight, "Arriba der.", 116.0);
                        });
                        ui.add_space(4.0);
                        pos_btn(ui, &mut wm.position, WatermarkPosition::Center, "Centro", 240.0);
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            pos_btn(ui, &mut wm.position, WatermarkPosition::BottomLeft, "Abajo izq.", 116.0);
                            pos_btn(ui, &mut wm.position, WatermarkPosition::BottomRight, "Abajo der.", 116.0);
                        });
                        if wm.position != prev_pos {
                            wm.preview_dirty = true;
                        }

                        ui.add_space(14.0);
                        ui.label(
                            RichText::new(format!("Opacidad: {}%", wm.opacity_pct))
                                .size(15.5)
                                .strong(),
                        );
                        ui.add_space(4.0);
                        let prev_op = wm.opacity_pct;
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(" - ").size(18.0).strong())
                                        .min_size(Vec2::new(36.0, 34.0)),
                                )
                                .clicked()
                            {
                                wm.opacity_pct = wm.opacity_pct.saturating_sub(5).max(10);
                            }
                            ui.spacing_mut().slider_width = 152.0;
                            ui.add(
                                egui::Slider::new(&mut wm.opacity_pct, 10..=100).show_value(false),
                            );
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(" + ").size(18.0).strong())
                                        .min_size(Vec2::new(36.0, 34.0)),
                                )
                                .clicked()
                            {
                                wm.opacity_pct = (wm.opacity_pct + 5).min(100);
                            }
                        });
                        if wm.opacity_pct != prev_op {
                            wm.preview_dirty = true;
                        }

                        ui.add_space(12.0);
                        ui.label(
                            RichText::new(format!("Tamaño: {}%", wm.size_pct))
                                .size(15.5)
                                .strong(),
                        );
                        ui.add_space(4.0);
                        let prev_sz = wm.size_pct;
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(" - ").size(18.0).strong())
                                        .min_size(Vec2::new(36.0, 34.0)),
                                )
                                .clicked()
                            {
                                wm.size_pct = wm.size_pct.saturating_sub(3).max(5);
                            }
                            ui.spacing_mut().slider_width = 152.0;
                            ui.add(egui::Slider::new(&mut wm.size_pct, 5..=80).show_value(false));
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(" + ").size(18.0).strong())
                                        .min_size(Vec2::new(36.0, 34.0)),
                                )
                                .clicked()
                            {
                                wm.size_pct = (wm.size_pct + 3).min(80);
                            }
                        });
                        if wm.size_pct != prev_sz {
                            wm.preview_dirty = true;
                        }

                        ui.add_space(14.0);
                        let compare_resp = ui.add_enabled(
                            wm.image.is_some(),
                            egui::Button::new(
                                RichText::new("Mantener para ver original").size(15.0),
                            )
                            .min_size(Vec2::new(240.0, 38.0)),
                        );
                        let is_comparing = compare_resp.is_pointer_button_down_on();
                        if is_comparing != wm.comparing_original {
                            wm.comparing_original = is_comparing;
                            wm.preview_dirty = true;
                        }

                        if wm.preview_dirty {
                            wm.preview_dirty = false;
                            if wm.comparing_original {
                                self.tabs[tab_idx].clear_preview();
                            } else if let Some(mark_img) = &wm.image {
                                let preview = image_ops::apply_watermark(
                                    &self.tabs[tab_idx].image,
                                    mark_img,
                                    wm.position,
                                    wm.size_pct,
                                    wm.opacity_pct,
                                );
                                self.tabs[tab_idx].set_preview(Some(preview));
                            }
                        }

                        ui.add_space(16.0);
                        ui.separator();
                        ui.add_space(12.0);

                        let apply_btn = egui::Button::new(
                            RichText::new("Aplicar marca de agua")
                                .size(16.5)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(GREEN_CONFIRM)
                        .min_size(Vec2::new(240.0, 46.0));
                        if ui.add_enabled(wm.image.is_some(), apply_btn).clicked() {
                            action_apply_watermark = true;
                        }

                        ui.add_space(8.0);
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Cancelar").size(16.0))
                                    .min_size(Vec2::new(240.0, 40.0)),
                            )
                            .clicked()
                        {
                            action_cancel = true;
                        }
                    }
                }
                    });
            });

        if action_apply_crop {
            self.apply_crop();
        } else if let Some(deg) = action_rotate_cw {
            self.apply_rotation(deg);
        } else if action_apply_remove_bg {
            if let ActiveTool::RemoveBg(state) = &self.active_tool {
                if let Some(mask) = &state.mask {
                    let mode = state.mode;
                    let edge = state.edge_shift;
                    let auto_crop = state.auto_crop;
                    if let Some(doc) = self.tabs.get_mut(tab_idx) {
                        let result = bg_remove::compose_with_mask(
                            &doc.image, mask, mode, edge, auto_crop,
                        );
                        doc.apply_edit(result);
                        if auto_crop {
                            doc.needs_fit = true;
                        }
                        self.show_toast(match mode {
                            BgMode::White => "Fondo quitado y reemplazado por blanco",
                            BgMode::Transparent => "Fondo quitado (transparente)",
                        });
                    }
                }
            }
            self.active_tool = ActiveTool::None;
        } else if action_apply_watermark {
            if let ActiveTool::Watermark(wm) = &self.active_tool {
                if let Some(mark_img) = &wm.image {
                    wm.save_prefs();
                    let pos = wm.position;
                    let sz = wm.size_pct;
                    let op = wm.opacity_pct;
                    if let Some(doc) = self.tabs.get_mut(tab_idx) {
                        let result =
                            image_ops::apply_watermark(&doc.image, mark_img, pos, sz, op);
                        doc.apply_edit(result);
                        self.show_toast("Marca de agua aplicada");
                    }
                }
            }
            self.active_tool = ActiveTool::None;
        } else if let Some((nw, nh)) = action_apply_resize {
            if let Some(doc) = self.tabs.get_mut(tab_idx) {
                let resized = image_ops::resize_image(&doc.image, nw, nh);
                doc.apply_edit(resized);
                doc.needs_fit = true;
                self.show_toast(format!("Tamaño cambiado a {nw} × {nh} px"));
            }
            self.active_tool = ActiveTool::None;
        } else if let Some((b, c)) = action_apply_bc {
            if let Some(doc) = self.tabs.get_mut(tab_idx) {
                let adjusted = image_ops::adjust_brightness_contrast(&doc.image, b, c);
                doc.apply_edit(adjusted);
                self.show_toast("Brillo y contraste aplicados");
            }
            self.active_tool = ActiveTool::None;
        } else if action_cancel {
            self.cancel_active_tool();
        }
    }

    fn show_bottom_status_bar(&mut self, ctx: &egui::Context) {
        let is_crop = matches!(self.active_tool, ActiveTool::Crop(_));

        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(40.0)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(35, 38, 44))
                    .inner_margin(Margin::symmetric(14, 6))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(55, 59, 68))),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if let Some(idx) = self.active_tab {
                        if let Some(doc) = self.tabs.get_mut(idx) {
                            let (w, h) = doc.dimensions();
                            ui.label(
                                RichText::new(format!("{w} × {h} px"))
                                    .size(15.0)
                                    .strong()
                                    .color(Color32::from_rgb(225, 230, 238)),
                            );
                            ui.separator();
                            ui.label(
                                RichText::new(doc.format.label())
                                    .size(14.5)
                                    .color(Color32::from_rgb(165, 200, 240)),
                            );
                            if doc.has_transparency() {
                                ui.label(
                                    RichText::new("• Con transparencia")
                                        .size(14.0)
                                        .color(Color32::from_rgb(165, 225, 180)),
                                );
                            }

                            ui.add_space(16.0);
                            let hint = if is_crop {
                                "Rueda: Zoom  ·  Espacio + arrastrar: Mover foto"
                            } else {
                                "Rueda del mouse: Zoom  ·  Arrastrar: Mover foto"
                            };
                            ui.label(
                                RichText::new(hint)
                                    .size(14.0)
                                    .color(Color32::from_rgb(160, 168, 182)),
                            );

                            // Zoom rescue controls on the right
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;

                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new("Ajustar").size(14.5))
                                                .min_size(Vec2::new(76.0, 28.0)),
                                        )
                                        .on_hover_text("Centrar y ajustar toda la foto en pantalla")
                                        .clicked()
                                    {
                                        doc.needs_fit = true;
                                    }

                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new(" + ").size(16.0).strong())
                                                .min_size(Vec2::new(32.0, 28.0)),
                                        )
                                        .on_hover_text("Acercar")
                                        .clicked()
                                    {
                                        let next = doc.zoom * 1.25;
                                        doc.set_zoom_centered(next);
                                    }

                                    let zoom_pct = (doc.zoom * 100.0).round() as i32;
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(format!("{zoom_pct}%")).size(14.5),
                                            )
                                            .min_size(Vec2::new(62.0, 28.0)),
                                        )
                                        .on_hover_text("Ver al tamaño real (100%)")
                                        .clicked()
                                    {
                                        doc.set_zoom_centered(1.0);
                                        doc.pan = Vec2::ZERO;
                                    }

                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new(" - ").size(16.0).strong())
                                                .min_size(Vec2::new(32.0, 28.0)),
                                        )
                                        .on_hover_text("Alejar")
                                        .clicked()
                                    {
                                        let next = doc.zoom / 1.25;
                                        doc.set_zoom_centered(next);
                                    }
                                },
                            );
                        }
                    } else {
                        ui.label(
                            RichText::new("PapaShop — Listo para abrir una foto")
                                .size(14.5)
                                .color(Color32::from_rgb(165, 172, 185)),
                        );
                    }
                });
            });
    }

    fn show_central_workspace(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(30, 32, 36)))
            .show(ctx, |ui| {
                if let Some(idx) = self.active_tab {
                    let mut crop_opt = match &self.active_tool {
                        ActiveTool::Crop(c) => Some(c.clone()),
                        _ => None,
                    };

                    let mut apply_crop_now = false;
                    if let Some(doc) = self.tabs.get_mut(idx) {
                        apply_crop_now = self.canvas.show(ui, doc, &mut crop_opt);
                    }

                    if let (ActiveTool::Crop(c_dst), Some(c_src)) = (&mut self.active_tool, crop_opt) {
                        *c_dst = c_src;
                    }

                    if apply_crop_now {
                        self.apply_crop();
                    }
                } else {
                    // Calm, welcoming empty screen
                    ui.centered_and_justified(|ui| {
                        egui::Frame::NONE
                            .fill(Color32::from_rgb(40, 44, 52))
                            .corner_radius(14.0)
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(66, 72, 86)))
                            .inner_margin(Margin::symmetric(44, 38))
                            .show(ui, |ui| {
                                ui.set_max_width(460.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new("PapaShop")
                                            .size(34.0)
                                            .strong()
                                            .color(Color32::WHITE),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("Editor simple de fotos")
                                            .size(18.0)
                                            .color(Color32::from_rgb(180, 190, 206)),
                                    );
                                    ui.add_space(26.0);

                                    let open_btn = egui::Button::new(
                                        RichText::new("Abrir una foto")
                                            .size(20.0)
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(ACCENT_BLUE)
                                    .corner_radius(8.0)
                                    .min_size(Vec2::new(260.0, 56.0));

                                    if ui.add(open_btn).clicked() {
                                        self.open_files_dialog();
                                    }

                                    ui.add_space(20.0);
                                    ui.label(
                                        RichText::new(
                                            "También podés arrastrar fotos desde una carpeta\ny soltarlas aquí.\n\nFormatos: JPG, PNG, WEBP y BMP.",
                                        )
                                        .size(15.0)
                                        .color(Color32::from_rgb(165, 175, 192)),
                                    );
                                });
                            });
                    });
                }
            });
    }

    fn show_toast_overlay(&mut self, ctx: &egui::Context) {
        let Some(toast) = &self.toast else {
            return;
        };
        if toast.created.elapsed() >= toast.duration {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(200));

        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("papashop_toast"))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -56.0))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_max_width((screen.width() - 80.0).max(200.0));
                egui::Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(24, 30, 38, 240))
                    .corner_radius(8.0)
                    .stroke(Stroke::new(1.5_f32, ACCENT_BLUE))
                    .inner_margin(Margin::symmetric(18, 10))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(&toast.text)
                                .size(16.0)
                                .strong()
                                .color(Color32::WHITE),
                        );
                    });
            });
    }

    fn handle_file_drops(&mut self, ctx: &egui::Context) {
        let (hovering, dropped) = ctx.input(|i| {
            let hovering = !i.raw.hovered_files.is_empty();
            let dropped: Vec<PathBuf> = i
                .raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect();
            (hovering, dropped)
        });

        if hovering {
            let screen = ctx.screen_rect();
            egui::Area::new(egui::Id::new("drop_overlay"))
                .order(egui::Order::Foreground)
                .fixed_pos(screen.min)
                .interactable(false)
                .show(ctx, |ui| {
                    let painter = ui.painter();
                    painter.rect_filled(
                        screen,
                        0.0,
                        Color32::from_rgba_unmultiplied(20, 60, 120, 140),
                    );
                    painter.rect_stroke(
                        screen.shrink(16.0),
                        12.0,
                        Stroke::new(4.0_f32, Color32::WHITE),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        screen.center(),
                        egui::Align2::CENTER_CENTER,
                        "Soltá la foto aquí para abrirla",
                        egui::FontId::proportional(28.0),
                        Color32::WHITE,
                    );
                });
        }

        for path in dropped {
            self.open_path(path);
        }
    }

    fn show_modals(&mut self, ctx: &egui::Context) {
        // 1. JPG Quality Dialog
        if let Some(mut dialog) = self.jpg_dialog.take() {
            let outcome = if let Some(doc) = self.tabs.get(dialog.tab_index) {
                dialog.show(ctx, &doc.image)
            } else {
                JpgDialogOutcome::Cancel
            };

            match outcome {
                JpgDialogOutcome::Open => {
                    self.jpg_dialog = Some(dialog);
                }
                JpgDialogOutcome::Cancel => {
                    self.pending_save_all_exit = false;
                }
                JpgDialogOutcome::Confirm {
                    tab_index,
                    path,
                    quality,
                    after_save,
                } => {
                    if let Some(doc) = self.tabs.get(tab_index) {
                        match image_ops::save_image(&doc.image, &path, SaveFormat::Jpeg, quality) {
                            Ok(()) => {
                                let name = path
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("imagen.jpg")
                                    .to_string();
                                if let Some(doc_mut) = self.tabs.get_mut(tab_index) {
                                    doc_mut.mark_saved(path, SaveFormat::Jpeg, quality);
                                }
                                self.show_toast(format!(
                                    "Guardado como JPG ({quality}%): {name}"
                                ));
                                self.finish_after_save(after_save);
                            }
                            Err(e) => {
                                self.pending_save_all_exit = false;
                                self.error_message = Some(e);
                            }
                        }
                    }
                }
            }
        }

        // 2. Unsaved Changes Confirmation Dialog
        if let Some(prompt) = self.unsaved_prompt.clone() {
            match prompt.show(ctx) {
                UnsavedOutcome::Open => {}
                UnsavedOutcome::Cancel => {
                    self.unsaved_prompt = None;
                }
                UnsavedOutcome::Discard => {
                    self.unsaved_prompt = None;
                    match prompt {
                        UnsavedPrompt::CloseTab { tab_index, .. } => {
                            self.close_tab_immediately(tab_index);
                        }
                        UnsavedPrompt::CloseApp { .. } => {
                            self.allow_close = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                }
                UnsavedOutcome::Save => {
                    self.unsaved_prompt = None;
                    match prompt {
                        UnsavedPrompt::CloseTab { tab_index, .. } => {
                            self.save_tab_direct(tab_index, AfterSaveAction::CloseTab(tab_index));
                        }
                        UnsavedPrompt::CloseApp { .. } => {
                            self.pending_save_all_exit = true;
                        }
                    }
                }
            }
        }

        // 3. Error Modal
        if let Some(msg) = self.error_message.clone() {
            if show_error_dialog(ctx, &msg) {
                self.error_message = None;
            }
        }
    }
}

impl eframe::App for PapaShopApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Keep dark theme locked even if Windows system theme changes at runtime
        if ctx.theme() != egui::Theme::Dark {
            ctx.set_theme(egui::Theme::Dark);
        }

        // Intercept OS window close button (X) if any tab has unsaved changes
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            let has_dirty = self.tabs.iter().any(|t| t.modified);
            if has_dirty {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                if self.unsaved_prompt.is_none() && self.jpg_dialog.is_none() {
                    self.request_exit(ctx);
                }
            }
        }

        self.process_save_all_and_exit(ctx);
        self.handle_shortcuts(ctx);

        self.show_top_bar(ctx);
        self.show_tab_bar(ctx);
        self.show_bottom_status_bar(ctx);
        self.show_left_toolbar(ctx);
        self.show_tool_options_panel(ctx);
        self.show_central_workspace(ctx);
        self.show_toast_overlay(ctx);
        self.handle_file_drops(ctx);
        self.show_modals(ctx);
    }
}

/// Top bar button with crisp vector icon + clear text label.
fn top_action_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    custom_fill: Option<Color32>,
) -> egui::Response {
    let text_galley = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(16.0),
        Color32::WHITE,
    );
    let desired_size = Vec2::new(text_galley.size().x + 48.0, 42.0);
    let (rect, response) = ui.allocate_exact_size(
        desired_size,
        if enabled { Sense::click() } else { Sense::hover() },
    );

    if ui.is_rect_visible(rect) {
        let base_fill = custom_fill.unwrap_or(Color32::from_rgb(54, 58, 68));
        let fill = if !enabled {
            Color32::from_rgb(42, 45, 52)
        } else if response.is_pointer_button_down_on() {
            base_fill.gamma_multiply(0.82)
        } else if response.hovered() {
            if custom_fill.is_some() {
                Color32::from_rgb(172, 58, 62)
            } else {
                Color32::from_rgb(70, 76, 90)
            }
        } else {
            base_fill
        };

        let fg = if enabled {
            Color32::WHITE
        } else {
            Color32::from_rgb(112, 118, 128)
        };

        ui.painter().rect_filled(rect, 7.0, fill);
        ui.painter().rect_stroke(
            rect,
            7.0,
            Stroke::new(
                1.0_f32,
                if enabled && response.hovered() {
                    Color32::from_rgb(130, 145, 170)
                } else {
                    Color32::from_rgb(72, 77, 88)
                },
            ),
            egui::StrokeKind::Inside,
        );

        let icon_rect = egui::Rect::from_center_size(
            egui::Pos2::new(rect.left() + 21.0, rect.center().y),
            Vec2::splat(22.0),
        );
        draw_icon(ui.painter(), icon_rect, icon, fg);

        let text_pos = egui::Pos2::new(
            rect.left() + 37.0,
            rect.center().y - text_galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, text_galley, fg);
    }

    response
}

/// Vertical left-toolbar button with large crisp vector glyph on top + clear Spanish text below.
fn vertical_tool_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    active: bool,
    enabled: bool,
) -> egui::Response {
    let desired_size = Vec2::new(84.0, 82.0);
    let (rect, response) = ui.allocate_exact_size(
        desired_size,
        if enabled { Sense::click() } else { Sense::hover() },
    );

    if ui.is_rect_visible(rect) {
        let fill = if !enabled {
            Color32::from_rgb(42, 45, 52)
        } else if active {
            ACCENT_BLUE
        } else if response.is_pointer_button_down_on() {
            Color32::from_rgb(60, 66, 78)
        } else if response.hovered() {
            Color32::from_rgb(68, 74, 88)
        } else {
            Color32::from_rgb(52, 56, 66)
        };

        let border = if active {
            Color32::from_rgb(150, 200, 255)
        } else if enabled && response.hovered() {
            Color32::from_rgb(125, 138, 160)
        } else {
            Color32::from_rgb(68, 72, 84)
        };

        let fg = if enabled {
            Color32::WHITE
        } else {
            Color32::from_rgb(108, 114, 126)
        };

        ui.painter().rect_filled(rect, 9.0, fill);
        ui.painter().rect_stroke(
            rect,
            9.0,
            Stroke::new(if active { 2.0_f32 } else { 1.0_f32 }, border),
            egui::StrokeKind::Inside,
        );

        let icon_rect = egui::Rect::from_center_size(
            egui::Pos2::new(rect.center().x, rect.top() + 26.0),
            Vec2::splat(30.0),
        );
        draw_icon(ui.painter(), icon_rect, icon, fg);

        ui.painter().text(
            egui::Pos2::new(rect.center().x, rect.bottom() - 21.0),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(13.5),
            fg,
        );
    }

    response
}

/// Large contextual panel button with crisp vector glyph on the left + clear Spanish label.
fn panel_icon_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    let desired_size = Vec2::new(240.0, 52.0);
    let (rect, response) = ui.allocate_exact_size(desired_size, Sense::click());

    if ui.is_rect_visible(rect) {
        let fill = if response.is_pointer_button_down_on() {
            Color32::from_rgb(48, 108, 185)
        } else if response.hovered() {
            Color32::from_rgb(68, 76, 92)
        } else {
            Color32::from_rgb(56, 60, 72)
        };
        let border = if response.hovered() {
            Color32::from_rgb(135, 165, 210)
        } else {
            Color32::from_rgb(76, 82, 96)
        };

        ui.painter().rect_filled(rect, 8.0, fill);
        ui.painter().rect_stroke(
            rect,
            8.0,
            Stroke::new(1.2_f32, border),
            egui::StrokeKind::Inside,
        );

        let icon_rect = egui::Rect::from_center_size(
            egui::Pos2::new(rect.left() + 30.0, rect.center().y),
            Vec2::splat(28.0),
        );
        draw_icon(ui.painter(), icon_rect, icon, Color32::WHITE);

        ui.painter().text(
            egui::Pos2::new(rect.left() + 56.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(16.5),
            Color32::WHITE,
        );
    }

    response
}

fn configure_accessible_style(ctx: &egui::Context) {
    // Force dark mode permanently regardless of Windows 11 light/dark system theme
    ctx.set_theme(egui::Theme::Dark);
    ctx.options_mut(|o| {
        o.theme_preference = egui::ThemePreference::Dark;
        o.fallback_theme = egui::Theme::Dark;
    });

    let mut style = egui::Style::default();
    let mut visuals = egui::Visuals::dark();

    visuals.dark_mode = true;
    visuals.override_text_color = Some(Color32::from_rgb(238, 242, 248));
    visuals.panel_fill = Color32::from_rgb(36, 39, 46);
    visuals.window_fill = Color32::from_rgb(42, 46, 54);
    visuals.window_stroke = Stroke::new(1.5_f32, Color32::from_rgb(86, 94, 114));
    visuals.extreme_bg_color = Color32::from_rgb(26, 29, 35);
    visuals.faint_bg_color = Color32::from_rgb(46, 50, 60);
    visuals.selection.bg_fill = ACCENT_BLUE;
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);

    // Non-interactive labels/separators
    visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(36, 39, 46);
    visuals.widgets.noninteractive.weak_bg_fill = Color32::from_rgb(42, 46, 54);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(66, 72, 86));
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(232, 236, 244));

    // Standard buttons, sliders, checkboxes (inactive)
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(56, 61, 72);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(56, 61, 72);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(82, 88, 104));
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.5_f32, Color32::from_rgb(240, 244, 250));

    // Hovered controls
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(72, 79, 94);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(72, 79, 94);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.2_f32, Color32::from_rgb(130, 150, 185));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);

    // Pressed/active controls
    visuals.widgets.active.bg_fill = ACCENT_BLUE;
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(46, 110, 190);
    visuals.widgets.active.bg_stroke = Stroke::new(1.2_f32, Color32::WHITE);
    visuals.widgets.active.fg_stroke = Stroke::new(2.0_f32, Color32::WHITE);

    // Open combo/popup widgets
    visuals.widgets.open.bg_fill = Color32::from_rgb(62, 68, 82);
    visuals.widgets.open.weak_bg_fill = Color32::from_rgb(62, 68, 82);
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT_BLUE);
    visuals.widgets.open.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);

    style.visuals = visuals;

    // Larger, comfortable base typography for an 80-year-old user
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::proportional(16.0),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::proportional(16.0),
    );
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::proportional(22.0),
    );

    style.spacing.interact_size.y = 32.0;
    style.spacing.button_padding = Vec2::new(12.0, 7.0);

    // Apply the exact same dark style to BOTH themes so Windows Light Mode can never leak in
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}
