//! Theme palettes, sprite cropping, fade masks, appearance persistence, and waveform geometry
//! matching `App.cs` and `View.xaml`.

use std::fs;
use std::path::Path;

use eframe::egui::{Color32, ColorImage, IconData};
use image::ImageFormat;

/// Total built-in themes (`0..=8` Hashira anime, `9` Classic, `10..=16` ColorHunt).
pub const THEME_COUNT: usize = 17;
/// Number of Hashira anime themes with character banners/portraits (`0..9`).
pub const ANIME_THEME_COUNT: usize = 9;
/// Index of the Classic purple theme.
pub const CLASSIC_THEME_INDEX: usize = 9;
/// Starting index of the 7 non-anime ColorHunt palettes (`10..17`).
pub const COLORHUNT_START_INDEX: usize = 10;

/// Display names for the 17 built-in themes.
pub const THEME_NAMES: [&str; THEME_COUNT] = [
    "Giyu Tomioka",
    "Kyojuro Rengoku",
    "Shinobu Kocho",
    "Tengen Uzui",
    "Mitsuri Kanroji",
    "Muichiro Tokito",
    "Gyomei Himejima",
    "Sanemi Shinazugawa",
    "Obanai Iguro",
    "Classic",
    "Deep Ocean",
    "Sunset Retro",
    "Emerald Forest",
    "Crimson Rose",
    "Midnight Indigo",
    "Cyberpunk Neon",
    "Warm Espresso",
];

/// Element/color labels for each theme and accent swatch.
pub const THEME_ELEMENTS: [&str; THEME_COUNT] = [
    "Water", "Flame", "Insect", "Sound", "Love", "Mist", "Stone", "Wind", "Serpent", "Purple",
    "Cyan", "Amber", "Jade", "Rose", "Cobalt", "Magenta", "Gold",
];

/// Computed brush palette for the active theme and accent selection.
#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub base: Color32,
    pub panel: Color32,
    pub field: Color32,
    pub edge: Color32,
    pub raised: Color32,
    pub accent: Color32,
    pub tint: Color32,
    pub muted: Color32,
    pub selected: Color32,
    pub track: Color32,
    pub gradient_from: Color32,
    pub gradient_to: Color32,
    pub tab_on: Color32,
    pub tab_off: Color32,
    pub tab_label: Color32,
}

type Rgb = [u8; 3];

