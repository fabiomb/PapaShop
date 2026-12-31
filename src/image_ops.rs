use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::codecs::webp::WebPEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageReader, RgbImage, RgbaImage};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveFormat {
    Jpeg,
    Png,
    WebP,
    Bmp,
}

impl SaveFormat {
    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "png" => Some(Self::Png),
            "webp" => Some(Self::WebP),
            "bmp" => Some(Self::Bmp),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Jpeg => "JPG",
            Self::Png => "PNG",
            Self::WebP => "WEBP",
            Self::Bmp => "BMP",
        }
    }
}

/// Checks whether the image contains any semi-transparent or transparent pixel.
pub fn has_transparency(img: &RgbaImage) -> bool {
    img.pixels().any(|p| p.0[3] < 255)
}

/// Composites an RGBA image over a solid white background, returning an RGB image.
pub fn flatten_over_white(img: &RgbaImage) -> RgbImage {
    let (w, h) = img.dimensions();
    let mut rgb = RgbImage::new(w, h);
    for (src, dst) in img.pixels().zip(rgb.pixels_mut()) {
        let a = src.0[3] as u16;
        if a == 255 {
            dst.0 = [src.0[0], src.0[1], src.0[2]];
        } else if a == 0 {
            dst.0 = [255, 255, 255];
        } else {
            let inv = 255 - a;
            dst.0[0] = ((src.0[0] as u16 * a + 255 * inv + 127) / 255) as u8;
            dst.0[1] = ((src.0[1] as u16 * a + 255 * inv + 127) / 255) as u8;
            dst.0[2] = ((src.0[2] as u16 * a + 255 * inv + 127) / 255) as u8;
        }
    }
    rgb
}

/// Loads an image (JPG, PNG, WEBP, BMP), applies EXIF orientation automatically, and returns RGBA8.
pub fn load_image(path: &Path) -> Result<(RgbaImage, SaveFormat), String> {
    let reader = ImageReader::open(path)
        .map_err(|e| format!("No se pudo abrir el archivo: {e}"))?
        .with_guessed_format()
        .map_err(|e| format!("No se pudo reconocer el formato de la imagen: {e}"))?;

    let detected_format = match reader.format() {
        Some(image::ImageFormat::Jpeg) => SaveFormat::Jpeg,
        Some(image::ImageFormat::Png) => SaveFormat::Png,
        Some(image::ImageFormat::WebP) => SaveFormat::WebP,
        Some(image::ImageFormat::Bmp) => SaveFormat::Bmp,
        _ => SaveFormat::from_path(path).unwrap_or(SaveFormat::Jpeg),
    };

    let mut decoder = reader
        .into_decoder()
        .map_err(|e| format!("Formato de imagen no compatible o archivo dañado: {e}"))?;

    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);

    let mut dyn_img = DynamicImage::from_decoder(decoder)
        .map_err(|e| format!("Error al leer la imagen: {e}"))?;

    dyn_img.apply_orientation(orientation);

    Ok((dyn_img.to_rgba8(), detected_format))
}

