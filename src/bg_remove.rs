use image::imageops::FilterType;
use image::{GrayImage, Luma, Rgba, RgbaImage};
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const MODEL_INPUT_SIZE: u32 = 1024;

struct AiEngine {
    _env: Environment,
    session: Mutex<Session>,
}

static AI_SESSION: OnceLock<Result<AiEngine, String>> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BgMode {
    White,
    Transparent,
}

/// Locates `onnxruntime.dll` and `rmbg-1.4.onnx` near the executable or in dev `ai_runtime/`.
pub fn locate_runtime_files() -> Result<(PathBuf, PathBuf), String> {
    let mut candidate_dirs: Vec<PathBuf> = Vec::new();

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidate_dirs.push(dir.to_path_buf());
            // Support running from target/release or target/debug during development
            if let Some(parent2) = dir.parent().and_then(|p| p.parent()) {
                candidate_dirs.push(parent2.join("ai_runtime"));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidate_dirs.push(cwd.join("ai_runtime"));
        candidate_dirs.push(cwd);
    }

    let find_first = |rel_paths: &[&str]| -> Option<PathBuf> {
        for dir in &candidate_dirs {
            for rel in rel_paths {
                let p = dir.join(rel);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        None
    };

    let dll = find_first(&["onnxruntime.dll"]).ok_or_else(|| {
        "No se encontró «onnxruntime.dll» junto a PapaShop.\nCopiá la carpeta completa de PapaShop (con onnxruntime.dll y la carpeta models) para usar Quitar fondo.".to_string()
    })?;

    let model = find_first(&["models/rmbg-1.4.onnx", "rmbg-1.4.onnx"]).ok_or_else(|| {
        "No se encontró el modelo de IA «models/rmbg-1.4.onnx» junto a PapaShop.\nCopiá la carpeta «models» junto a papashop.exe para usar Quitar fondo.".to_string()
    })?;

    Ok((dll, model))
}

fn init_session() -> Result<AiEngine, String> {
    let (dll_path, model_path) = locate_runtime_files()?;
    init_session_from_paths(&dll_path, &model_path)
}

fn init_session_from_paths(dll_path: &Path, model_path: &Path) -> Result<AiEngine, String> {
    let env = ort::init_from(dll_path)
        .map_err(|e| format!("No se pudo cargar onnxruntime.dll: {e}"))?
        .build()
        .map_err(|e| format!("Error iniciando entorno de IA: {e}"))?;

    // Limit thread count to keep low-end Intel CPUs responsive
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 4))
        .unwrap_or(2);

    let session = Session::builder(&env)
        .map_err(|e| format!("Error iniciando motor de IA: {e}"))?
        .with_intra_threads(threads)
        .map_err(|e| format!("Error configurando hilos IA: {e}"))?
        .commit_from_file(model_path)
        .map_err(|e| format!("No se pudo cargar el modelo rmbg-1.4.onnx: {e}"))?;

    Ok(AiEngine {
        _env: env,
        session: Mutex::new(session),
    })
}

