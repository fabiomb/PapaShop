use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let ico_path = out_dir.join("papashop.ico");
    let rc_path = out_dir.join("papashop.rc");
    let res_path = out_dir.join("papashop.res");

    // 1. Generate multi-resolution Windows .ico (16, 32, 48, 64, 256 px)
    let ico_bytes = build_ico(&[16, 32, 48, 64, 256]);
    fs::write(&ico_path, ico_bytes).expect("Failed to write papashop.ico");

    // 2. Generate Windows resource script with app icon + version metadata
    let rc_content = r#"1 ICON "papashop.ico"

1 VERSIONINFO
FILEVERSION 0,1,0,0
PRODUCTVERSION 0,1,0,0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "0c0a04b0"
        BEGIN
            VALUE "CompanyName", "PapaShop"
            VALUE "FileDescription", "PapaShop - Editor simple de fotos"
            VALUE "FileVersion", "0.1.0.0"
            VALUE "InternalName", "papashop.exe"
            VALUE "OriginalFilename", "papashop.exe"
            VALUE "ProductName", "PapaShop"
            VALUE "ProductVersion", "0.1.0.0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0c0a, 1200
    END
END
"#;
    fs::write(&rc_path, rc_content).expect("Failed to write papashop.rc");

    // 3. Locate Windows SDK rc.exe and compile .rc -> .res
    let rc_exe = find_rc_exe().expect("Could not find Windows SDK rc.exe");
    let status = Command::new(&rc_exe)
        .current_dir(&out_dir)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .status()
        .expect("Failed to execute rc.exe");

    assert!(status.success(), "rc.exe failed with status: {status}");

    println!("cargo:rustc-link-arg-bin=papashop={}", res_path.display());
}