/// Saves an image in the specified format. Preserves alpha in PNG and WEBP.
/// Composites over white when saving to JPG or BMP.
pub fn save_image(
    img: &RgbaImage,
    path: &Path,
    format: SaveFormat,
    jpeg_quality: u8,
) -> Result<(), String> {
    let file = File::create(path).map_err(|e| format!("No se pudo crear el archivo: {e}"))?;
    let mut writer = BufWriter::new(file);
    let (w, h) = img.dimensions();

    match format {
        SaveFormat::Jpeg => {
            let rgb = flatten_over_white(img);
            let encoder = JpegEncoder::new_with_quality(&mut writer, jpeg_quality.clamp(1, 100));
            encoder
                .write_image(rgb.as_raw(), w, h, ExtendedColorType::Rgb8)
                .map_err(|e| format!("Error al guardar JPG: {e}"))?;
        }
        SaveFormat::Png => {
            let encoder = PngEncoder::new(&mut writer);
            if has_transparency(img) {
                encoder
                    .write_image(img.as_raw(), w, h, ExtendedColorType::Rgba8)
                    .map_err(|e| format!("Error al guardar PNG: {e}"))?;
            } else {
                let rgb = flatten_over_white(img);
                encoder
                    .write_image(rgb.as_raw(), w, h, ExtendedColorType::Rgb8)
                    .map_err(|e| format!("Error al guardar PNG: {e}"))?;
            }
        }
        SaveFormat::WebP => {
            let encoder = WebPEncoder::new_lossless(&mut writer);
            if has_transparency(img) {
                encoder
                    .encode(img.as_raw(), w, h, ExtendedColorType::Rgba8)
                    .map_err(|e| format!("Error al guardar WEBP: {e}"))?;
            } else {
                let rgb = flatten_over_white(img);
                encoder
                    .encode(rgb.as_raw(), w, h, ExtendedColorType::Rgb8)
                    .map_err(|e| format!("Error al guardar WEBP: {e}"))?;
            }
        }
        SaveFormat::Bmp => {
            let rgb = flatten_over_white(img);
            let dyn_rgb = DynamicImage::ImageRgb8(rgb);
            dyn_rgb
                .write_to(&mut writer, image::ImageFormat::Bmp)
                .map_err(|e| format!("Error al guardar BMP: {e}"))?;
        }
    }

    Ok(())
}

/// Estimates the exact output file size in bytes when saving as JPEG at the given quality.
pub fn estimate_jpeg_bytes(img: &RgbaImage, quality: u8) -> usize {
    let rgb = flatten_over_white(img);
    let (w, h) = rgb.dimensions();
    let mut buf = Vec::new();
    let encoder = JpegEncoder::new_with_quality(&mut buf, quality.clamp(1, 100));
    if encoder
        .write_image(rgb.as_raw(), w, h, ExtendedColorType::Rgb8)
        .is_ok()
    {
        buf.len()
    } else {
        0
    }
}

/// Formats a byte count into a human-friendly Spanish file size string.
pub fn format_file_size(bytes: usize) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} bytes")
    }
}

/// Crops the image to the specified rectangle, safely clamped to image bounds.
pub fn crop_image(img: &RgbaImage, x: u32, y: u32, w: u32, h: u32) -> RgbaImage {
    let (img_w, img_h) = img.dimensions();
    if img_w == 0 || img_h == 0 {
        return img.clone();
    }
    let cx = x.min(img_w.saturating_sub(1));
    let cy = y.min(img_h.saturating_sub(1));
    let cw = w.max(1).min(img_w - cx);
    let ch = h.max(1).min(img_h - cy);
    image::imageops::crop_imm(img, cx, cy, cw, ch).to_image()
}

/// High-quality Lanczos3 resize. Uses premultiplied alpha when transparency is present
/// to avoid dark fringes along transparent edges.
pub fn resize_image(img: &RgbaImage, new_w: u32, new_h: u32) -> RgbaImage {
    let target_w = new_w.clamp(1, 16384);
    let target_h = new_h.clamp(1, 16384);
    if (target_w, target_h) == img.dimensions() {
        return img.clone();
    }

    if !has_transparency(img) {
        return image::imageops::resize(img, target_w, target_h, FilterType::Lanczos3);
    }

    // Premultiply RGB by alpha for halo-free resizing
    let mut premul = img.clone();
    for p in premul.pixels_mut() {
        let a = p.0[3] as u16;
        p.0[0] = ((p.0[0] as u16 * a + 127) / 255) as u8;
        p.0[1] = ((p.0[1] as u16 * a + 127) / 255) as u8;
        p.0[2] = ((p.0[2] as u16 * a + 127) / 255) as u8;
    }

    let mut resized = image::imageops::resize(&premul, target_w, target_h, FilterType::Lanczos3);

    // Unpremultiply RGB
    for p in resized.pixels_mut() {
        let a = p.0[3] as u16;
        if a == 0 {
            p.0 = [0, 0, 0, 0];
        } else if a < 255 {
            p.0[0] = ((p.0[0] as u16 * 255 + a / 2) / a).min(255) as u8;
            p.0[1] = ((p.0[1] as u16 * 255 + a / 2) / a).min(255) as u8;
            p.0[2] = ((p.0[2] as u16 * 255 + a / 2) / a).min(255) as u8;
        }
    }

    resized
}