/// Runs RMBG-1.4 locally on CPU and returns an alpha matte (`GrayImage`) matching `img.dimensions()`.
pub fn predict_foreground_mask(img: &RgbaImage) -> Result<GrayImage, String> {
    let engine = AI_SESSION
        .get_or_init(init_session)
        .as_ref()
        .map_err(|e| e.clone())?;
    let session_mutex = &engine.session;

    let (orig_w, orig_h) = img.dimensions();
    if orig_w == 0 || orig_h == 0 {
        return Err("La imagen está vacía.".to_string());
    }

    // 1. Preprocess: flatten over white (for RGBA), resize to 1024x1024 bilinear, NCHW (x/255 - 0.5)
    let rgb = crate::image_ops::flatten_over_white(img);
    let resized = image::imageops::resize(&rgb, MODEL_INPUT_SIZE, MODEL_INPUT_SIZE, FilterType::Triangle);

    let side = MODEL_INPUT_SIZE as usize;
    let plane = side * side;
    let mut input_vec = vec![0.0_f32; 3 * plane];
    let raw = resized.as_raw();
    for i in 0..plane {
        let base = i * 3;
        input_vec[i] = (raw[base] as f32 / 255.0) - 0.5;
        input_vec[plane + i] = (raw[base + 1] as f32 / 255.0) - 0.5;
        input_vec[2 * plane + i] = (raw[base + 2] as f32 / 255.0) - 0.5;
    }

    let input_tensor = Tensor::from_array(([1usize, 3, side, side], input_vec))
        .map_err(|e| format!("Error preparando imagen para IA: {e}"))?;

    // 2. Run ONNX inference
    let mut session = session_mutex
        .lock()
        .map_err(|_| "Error interno al acceder al motor de IA.".to_string())?;

    let outputs = session
        .run(ort::inputs![input_tensor])
        .map_err(|e| format!("Error al analizar la imagen con IA: {e}"))?;

    let (shape, data) = outputs[0]
        .try_extract_tensor::<f32>()
        .map_err(|e| format!("Error leyendo máscara de salida: {e}"))?;

    // Extract H and W from output shape (typically [1, 1, 1024, 1024])
    let (mask_h, mask_w) = if shape.len() >= 2 {
        (
            shape[shape.len() - 2].max(1) as u32,
            shape[shape.len() - 1].max(1) as u32,
        )
    } else {
        (MODEL_INPUT_SIZE, MODEL_INPUT_SIZE)
    };

    let expected = (mask_w as usize) * (mask_h as usize);
    if data.len() < expected {
        return Err("La máscara devuelta por el modelo tiene un tamaño inesperado.".to_string());
    }
    let slice = &data[..expected];

    // 3. Min-max normalize output mask to 0..255
    let mut min_v = f32::INFINITY;
    let mut max_v = f32::NEG_INFINITY;
    for &v in slice {
        if v < min_v {
            min_v = v;
        }
        if v > max_v {
            max_v = v;
        }
    }
    let span = (max_v - min_v).max(1e-6);

    let mut small_mask = GrayImage::new(mask_w, mask_h);
    for (dst, &v) in small_mask.pixels_mut().zip(slice.iter()) {
        let norm = ((v - min_v) / span).clamp(0.0, 1.0);
        *dst = Luma([(norm * 255.0).round() as u8]);
    }

    // 4. Resize mask cleanly back to original image dimensions
    let full_mask = if (mask_w, mask_h) == (orig_w, orig_h) {
        small_mask
    } else {
        image::imageops::resize(&small_mask, orig_w, orig_h, FilterType::Triangle)
    };

    Ok(full_mask)
}