/// `[base, panel, bright, gradient_from, gradient_to]` per theme (`0..=9` original + `10..=16` ColorHunt).
const PALETTES: [[Rgb; 5]; THEME_COUNT] = [
    [
        [0x08, 0x0F, 0x1D],
        [0x11, 0x1F, 0x34],
        [0x72, 0xD9, 0xFF],
        [0x15, 0x51, 0xBF],
        [0x00, 0x7D, 0xA7],
    ],
    [
        [0x19, 0x0E, 0x10],
        [0x2C, 0x18, 0x1A],
        [0xFF, 0xB3, 0x4F],
        [0xB8, 0x22, 0x28],
        [0xB9, 0x4B, 0x08],
    ],
    [
        [0x12, 0x0F, 0x21],
        [0x23, 0x1B, 0x36],
        [0xD9, 0xAE, 0xFF],
        [0x68, 0x41, 0xB2],
        [0x99, 0x51, 0xB7],
    ],
    [
        [0x18, 0x0E, 0x1A],
        [0x30, 0x19, 0x2A],
        [0xFF, 0xD1, 0x77],
        [0xAD, 0x17, 0x6C],
        [0x9F, 0x5A, 0x10],
    ],
    [
        [0x1C, 0x10, 0x19],
        [0x32, 0x1D, 0x2D],
        [0xFF, 0xA7, 0xCB],
        [0xBB, 0x32, 0x69],
        [0x97, 0x3E, 0x87],
    ],
    [
        [0x08, 0x17, 0x19],
        [0x10, 0x2A, 0x2E],
        [0x8A, 0xED, 0xE7],
        [0x12, 0x65, 0x74],
        [0x00, 0x80, 0x76],
    ],
    [
        [0x16, 0x13, 0x0D],
        [0x2A, 0x25, 0x1C],
        [0xFA, 0xD1, 0x89],
        [0x76, 0x50, 0x30],
        [0x99, 0x64, 0x14],
    ],
    [
        [0x08, 0x17, 0x0F],
        [0x13, 0x29, 0x1D],
        [0x93, 0xF6, 0xAE],
        [0x17, 0x6C, 0x40],
        [0x26, 0x7C, 0x54],
    ],
    [
        [0x0F, 0x10, 0x20],
        [0x1B, 0x1E, 0x36],
        [0xB4, 0xC4, 0xFF],
        [0x41, 0x46, 0xA4],
        [0x67, 0x62, 0xC0],
    ],
    [
        [0x10, 0x10, 0x15],
        [0x1B, 0x1A, 0x22],
        [0xC5, 0xA9, 0xFF],
        [0x72, 0x43, 0xEB],
        [0x91, 0x49, 0xD7],
    ],
    // 10: Deep Ocean — https://colorhunt.co/palette/0b132b1c25413a506b5bc0be
    [
        [0x0B, 0x13, 0x2B],
        [0x1C, 0x25, 0x41],
        [0x5B, 0xC0, 0xBE],
        [0x3A, 0x50, 0x6B],
        [0x2F, 0x8F, 0x9D],
    ],
    // 11: Sunset Retro — https://colorhunt.co/palette/f259125c3e94412b6b211832
    [
        [0x21, 0x18, 0x32],
        [0x2F, 0x20, 0x4D],
        [0xF2, 0x59, 0x12],
        [0xC4, 0x41, 0x0A],
        [0x5C, 0x3E, 0x94],
    ],
    // 12: Emerald Forest — https://colorhunt.co/palette/091413285a48408a71b0e4cc
    [
        [0x09, 0x14, 0x13],
        [0x15, 0x2C, 0x26],
        [0xB0, 0xE4, 0xCC],
        [0x28, 0x5A, 0x48],
        [0x40, 0x8A, 0x71],
    ],
    // 13: Crimson Rose — https://colorhunt.co/palette/3a0519670d2fa53860ef88ad
    [
        [0x1E, 0x05, 0x10],
        [0x3A, 0x05, 0x19],
        [0xEF, 0x88, 0xAD],
        [0x67, 0x0D, 0x2F],
        [0xA5, 0x38, 0x60],
    ],
    // 14: Midnight Indigo — https://colorhunt.co/palette/0915401b2cc17692ffabd2fa
    [
        [0x09, 0x15, 0x40],
        [0x12, 0x21, 0x5C],
        [0x76, 0x92, 0xFF],
        [0x1B, 0x2C, 0xC1],
        [0x4D, 0x6B, 0xFF],
    ],
    // 15: Cyberpunk Neon — https://colorhunt.co/palette/2e0249570a57a91079f806cc
    [
        [0x1A, 0x04, 0x2B],
        [0x2E, 0x02, 0x49],
        [0xF8, 0x06, 0xCC],
        [0x57, 0x0A, 0x57],
        [0xA9, 0x10, 0x79],
    ],
    // 16: Warm Espresso — https://colorhunt.co/palette/29000187431dc87941dbcbbd
    [
        [0x1A, 0x09, 0x08],
        [0x2B, 0x14, 0x10],
        [0xDB, 0xCB, 0xBD],
        [0x87, 0x43, 0x1D],
        [0xC8, 0x79, 0x41],
    ],
];

/// Exact 4-swatch ColorHunt palettes displayed on the non-anime theme cards (`10..=16`).
const COLORHUNT_SWATCHES: [[Rgb; 4]; 7] = [
    [
        [0x0B, 0x13, 0x2B],
        [0x1C, 0x25, 0x41],
        [0x3A, 0x50, 0x6B],
        [0x5B, 0xC0, 0xBE],
    ],
    [
        [0x21, 0x18, 0x32],
        [0x41, 0x2B, 0x6B],
        [0x5C, 0x3E, 0x94],
        [0xF2, 0x59, 0x12],
    ],
    [
        [0x09, 0x14, 0x13],
        [0x28, 0x5A, 0x48],
        [0x40, 0x8A, 0x71],
        [0xB0, 0xE4, 0xCC],
    ],
    [
        [0x3A, 0x05, 0x19],
        [0x67, 0x0D, 0x2F],
        [0xA5, 0x38, 0x60],
        [0xEF, 0x88, 0xAD],
    ],
    [
        [0x09, 0x15, 0x40],
        [0x1B, 0x2C, 0xC1],
        [0x76, 0x92, 0xFF],
        [0xAB, 0xD2, 0xFA],
    ],
    [
        [0x2E, 0x02, 0x49],
        [0x57, 0x0A, 0x57],
        [0xA9, 0x10, 0x79],
        [0xF8, 0x06, 0xCC],
    ],
    [
        [0x29, 0x00, 0x01],
        [0x87, 0x43, 0x1D],
        [0xC8, 0x79, 0x41],
        [0xDB, 0xCB, 0xBD],
    ],
];