/// Automatic Tone and Color enhancement (Photoshop-style Auto Tone + Auto Color).
/// Stretches per-channel histograms between 0.5% and 99.5% percentiles blended gently with
/// luminance-preserving stretch to fix both contrast and color casts naturally, preserving alpha.
pub fn auto_tone_and_color(img: &RgbaImage) -> RgbaImage {
    let mut hist_r = [0u64; 256];
    let mut hist_g = [0u64; 256];
    let mut hist_b = [0u64; 256];
    let mut hist_l = [0u64; 256];
    let mut count = 0u64;

    for p in img.pixels() {
        if p.0[3] <= 16 {
            continue;
        }
        let r = p.0[0] as usize;
        let g = p.0[1] as usize;
        let b = p.0[2] as usize;
        let lum = ((77 * r + 150 * g + 29 * b) >> 8).min(255);
        hist_r[r] += 1;
        hist_g[g] += 1;
        hist_b[b] += 1;
        hist_l[lum] += 1;
        count += 1;
    }

    if count == 0 {
        return img.clone();
    }

    let find_bounds = |hist: &[u64; 256]| -> (u8, u8) {
        let low_target = (count as f64 * 0.005) as u64;
        let high_target = (count as f64 * 0.995) as u64;
        let mut acc = 0u64;
        let mut lo = 0u8;
        let mut hi = 255u8;
        let mut found_lo = false;
        for (i, &c) in hist.iter().enumerate() {
            acc += c;
            if !found_lo && acc >= low_target {
                lo = i as u8;
                found_lo = true;
            }
            if acc >= high_target {
                hi = i as u8;
                break;
            }
        }
        (lo, hi)
    };

    let (r_lo, r_hi) = find_bounds(&hist_r);
    let (g_lo, g_hi) = find_bounds(&hist_g);
    let (b_lo, b_hi) = find_bounds(&hist_b);
    let (l_lo, l_hi) = find_bounds(&hist_l);

    let build_lut = |c_lo: u8, c_hi: u8| -> [u8; 256] {
        let mut lut = [0u8; 256];
        let c_span = c_hi.saturating_sub(c_lo);
        let l_span = l_hi.saturating_sub(l_lo);
        for v in 0..=255usize {
            let vf = v as f32;
            let per_channel = if c_span >= 10 {
                ((vf - c_lo as f32) * 255.0 / c_span as f32).clamp(0.0, 255.0)
            } else {
                vf
            };
            let global_tone = if l_span >= 10 {
                ((vf - l_lo as f32) * 255.0 / l_span as f32).clamp(0.0, 255.0)
            } else {
                vf
            };
            // 75% per-channel auto-color + 25% luminance auto-tone for natural results
            let blended = per_channel * 0.75 + global_tone * 0.25;
            lut[v] = blended.round().clamp(0.0, 255.0) as u8;
        }
        lut
    };

    let lut_r = build_lut(r_lo, r_hi);
    let lut_g = build_lut(g_lo, g_hi);
    let lut_b = build_lut(b_lo, b_hi);

    let mut out = img.clone();
    for p in out.pixels_mut() {
        p.0[0] = lut_r[p.0[0] as usize];
        p.0[1] = lut_g[p.0[1] as usize];
        p.0[2] = lut_b[p.0[2] as usize];
    }
    out
}