/// Applies the predicted foreground mask onto the original image in real time.
/// - `mode`: pure White background or Transparent alpha.
/// - `edge_shift`: `-50..=50` (negative preserves softer edges, positive cleans residual halos).
/// - `auto_crop`: trims excess background leaving a clean 6% margin around the main object.
pub fn compose_with_mask(
    orig: &RgbaImage,
    mask: &GrayImage,
    mode: BgMode,
    edge_shift: i32,
    auto_crop: bool,
) -> RgbaImage {
    let (w, h) = orig.dimensions();
    if mask.dimensions() != (w, h) {
        return orig.clone();
    }

    // Precompute 256-entry alpha ramp LUT for instant slider feedback
    let shift = edge_shift.clamp(-50, 50) as f32 * 0.006;
    let lo = (0.08 + shift).clamp(0.01, 0.85);
    let hi = (0.92 + shift).clamp(lo + 0.06, 0.99);
    let inv_span = 1.0 / (hi - lo);

    let mut alpha_lut = [0u8; 256];
    for v in 0..=255usize {
        let m = v as f32 / 255.0;
        let a = ((m - lo) * inv_span).clamp(0.0, 1.0);
        // Smoothstep-like gentle contrast at edges for clean crisp product cutouts
        let smooth = a * a * (3.0 - 2.0 * a);
        alpha_lut[v] = (smooth * 255.0).round() as u8;
    }

    let mut out = RgbaImage::new(w, h);
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut any_fg = false;

    for y in 0..h {
        for x in 0..w {
            let src = orig.get_pixel(x, y).0;
            let mask_a = alpha_lut[mask.get_pixel(x, y).0[0] as usize];
            // Combine with original alpha so already-transparent pixels stay clean
            let eff_a = ((mask_a as u16 * src[3] as u16 + 127) / 255) as u8;

            if eff_a > 24 {
                any_fg = true;
                if x < min_x {
                    min_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if x > max_x {
                    max_x = x;
                }
                if y > max_y {
                    max_y = y;
                }
            }

            let pixel = match mode {
                BgMode::Transparent => Rgba([src[0], src[1], src[2], eff_a]),
                BgMode::White => {
                    if eff_a == 255 {
                        Rgba([src[0], src[1], src[2], 255])
                    } else if eff_a == 0 {
                        Rgba([255, 255, 255, 255])
                    } else {
                        let a = eff_a as u16;
                        let inv = 255 - a;
                        Rgba([
                            ((src[0] as u16 * a + 255 * inv + 127) / 255) as u8,
                            ((src[1] as u16 * a + 255 * inv + 127) / 255) as u8,
                            ((src[2] as u16 * a + 255 * inv + 127) / 255) as u8,
                            255,
                        ])
                    }
                }
            };
            out.put_pixel(x, y, pixel);
        }
    }

    if auto_crop && any_fg && max_x >= min_x && max_y >= min_y {
        let obj_w = max_x - min_x + 1;
        let obj_h = max_y - min_y + 1;
        let pad = ((obj_w.max(obj_h) as f32) * 0.06).round().max(16.0) as u32;
        let new_w = obj_w + pad * 2;
        let new_h = obj_h + pad * 2;

        let fill_px = match mode {
            BgMode::White => Rgba([255, 255, 255, 255]),
            BgMode::Transparent => Rgba([0, 0, 0, 0]),
        };

        let mut framed = RgbaImage::from_pixel(new_w, new_h, fill_px);
        for oy in 0..obj_h {
            for ox in 0..obj_w {
                let px = *out.get_pixel(min_x + ox, min_y + oy);
                framed.put_pixel(pad + ox, pad + oy, px);
            }
        }
        return framed;
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compose_with_mask_white_transparent_and_autocrop() {
        let orig = RgbaImage::from_pixel(100, 80, Rgba([200, 40, 40, 255]));
        let mut mask = GrayImage::from_pixel(100, 80, Luma([0]));
        for y in 20..60 {
            for x in 30..70 {
                mask.put_pixel(x, y, Luma([255]));
            }
        }

        // White background mode turns background pure white
        let white = compose_with_mask(&orig, &mask, BgMode::White, 0, false);
        assert_eq!(white.get_pixel(0, 0).0, [255, 255, 255, 255]);
        assert_eq!(white.get_pixel(50, 40).0, [200, 40, 40, 255]);

        // Transparent mode sets background alpha to 0
        let trans = compose_with_mask(&orig, &mask, BgMode::Transparent, 0, false);
        assert_eq!(trans.get_pixel(0, 0).0[3], 0);
        assert_eq!(trans.get_pixel(50, 40).0[3], 255);

        // Auto-crop centers the 40x40 object with 16px clean white margin -> 72x72
        let cropped = compose_with_mask(&orig, &mask, BgMode::White, 0, true);
        assert_eq!(cropped.dimensions(), (72, 72));
        assert_eq!(cropped.get_pixel(0, 0).0, [255, 255, 255, 255]);
        assert_eq!(cropped.get_pixel(36, 36).0, [200, 40, 40, 255]);
    }

    #[test]
    fn test_real_rmbg_onnx_inference_if_present() {
        if locate_runtime_files().is_err() {
            return;
        }
        // Create a clear 320x240 image: bright centered object on plain background
        let mut img = RgbaImage::from_pixel(320, 240, Rgba([225, 228, 232, 255]));
        for y in 60..180 {
            for x in 100..220 {
                let dx = x as f32 - 160.0;
                let dy = y as f32 - 120.0;
                if dx * dx + dy * dy <= 52.0 * 52.0 {
                    img.put_pixel(x, y, Rgba([190, 45, 35, 255]));
                }
            }
        }
        let start = std::time::Instant::now();
        let mask = predict_foreground_mask(&img).expect("RMBG-1.4 ONNX inference failed");
        let elapsed = start.elapsed();
        assert_eq!(mask.dimensions(), (320, 240));
        let center_val = mask.get_pixel(160, 120).0[0];
        let corner_val = mask.get_pixel(5, 5).0[0];
        assert!(
            center_val > corner_val,
            "Expected object center ({center_val}) > background corner ({corner_val}); elapsed={elapsed:?}"
        );
        eprintln!(
            "RMBG-1.4 real inference OK in {:?}: center={}, corner={}",
            elapsed, center_val, corner_val
        );
    }
}