const WHITE: Rgb = [255, 255, 255];

const ICO_BYTES: &[u8] = include_bytes!("../../../Lofy.ico");
const SHEET7_BYTES: &[u8] = include_bytes!("../../../sheet7.png");
const BAN0_BYTES: &[u8] = include_bytes!("../../../ban0.png");
const BAN1_BYTES: &[u8] = include_bytes!("../../../ban1.png");
const BAN2_BYTES: &[u8] = include_bytes!("../../../ban2.png");

/// Horizontal opacity gradient stops from `View.xaml:15-26`.
const H_FADE_STOPS: [(f32, f32); 10] = [
    (0.00, 0.0),
    (0.13, 0x57 as f32 / 255.0),
    (0.28, 0x95 as f32 / 255.0),
    (0.40, 0xBC as f32 / 255.0),
    (0.55, 0xE1 as f32 / 255.0),
    (0.67, 1.0),
    (0.81, 1.0),
    (0.91, 0x63 as f32 / 255.0),
    (0.99, 0x03 as f32 / 255.0),
    (1.00, 0.0),
];

/// Vertical opacity gradient stops from `View.xaml:30-42`.
const V_FADE_STOPS: [(f32, f32); 11] = [
    (0.0000, 0.0),
    (0.1876, 0.0),
    (0.2706, 0x90 as f32 / 255.0),
    (0.3728, 1.0),
    (0.5412, 1.0),
    (0.6495, 0xD9 as f32 / 255.0),
    (0.7938, 0x7D as f32 / 255.0),
    (0.8670, 0x6A as f32 / 255.0),
    (0.9120, 0x50 as f32 / 255.0),
    (0.9640, 0x1B as f32 / 255.0),
    (1.0000, 0.0),
];

fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn rgba(c: Rgb, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], a)
}

fn blend_rgb(a: Rgb, b: Rgb, t: f64) -> Rgb {
    [
        (a[0] as f64 * (1.0 - t) + b[0] as f64 * t).clamp(0.0, 255.0) as u8,
        (a[1] as f64 * (1.0 - t) + b[1] as f64 * t).clamp(0.0, 255.0) as u8,
        (a[2] as f64 * (1.0 - t) + b[2] as f64 * t).clamp(0.0, 255.0) as u8,
    ]
}

/// Computes the full `ThemePalette` for `theme` (`0..=16`) and `accent` (`< 0` matches `theme`).
pub fn compute_palette(theme: usize, accent: i32) -> ThemePalette {
    let theme = theme.min(THEME_COUNT - 1);
    let accent_idx = if accent < 0 {
        theme
    } else {
        (accent as usize).min(THEME_COUNT - 1)
    };

    let bg = PALETTES[theme];
    let a = PALETTES[accent_idx];
    let base_rgb = bg[0];
    let panel_rgb = bg[1];
    let bright_rgb = a[2];

    let (field_a, tab_off_a, tab_on_a) = if theme >= ANIME_THEME_COUNT {
        (255, 255, 255)
    } else {
        (132, 166, 204)
    };

    ThemePalette {
        base: rgb(base_rgb),
        panel: rgb(panel_rgb),
        field: rgba(blend_rgb(base_rgb, panel_rgb, 0.2), field_a),
        edge: rgb(blend_rgb(panel_rgb, bright_rgb, 0.16)),
        raised: rgb(blend_rgb(panel_rgb, WHITE, 0.072)),
        accent: rgb(bright_rgb),
        tint: rgb(blend_rgb(panel_rgb, bright_rgb, 0.19)),
        muted: rgb(blend_rgb(panel_rgb, WHITE, 0.69)),
        selected: rgb(blend_rgb(bright_rgb, WHITE, 0.55)),
        track: rgb(blend_rgb(panel_rgb, bright_rgb, 0.15)),
        gradient_from: rgb(a[3]),
        gradient_to: rgb(a[4]),
        tab_on: rgba(blend_rgb(panel_rgb, bright_rgb, 0.24), tab_on_a),
        tab_off: rgba(blend_rgb(panel_rgb, WHITE, 0.072), tab_off_a),
        tab_label: rgb(blend_rgb(panel_rgb, WHITE, 0.84)),
    }
}