/// Adjusts brightness (-100..=100) and contrast (-100..=100) using a fast 256-entry LUT.
/// Preserves alpha channel unchanged.
pub fn adjust_brightness_contrast(img: &RgbaImage, brightness: i32, contrast: i32) -> RgbaImage {
    let b_clamped = brightness.clamp(-100, 100);
    let c_clamped = contrast.clamp(-100, 100);
    if b_clamped == 0 && c_clamped == 0 {
        return img.clone();
    }

    let b = b_clamped as f32 / 100.0;
    let c = c_clamped as f32 / 100.0;
    let contrast_factor = if c >= 0.0 {
        1.0 + c * 2.0
    } else {
        1.0 + c * 0.85
    };

    let mut lut = [0u8; 256];
    for v in 0..=255usize {
        let mut x = v as f32 / 255.0;

        // Smooth natural brightness curve (gentle gamma + subtle lift/lower)
        if b > 0.0 {
            x = x.powf(1.0 / (1.0 + b * 0.65)) + b * 0.14;
        } else if b < 0.0 {
            x = x.powf(1.0 - b * 0.85) + b * 0.14;
        }
        x = x.clamp(0.0, 1.0);

        // Contrast around mid-gray 0.5
        x = ((x - 0.5) * contrast_factor + 0.5).clamp(0.0, 1.0);

        lut[v] = (x * 255.0).round() as u8;
    }

    let mut out = img.clone();
    for p in out.pixels_mut() {
        p.0[0] = lut[p.0[0] as usize];
        p.0[1] = lut[p.0[1] as usize];
        p.0[2] = lut[p.0[2] as usize];
    }
    out
}

/// Lossless 90-degree clockwise rotation, preserving alpha channel.
pub fn rotate_90_cw(img: &RgbaImage) -> RgbaImage {
    image::imageops::rotate90(img)
}

/// Lossless 90-degree counter-clockwise rotation, preserving alpha channel.
pub fn rotate_90_ccw(img: &RgbaImage) -> RgbaImage {
    image::imageops::rotate270(img)
}