fn find_rc_exe() -> Option<PathBuf> {
    // Check if rc.exe is already on PATH
    if let Ok(output) = Command::new("where.exe").arg("rc.exe").output() {
        if output.status.success() {
            if let Ok(s) = String::from_utf8(output.stdout) {
                if let Some(first) = s.lines().next() {
                    let p = PathBuf::from(first.trim());
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }
        }
    }

    // Fallback: scan Windows 10/11 SDK bin folders newest first
    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(kits_bin) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        versions.reverse();
        for ver_dir in versions {
            let candidate = ver_dir.join("x64").join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Renders a crisp, antialiased photo-card icon (sky, sun, mountains, white rounded frame).
fn render_icon_rgba(size: usize) -> Vec<u8> {
    let mut out = vec![0u8; size * size * 4];
    let s = size as f32;

    // 2x2 supersampling for smooth edges at all sizes
    for y in 0..size {
        for x in 0..size {
            let mut acc = [0.0_f32; 4];
            for sy in 0..2 {
                for sx in 0..2 {
                    let u = (x as f32 + (sx as f32 + 0.5) * 0.5) / s;
                    let v = (y as f32 + (sy as f32 + 0.5) * 0.5) / s;
                    let c = sample_icon_pixel(u, v);
                    for i in 0..4 {
                        acc[i] += c[i];
                    }
                }
            }
            let idx = (y * size + x) * 4;
            out[idx] = (acc[0] * 0.25).round().clamp(0.0, 255.0) as u8;
            out[idx + 1] = (acc[1] * 0.25).round().clamp(0.0, 255.0) as u8;
            out[idx + 2] = (acc[2] * 0.25).round().clamp(0.0, 255.0) as u8;
            out[idx + 3] = (acc[3] * 0.25).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

fn rounded_box_sdf(px: f32, py: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = px.abs() - hx + r;
    let qy = py.abs() - hy + r;
    let out_dist = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let in_dist = qx.max(qy).min(0.0);
    out_dist + in_dist - r
}

fn sample_icon_pixel(u: f32, v: f32) -> [f32; 4] {
    let cx = u - 0.5;
    let cy = v - 0.5;

    // Outer rounded square card
    let outer_d = rounded_box_sdf(cx, cy, 0.45, 0.45, 0.16);
    if outer_d > 0.0 {
        return [0.0, 0.0, 0.0, 0.0];
    }

    // Crisp warm-white photo frame border
    let inner_d = rounded_box_sdf(cx, cy, 0.375, 0.375, 0.10);
    if inner_d > 0.0 {
        // Subtle gradient on frame
        let shade = 246.0 - v * 16.0;
        return [shade, shade, (shade + 4.0).min(255.0), 255.0];
    }

    // Sky gradient (deep cobalt top -> bright azure bottom)
    let t = ((v - 0.12) / 0.76).clamp(0.0, 1.0);
    let mut r = 30.0 + t * 52.0;
    let mut g = 104.0 + t * 78.0;
    let mut b = 205.0 + t * 40.0;

    // Warm golden sun with soft glow in top-right
    let sdx = u - 0.68;
    let sdy = v - 0.31;
    let sun_dist = (sdx * sdx + sdy * sdy).sqrt();
    if sun_dist < 0.115 {
        r = 255.0;
        g = 214.0;
        b = 64.0;
    } else if sun_dist < 0.21 {
        let glow = (1.0 - (sun_dist - 0.115) / 0.095).powi(2) * 0.45;
        r = r * (1.0 - glow) + 255.0 * glow;
        g = g * (1.0 - glow) + 230.0 * glow;
        b = b * (1.0 - glow) + 120.0 * glow;
    }

    // Distant teal-green mountain on right
    let m2_top = 0.56 + (u - 0.68).abs() * 0.85;
    if v >= m2_top {
        r = 36.0;
        g = 148.0;
        b = 112.0;
    }

    // Foreground vibrant green mountain on left/center
    let m1_top = 0.48 + (u - 0.36).abs() * 0.92;
    if v >= m1_top {
        let mt = ((v - 0.48) / 0.40).clamp(0.0, 1.0);
        r = 34.0 + mt * 12.0;
        g = 176.0 - mt * 44.0;
        b = 96.0 - mt * 20.0;
    }

    [r, g, b, 255.0]
}

/// Encodes multiple icon sizes into a standard Windows `.ico` file (32-bit BGRA DIBs).
fn build_ico(sizes: &[usize]) -> Vec<u8> {
    let mut dibs: Vec<(usize, Vec<u8>)> = Vec::with_capacity(sizes.len());
    for &sz in sizes {
        let rgba = render_icon_rgba(sz);
        dibs.push((sz, encode_ico_dib(sz, &rgba)));
    }

    let count = dibs.len() as u16;
    let mut data = Vec::new();
    // ICONDIR header (6 bytes)
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes()); // 1 = ICON
    data.extend_from_slice(&count.to_le_bytes());

    let mut offset = (6 + 16 * dibs.len()) as u32;
    for (sz, dib) in &dibs {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        data.push(dim); // width
        data.push(dim); // height
        data.push(0); // color count
        data.push(0); // reserved
        data.extend_from_slice(&1u16.to_le_bytes()); // planes
        data.extend_from_slice(&32u16.to_le_bytes()); // bit count
        data.extend_from_slice(&(dib.len() as u32).to_le_bytes());
        data.extend_from_slice(&offset.to_le_bytes());
        offset += dib.len() as u32;
    }

    for (_, dib) in dibs {
        data.extend_from_slice(&dib);
    }
    data
}

fn encode_ico_dib(size: usize, rgba: &[u8]) -> Vec<u8> {
    let and_row_bytes = size.div_ceil(32) * 4;
    let xor_bytes = size * size * 4;
    let and_bytes = and_row_bytes * size;
    let mut buf = Vec::with_capacity(40 + xor_bytes + and_bytes);

    // BITMAPINFOHEADER (40 bytes)
    buf.extend_from_slice(&40u32.to_le_bytes()); // biSize
    buf.extend_from_slice(&(size as i32).to_le_bytes()); // biWidth
    buf.extend_from_slice(&((size * 2) as i32).to_le_bytes()); // biHeight (XOR + AND)
    buf.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    buf.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    buf.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
    buf.extend_from_slice(&(xor_bytes as u32).to_le_bytes()); // biSizeImage
    buf.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
    buf.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
    buf.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    buf.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

    // XOR mask: bottom-up BGRA
    for y in (0..size).rev() {
        for x in 0..size {
            let i = (y * size + x) * 4;
            buf.push(rgba[i + 2]); // B
            buf.push(rgba[i + 1]); // G
            buf.push(rgba[i]); // R
            buf.push(rgba[i + 3]); // A
        }
    }

    // AND mask: bottom-up 1bpp (1 = transparent, 0 = opaque)
    for y in (0..size).rev() {
        let mut row = vec![0u8; and_row_bytes];
        for x in 0..size {
            let alpha = rgba[(y * size + x) * 4 + 3];
            if alpha < 128 {
                row[x / 8] |= 1 << (7 - (x % 8));
            }
        }
        buf.extend_from_slice(&row);
    }

    buf
}