/// Returns the accent swatch color for theme index `idx` (clamped to `0..=16`).
pub fn theme_swatch_color(idx: usize) -> Color32 {
    rgb(PALETTES[idx.min(THEME_COUNT - 1)][2])
}

/// Returns the panel background color for theme index `idx` (clamped to `0..=16`).
pub fn theme_panel_color(idx: usize) -> Color32 {
    rgb(PALETTES[idx.min(THEME_COUNT - 1)][1])
}

/// Returns the exact 4 ColorHunt hex colors for non-anime themes `10..=16`.
pub fn colorhunt_swatches(theme_idx: usize) -> Option<[Color32; 4]> {
    let offset = theme_idx.checked_sub(COLORHUNT_START_INDEX)?;
    let group = COLORHUNT_SWATCHES.get(offset)?;
    Some([rgb(group[0]), rgb(group[1]), rgb(group[2]), rgb(group[3])])
}

/// Loads `(theme, accent)` from `path`, falling back to `(0, -1)` if missing or invalid.
pub fn load_appearance(path: &Path) -> (usize, i32) {
    let Ok(raw) = fs::read_to_string(path) else {
        return (0, -1);
    };
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    let Some((t_str, a_str)) = trimmed.split_once(',') else {
        return (0, -1);
    };
    if a_str.contains(',') {
        return (0, -1);
    }
    let (Ok(t), Ok(a)) = (t_str.trim().parse::<i32>(), a_str.trim().parse::<i32>()) else {
        return (0, -1);
    };
    let max_idx = (THEME_COUNT - 1) as i32;
    if (0..=max_idx).contains(&t) && (-1..=max_idx).contains(&a) {
        (t as usize, a)
    } else {
        (0, -1)
    }
}

/// Atomically persists `{theme},{accent}` to `path`, creating parent directories as needed.
pub fn save_appearance(path: &Path, theme: usize, accent: i32) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    lofy_core::atomic_write(path, &format!("{theme},{accent}")).map_err(|e| e.to_string())
}

/// Decodes the 32x32 RGBA frame from the embedded `Lofy.ico`.
pub fn load_window_icon() -> Option<IconData> {
    if let Some(icon) = extract_ico_png_frame(ICO_BYTES, 32, 32) {
        return Some(icon);
    }
    let img = image::load_from_memory_with_format(ICO_BYTES, ImageFormat::Ico).ok()?;
    let resized = if img.width() == 32 && img.height() == 32 {
        img
    } else {
        img.resize_exact(32, 32, image::imageops::FilterType::Lanczos3)
    };
    let rgba = resized.into_rgba8();
    let (width, height) = rgba.dimensions();
    Some(IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}

fn extract_ico_png_frame(ico: &[u8], target_w: u32, target_h: u32) -> Option<IconData> {
    if ico.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    for i in 0..count {
        let off = 6usize.checked_add(i.checked_mul(16)?)?;
        let entry = ico.get(off..off + 16)?;
        let w = if entry[0] == 0 { 256 } else { entry[0] as u32 };
        let h = if entry[1] == 0 { 256 } else { entry[1] as u32 };
        if w != target_w || h != target_h {
            continue;
        }
        let size = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
        let data_off = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
        let end = data_off.checked_add(size)?;
        let frame = ico.get(data_off..end)?;
        if frame.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
            let rgba = image::load_from_memory_with_format(frame, ImageFormat::Png)
                .ok()?
                .into_rgba8();
            let (width, height) = rgba.dimensions();
            return Some(IconData {
                rgba: rgba.into_raw(),
                width,
                height,
            });
        }
    }
    None
}

fn crop_sprite(bytes: &[u8], col: u32, row: u32, cols: u32, rows: u32) -> Option<image::RgbaImage> {
    let img = image::load_from_memory_with_format(bytes, ImageFormat::Png).ok()?;
    let cw = img.width().checked_div(cols)?;
    let ch = img.height().checked_div(rows)?;
    let w = cw.checked_sub(10)?;
    let h = ch.checked_sub(10)?;
    if w == 0 || h == 0 {
        return None;
    }
    let x = cw.checked_mul(col)?.checked_add(5)?;
    let y = ch.checked_mul(row)?.checked_add(5)?;
    if x.checked_add(w)? > img.width() || y.checked_add(h)? > img.height() {
        return None;
    }
    Some(img.crop_imm(x, y, w, h).into_rgba8())
}