/// Lossless 180-degree rotation, preserving alpha channel.
pub fn rotate_180(img: &RgbaImage) -> RgbaImage {
    image::imageops::rotate180(img)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatermarkPosition {
    TopLeft,
    TopRight,
    Center,
    BottomLeft,
    BottomRight,
}

impl WatermarkPosition {
    pub fn as_key(self) -> &'static str {
        match self {
            Self::TopLeft => "top_left",
            Self::TopRight => "top_right",
            Self::Center => "center",
            Self::BottomLeft => "bottom_left",
            Self::BottomRight => "bottom_right",
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s.trim() {
            "top_left" => Self::TopLeft,
            "top_right" => Self::TopRight,
            "center" => Self::Center,
            "bottom_left" => Self::BottomLeft,
            _ => Self::BottomRight,
        }
    }
}

/// Composites a watermark PNG onto `base` at the chosen position, size (% of base width), and opacity (%).
/// Respects both the watermark's own alpha channel and any transparency in `base`.
pub fn apply_watermark(
    base: &RgbaImage,
    watermark: &RgbaImage,
    position: WatermarkPosition,
    size_pct: u32,
    opacity_pct: u32,
) -> RgbaImage {
    let (bw, bh) = base.dimensions();
    let (ww, wh) = watermark.dimensions();
    if bw == 0 || bh == 0 || ww == 0 || wh == 0 || opacity_pct == 0 {
        return base.clone();
    }

    let pct = size_pct.clamp(5, 100) as f64 / 100.0;
    let mut target_w = ((bw as f64) * pct).round().max(8.0);
    let aspect = wh as f64 / ww as f64;
    let mut target_h = (target_w * aspect).round().max(8.0);

    // Prevent very tall logos from overflowing vertically
    let max_h = (bh as f64) * 0.90;
    if target_h > max_h {
        target_h = max_h.max(8.0);
        target_w = (target_h / aspect).round().max(8.0);
    }

    let scaled = resize_image(watermark, target_w as u32, target_h as u32);
    let (sw, sh) = scaled.dimensions();

    let margin = ((bw.min(bh) as f32) * 0.03).round().max(12.0) as u32;
    let (ox, oy) = match position {
        WatermarkPosition::TopLeft => (margin.min(bw.saturating_sub(sw)), margin.min(bh.saturating_sub(sh))),
        WatermarkPosition::TopRight => (
            bw.saturating_sub(sw).saturating_sub(margin),
            margin.min(bh.saturating_sub(sh)),
        ),
        WatermarkPosition::Center => (bw.saturating_sub(sw) / 2, bh.saturating_sub(sh) / 2),
        WatermarkPosition::BottomLeft => (
            margin.min(bw.saturating_sub(sw)),
            bh.saturating_sub(sh).saturating_sub(margin),
        ),
        WatermarkPosition::BottomRight => (
            bw.saturating_sub(sw).saturating_sub(margin),
            bh.saturating_sub(sh).saturating_sub(margin),
        ),
    };

    let op = (opacity_pct.clamp(0, 100) as f32) / 100.0;
    let mut out = base.clone();

    for y in 0..sh {
        let dy = oy + y;
        if dy >= bh {
            break;
        }
        for x in 0..sw {
            let dx = ox + x;
            if dx >= bw {
                break;
            }
            let src = scaled.get_pixel(x, y).0;
            let sa = (src[3] as f32 / 255.0) * op;
            if sa <= 0.001 {
                continue;
            }
            let dst = out.get_pixel(dx, dy).0;
            let da = dst[3] as f32 / 255.0;
            let out_a = sa + da * (1.0 - sa);
            if out_a <= 0.001 {
                continue;
            }
            let blend = |sc: u8, dc: u8| -> u8 {
                let c = (sc as f32 * sa + dc as f32 * da * (1.0 - sa)) / out_a;
                c.round().clamp(0.0, 255.0) as u8
            };
            out.put_pixel(
                dx,
                dy,
                image::Rgba([
                    blend(src[0], dst[0]),
                    blend(src[1], dst[1]),
                    blend(src[2], dst[2]),
                    (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
                ]),
            );
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn sample_rgba_with_alpha() -> RgbaImage {
        let mut img = RgbaImage::new(16, 12);
        for y in 0..12 {
            for x in 0..16 {
                let alpha = if x < 8 { 128 } else { 255 };
                img.put_pixel(x, y, Rgba([(x * 15) as u8, (y * 20) as u8, 120, alpha]));
            }
        }
        img
    }

    #[test]
    fn test_crop_and_bounds() {
        let img = sample_rgba_with_alpha();
        let cropped = crop_image(&img, 4, 2, 8, 6);
        assert_eq!(cropped.dimensions(), (8, 6));
        assert_eq!(cropped.get_pixel(0, 0), img.get_pixel(4, 2));

        // Clamping beyond bounds does not panic
        let clamped = crop_image(&img, 14, 10, 100, 100);
        assert_eq!(clamped.dimensions(), (2, 2));
    }

    #[test]
    fn test_resize_preserves_alpha() {
        let img = sample_rgba_with_alpha();
        let resized = resize_image(&img, 32, 24);
        assert_eq!(resized.dimensions(), (32, 24));
        assert!(has_transparency(&resized));
    }

    #[test]
    fn test_auto_tone_expands_low_contrast() {
        let mut dull = RgbaImage::new(20, 20);
        for y in 0..20 {
            for x in 0..20 {
                let v = 90 + ((x + y) as u8 * 2); // range ~90..166
                dull.put_pixel(x, y, Rgba([v, v.saturating_sub(15), v.saturating_sub(30), 200]));
            }
        }
        let enhanced = auto_tone_and_color(&dull);
        let min_r = enhanced.pixels().map(|p| p.0[0]).min().unwrap();
        let max_r = enhanced.pixels().map(|p| p.0[0]).max().unwrap();
        assert!(min_r < 25, "Expected darks expanded near 0, got {min_r}");
        assert!(max_r > 230, "Expected highlights expanded near 255, got {max_r}");
        assert!(enhanced.pixels().all(|p| p.0[3] == 200), "Alpha must remain untouched");
    }

    #[test]
    fn test_brightness_contrast_identity_and_direction() {
        let img = sample_rgba_with_alpha();
        let same = adjust_brightness_contrast(&img, 0, 0);
        assert_eq!(img, same);

        let brighter = adjust_brightness_contrast(&img, 50, 0);
        assert!(brighter.get_pixel(4, 4).0[2] > img.get_pixel(4, 4).0[2]);
        assert_eq!(brighter.get_pixel(4, 4).0[3], img.get_pixel(4, 4).0[3]);

        let darker = adjust_brightness_contrast(&img, -50, 0);
        assert!(darker.get_pixel(4, 4).0[2] < img.get_pixel(4, 4).0[2]);
    }

    #[test]
    fn test_rotations_dimensions_pixels_and_alpha() {
        let img = sample_rgba_with_alpha(); // 16x12
        let cw = rotate_90_cw(&img);
        assert_eq!(cw.dimensions(), (12, 16));
        assert_eq!(cw.get_pixel(11, 0), img.get_pixel(0, 0));
        assert!(has_transparency(&cw));

        // 90° CW then 90° CCW returns exact original
        let back = rotate_90_ccw(&cw);
        assert_eq!(back, img);

        // Two 90° CW rotations equal 180°, and 180° twice returns exact original
        let rot180 = rotate_180(&img);
        assert_eq!(rot180.dimensions(), (16, 12));
        assert_eq!(rotate_90_cw(&cw), rot180);
        assert_eq!(rotate_180(&rot180), img);
    }

    #[test]
    fn test_watermark_positions_and_opacity() {
        let base = RgbaImage::from_pixel(200, 100, Rgba([20, 20, 20, 255]));
        let mark = RgbaImage::from_pixel(40, 20, Rgba([255, 255, 255, 255]));

        // Center watermark at 50% opacity blends white onto dark gray cleanly
        let centered = apply_watermark(&base, &mark, WatermarkPosition::Center, 25, 50);
        let mid_px = centered.get_pixel(100, 50).0;
        assert!(mid_px[0] > 120 && mid_px[0] < 160, "Expected blended mid pixel, got {:?}", mid_px);
        // Corner remains untouched
        assert_eq!(centered.get_pixel(2, 2).0, [20, 20, 20, 255]);

        // Bottom-right watermark does not touch center
        let br = apply_watermark(&base, &mark, WatermarkPosition::BottomRight, 20, 100);
        assert_eq!(br.get_pixel(100, 50).0, [20, 20, 20, 255]);
        assert_eq!(br.get_pixel(170, 78).0, [255, 255, 255, 255]);
    }

    #[test]
    fn test_save_and_load_all_formats_and_alpha() {
        let dir = std::env::temp_dir().join("papashop_unit_tests");
        let _ = std::fs::create_dir_all(&dir);
        let img = sample_rgba_with_alpha();

        // PNG preserves exact alpha
        let png_path = dir.join("test.png");
        save_image(&img, &png_path, SaveFormat::Png, 90).unwrap();
        let (loaded_png, fmt_png) = load_image(&png_path).unwrap();
        assert_eq!(fmt_png, SaveFormat::Png);
        assert_eq!(loaded_png.dimensions(), img.dimensions());
        assert_eq!(loaded_png.get_pixel(0, 0).0[3], 128);

        // WEBP preserves exact alpha
        let webp_path = dir.join("test.webp");
        save_image(&img, &webp_path, SaveFormat::WebP, 90).unwrap();
        let (loaded_webp, fmt_webp) = load_image(&webp_path).unwrap();
        assert_eq!(fmt_webp, SaveFormat::WebP);
        assert_eq!(loaded_webp.dimensions(), img.dimensions());
        assert_eq!(loaded_webp.get_pixel(0, 0).0[3], 128);

        // JPG flattens alpha over white and honors quality size difference
        let jpg_hi = dir.join("test_hi.jpg");
        let jpg_lo = dir.join("test_lo.jpg");
        save_image(&img, &jpg_hi, SaveFormat::Jpeg, 95).unwrap();
        save_image(&img, &jpg_lo, SaveFormat::Jpeg, 20).unwrap();
        let (loaded_jpg, fmt_jpg) = load_image(&jpg_hi).unwrap();
        assert_eq!(fmt_jpg, SaveFormat::Jpeg);
        assert_eq!(loaded_jpg.get_pixel(0, 0).0[3], 255);
        assert!(estimate_jpeg_bytes(&img, 95) > estimate_jpeg_bytes(&img, 20));

        // BMP round-trips
        let bmp_path = dir.join("test.bmp");
        save_image(&img, &bmp_path, SaveFormat::Bmp, 90).unwrap();
        let (loaded_bmp, fmt_bmp) = load_image(&bmp_path).unwrap();
        assert_eq!(fmt_bmp, SaveFormat::Bmp);
        assert_eq!(loaded_bmp.dimensions(), img.dimensions());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
