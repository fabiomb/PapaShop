use crate::image_ops::{self, SaveFormat};
use eframe::egui;
use image::RgbaImage;
use std::path::PathBuf;

const MAX_UNDO_STEPS: usize = 20;

pub struct TabDocument {
    pub id: u64,
    pub path: Option<PathBuf>,
    pub format: SaveFormat,
    pub last_jpeg_quality: u8,
    pub image: RgbaImage,
    pub preview_image: Option<RgbaImage>,
    undo_stack: Vec<RgbaImage>,
    redo_stack: Vec<RgbaImage>,
    pub modified: bool,
    /// Incremented whenever the committed image changes.
    pub data_generation: u64,
    /// Incremented whenever the displayed pixels (image or preview) change.
    visual_generation: u64,
    /// Zoom factor: screen points per image pixel.
    pub zoom: f32,
    /// Pan offset of the image center relative to canvas center, in screen points.
    pub pan: egui::Vec2,
    /// Requests fitting the image to the viewport on the next frame.
    pub needs_fit: bool,
    /// Cached GPU texture paired with `visual_generation`.
    texture_cache: Option<(u64, egui::TextureHandle)>,
}

impl TabDocument {
    pub fn from_file(id: u64, path: PathBuf) -> Result<Self, String> {
        let (image, format) = image_ops::load_image(&path)?;
        Ok(Self {
            id,
            path: Some(path),
            format,
            last_jpeg_quality: 90,
            image,
            preview_image: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            modified: false,
            data_generation: 1,
            visual_generation: 1,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            needs_fit: true,
            texture_cache: None,
        })
    }

    #[cfg(test)]
    pub fn from_rgba(id: u64, image: RgbaImage) -> Self {
        Self {
            id,
            path: None,
            format: SaveFormat::Jpeg,
            last_jpeg_quality: 90,
            image,
            preview_image: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            modified: false,
            data_generation: 1,
            visual_generation: 1,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            needs_fit: true,
            texture_cache: None,
        }
    }

    pub fn display_name(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| "Sin título.jpg".to_string())
    }

    pub fn dimensions(&self) -> (u32, u32) {
        self.image.dimensions()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn has_transparency(&self) -> bool {
        image_ops::has_transparency(&self.image)
    }

    pub fn apply_edit(&mut self, new_image: RgbaImage) {
        let old = std::mem::replace(&mut self.image, new_image);
        self.undo_stack.push(old);
        if self.undo_stack.len() > MAX_UNDO_STEPS {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
        self.preview_image = None;
        self.modified = true;
        self.data_generation += 1;
        self.visual_generation += 1;
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            let current = std::mem::replace(&mut self.image, prev);
            self.redo_stack.push(current);
            self.preview_image = None;
            self.modified = true;
            self.data_generation += 1;
            self.visual_generation += 1;
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            let current = std::mem::replace(&mut self.image, next);
            self.undo_stack.push(current);
            self.preview_image = None;
            self.modified = true;
            self.data_generation += 1;
            self.visual_generation += 1;
            true
        } else {
            false
        }
    }

    pub fn set_preview(&mut self, preview: Option<RgbaImage>) {
        self.preview_image = preview;
        self.visual_generation += 1;
    }

    pub fn clear_preview(&mut self) {
        if self.preview_image.is_some() {
            self.preview_image = None;
            self.visual_generation += 1;
        }
    }

    pub fn visible_image(&self) -> &RgbaImage {
        self.preview_image.as_ref().unwrap_or(&self.image)
    }

    pub fn fit_to_rect(&mut self, viewport: egui::Rect) {
        let (w, h) = self.visible_image().dimensions();
        if w == 0 || h == 0 || viewport.width() <= 20.0 || viewport.height() <= 20.0 {
            return;
        }
        let margin = 36.0;
        let avail_w = (viewport.width() - margin).max(16.0);
        let avail_h = (viewport.height() - margin).max(16.0);
        let scale = (avail_w / w as f32).min(avail_h / h as f32);
        // Never blow up tiny icons excessively on initial fit, cap at 100% if smaller than viewport
        self.zoom = scale.min(1.0).max(0.05);
        self.pan = egui::Vec2::ZERO;
        self.needs_fit = false;
    }

    pub fn set_zoom_centered(&mut self, new_zoom: f32) {
        self.zoom = new_zoom.clamp(0.05, 16.0);
    }

    pub fn texture(&mut self, ctx: &egui::Context) -> &egui::TextureHandle {
        let needs_upload = match &self.texture_cache {
            Some((gen, _)) => *gen != self.visual_generation,
            None => true,
        };

        if needs_upload {
            let img = self.visible_image();
            let size = [img.width() as usize, img.height() as usize];
            let color_image = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            let name = format!("papashop_doc_{}", self.id);
            let options = egui::TextureOptions::LINEAR;
            let handle = ctx.load_texture(name, color_image, options);
            self.texture_cache = Some((self.visual_generation, handle));
        }

        &self.texture_cache.as_ref().unwrap().1
    }

    pub fn mark_saved(&mut self, path: PathBuf, format: SaveFormat, jpeg_quality: u8) {
        self.path = Some(path);
        self.format = format;
        if format == SaveFormat::Jpeg {
            self.last_jpeg_quality = jpeg_quality;
        }
        self.modified = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn test_undo_redo_and_dirty_state() {
        let img1 = RgbaImage::from_pixel(4, 4, Rgba([10, 10, 10, 255]));
        let img2 = RgbaImage::from_pixel(4, 4, Rgba([100, 100, 100, 255]));
        let img3 = RgbaImage::from_pixel(4, 4, Rgba([200, 200, 200, 255]));

        let mut doc = TabDocument::from_rgba(1, img1.clone());
        assert!(!doc.modified);
        assert!(!doc.can_undo());

        doc.apply_edit(img2.clone());
        assert!(doc.modified);
        assert!(doc.can_undo());
        assert!(!doc.can_redo());

        doc.apply_edit(img3.clone());
        assert_eq!(doc.image.get_pixel(0, 0).0[0], 200);

        assert!(doc.undo());
        assert_eq!(doc.image.get_pixel(0, 0).0[0], 100);
        assert!(doc.can_redo());

        assert!(doc.undo());
        assert_eq!(doc.image.get_pixel(0, 0).0[0], 10);
        assert!(!doc.can_undo());

        assert!(doc.redo());
        assert_eq!(doc.image.get_pixel(0, 0).0[0], 100);

        // New edit clears redo stack
        doc.apply_edit(img1.clone());
        assert!(!doc.can_redo());
    }
}