/// Crops the portrait for theme `0..9` from `sheet7.png` (3x3 grid, 5px inset per side).
pub fn crop_portrait(theme_idx: usize) -> Option<ColorImage> {
    if theme_idx >= 9 {
        return None;
    }
    let col = (theme_idx % 3) as u32;
    let row = (theme_idx / 3) as u32;
    let rgba = crop_sprite(SHEET7_BYTES, col, row, 3, 3)?;
    let (w, h) = rgba.dimensions();
    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        &rgba.into_raw(),
    ))
}

fn eval_gradient(stops: &[(f32, f32)], t: f32) -> f32 {
    if stops.is_empty() {
        return 1.0;
    }
    if t <= stops[0].0 {
        return stops[0].1;
    }
    let last = stops.len() - 1;
    if t >= stops[last].0 {
        return stops[last].1;
    }
    for win in stops.windows(2) {
        let (t0, a0) = win[0];
        let (t1, a1) = win[1];
        if t <= t1 {
            let span = t1 - t0;
            let frac = if span > 0.0 { (t - t0) / span } else { 0.0 };
            return a0 + (a1 - a0) * frac;
        }
    }
    stops[last].1
}

/// Crops the banner for theme `0..9` from `ban{theme/3}.png` (1x3 grid, 5px inset)
/// and bakes the `View.xaml` horizontal + vertical opacity masks into the alpha channel.
pub fn crop_banner(theme_idx: usize) -> Option<ColorImage> {
    let bytes = match theme_idx / 3 {
        0 => BAN0_BYTES,
        1 => BAN1_BYTES,
        2 => BAN2_BYTES,
        _ => return None,
    };
    let row = (theme_idx % 3) as u32;
    let mut rgba = crop_sprite(bytes, 0, row, 1, 3)?;
    let (w, h) = rgba.dimensions();

    let x_masks: Vec<f32> = (0..w)
        .map(|x| {
            let u = if w > 1 {
                x as f32 / (w - 1) as f32
            } else {
                0.5
            };
            eval_gradient(&H_FADE_STOPS, u)
        })
        .collect();

    for y in 0..h {
        let v = if h > 1 {
            y as f32 / (h - 1) as f32
        } else {
            0.5
        };
        let y_mask = eval_gradient(&V_FADE_STOPS, v);
        for x in 0..w {
            let mask = x_masks[x as usize] * y_mask;
            let pixel = rgba.get_pixel_mut(x, y);
            pixel.0[3] = ((pixel.0[3] as f32) * mask).round().clamp(0.0, 255.0) as u8;
        }
    }

    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        &rgba.into_raw(),
    ))
}

/// Returns the 59 Classic-theme waveform bar geometries `(left, top, height, opacity)`.
pub fn waveform_bars() -> Vec<(f32, f32, f32, f32)> {
    let mut bars = Vec::with_capacity(59);
    for n in 0..59 {
        let nf = n as f64;
        let t = nf / 58.0;
        let sin_pi_t = (std::f64::consts::PI * t).sin();
        let cos_term = (10.0 * t + 0.3).cos();
        let height = 3.0
            + sin_pi_t.max(0.0).powf(1.4)
                * (14.0 + 48.0 * cos_term * cos_term)
                * (0.72 + 0.28 * (nf * 2.5).cos());
        let opacity = 0.2 + 0.75 * sin_pi_t;
        let left = 4.0 * nf;
        let top = 42.0 - height / 2.0 + 5.0 * (t * 10.0).sin();
        bars.push((left as f32, top as f32, height as f32, opacity as f32));
    }
    bars
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_path(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("lofy_themes_test_{}_{}", std::process::id(), name));
        let _ = fs::create_dir_all(&dir);
        dir.join("appearance.txt")
    }

    #[test]
    fn compute_palette_matches_classic_and_hashira_alphas() {
        let classic = compute_palette(9, -1);
        assert_eq!(classic.base, Color32::from_rgb(0x10, 0x10, 0x15));
        assert_eq!(classic.panel, Color32::from_rgb(0x1B, 0x1A, 0x22));
        assert_eq!(classic.accent, Color32::from_rgb(0xC5, 0xA9, 0xFF));
        assert_eq!(classic.gradient_from, Color32::from_rgb(0x72, 0x43, 0xEB));
        assert_eq!(classic.gradient_to, Color32::from_rgb(0x91, 0x49, 0xD7));
        assert_eq!(classic.field.a(), 255);
        assert_eq!(classic.tab_off.a(), 255);
        assert_eq!(classic.tab_on.a(), 255);

        let giyu = compute_palette(0, 1);
        assert_eq!(giyu.base, Color32::from_rgb(0x08, 0x0F, 0x1D));
        assert_eq!(giyu.panel, Color32::from_rgb(0x11, 0x1F, 0x34));
        assert_eq!(giyu.accent, Color32::from_rgb(0xFF, 0xB3, 0x4F));
        assert_eq!(giyu.field.a(), 132);
        assert_eq!(giyu.tab_off.a(), 166);
        assert_eq!(giyu.tab_on.a(), 204);

        let clamped = compute_palette(99, -5);
        assert_eq!(clamped.base, Color32::from_rgb(0x1A, 0x09, 0x08));
        assert_eq!(clamped.accent, Color32::from_rgb(0xDB, 0xCB, 0xBD));

        let ocean = compute_palette(10, -1);
        assert_eq!(ocean.base, Color32::from_rgb(0x0B, 0x13, 0x2B));
        assert_eq!(ocean.panel, Color32::from_rgb(0x1C, 0x25, 0x41));
        assert_eq!(ocean.accent, Color32::from_rgb(0x5B, 0xC0, 0xBE));
        assert_eq!(ocean.field.a(), 255);
        assert_eq!(ocean.tab_off.a(), 255);
        assert_eq!(ocean.tab_on.a(), 255);

        assert!(colorhunt_swatches(0).is_none());
        assert!(colorhunt_swatches(9).is_none());
        assert_eq!(
            colorhunt_swatches(10).unwrap()[3],
            Color32::from_rgb(0x5B, 0xC0, 0xBE)
        );
        assert_eq!(
            colorhunt_swatches(16).unwrap()[0],
            Color32::from_rgb(0x29, 0x00, 0x01)
        );
        assert!(colorhunt_swatches(17).is_none());
    }

    #[test]
    fn save_and_load_appearance_round_trip_and_validation() {
        let path = temp_path("round_trip");
        assert_eq!(load_appearance(&path), (0, -1));

        save_appearance(&path, 4, 7).expect("save appearance");
        assert_eq!(load_appearance(&path), (4, 7));

        save_appearance(&path, 16, 12).expect("save colorhunt appearance");
        assert_eq!(load_appearance(&path), (16, 12));

        fs::write(&path, "17,0").expect("write out of range");
        assert_eq!(load_appearance(&path), (0, -1));

        fs::write(&path, "2,-2").expect("write invalid accent");
        assert_eq!(load_appearance(&path), (0, -1));

        fs::write(&path, "bad").expect("write garbage");
        assert_eq!(load_appearance(&path), (0, -1));

        if let Some(parent) = path.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn load_window_icon_returns_32x32_rgba() {
        let icon = load_window_icon().expect("window icon");
        assert_eq!(icon.width, 32);
        assert_eq!(icon.height, 32);
        assert_eq!(icon.rgba.len(), 32 * 32 * 4);
    }

    #[test]
    fn crop_portrait_extracts_inset_tile() {
        let portrait = crop_portrait(0).expect("portrait 0");
        assert_eq!(portrait.size, [408, 408]);
        assert!(crop_portrait(9).is_none());
    }

    #[test]
    fn crop_banner_extracts_faded_banner_and_none_for_classic() {
        let banner = crop_banner(0).expect("banner 0");
        assert_eq!(banner.size, [1526, 331]);
        assert_eq!(banner.pixels[0].a(), 0);
        let center_right =
            banner.pixels[(banner.size[1] / 2) * banner.size[0] + (banner.size[0] * 3 / 4)];
        assert!(center_right.a() > 200);
        assert!(crop_banner(9).is_none());
    }

    #[test]
    fn waveform_bars_has_59_valid_bars() {
        let bars = waveform_bars();
        assert_eq!(bars.len(), 59);
        assert!((bars[0].0 - 0.0).abs() < 1e-5);
        assert!((bars[0].2 - 3.0).abs() < 1e-5);
        assert!((bars[0].3 - 0.2).abs() < 1e-5);
        assert!((bars[58].0 - 232.0).abs() < 1e-4);
    }
}
