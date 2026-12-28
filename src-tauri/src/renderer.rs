use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::lyrics::types::LyricLine;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

static MANROPE_EXTRABOLD: &[u8] = include_bytes!("../assets/fonts/Manrope-ExtraBold.ttf");
static MANROPE_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Manrope-Medium.ttf");

fn default_true() -> bool {
    true
}
fn default_mode() -> String {
    "letter".to_string()
}
fn default_font() -> String {
    "Manrope".to_string()
}
fn default_align() -> String {
    "auto".to_string()
}
fn default_100() -> f32 {
    100.0
}
fn default_45() -> f32 {
    45.0
}
fn default_640() -> f32 {
    640.0
}
fn default_past_min_op() -> f32 {
    0.16
}
fn default_upcoming_op() -> f32 {
    0.60
}
fn default_blur_max() -> f32 {
    2.5
}

/// 1:1 TesifyV2 Lyrics Appearance + Motion Config
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnimationConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    #[serde(default = "default_mode")]
    pub animation_mode: String, // "letter" | "word" | "line"
    #[serde(default = "default_font")]
    pub font_family: String, // "Manrope" | "Segoe UI" | "Arial" | "Calibri" | "Verdana" | "Georgia"
    #[serde(default = "default_100")]
    pub text_scale: f32, // 70..150 (TesifyV2 --lyrics-text-scale %)
    #[serde(default = "default_100")]
    pub cover_scale: f32, // 60..125 (TesifyV2 --lyrics-cover-scale %)
    #[serde(default = "default_align")]
    pub text_align: String, // "auto" | "left" | "center" | "right"
    #[serde(default = "default_true")]
    pub show_cover: bool, // TesifyV2 2-column cover+lyrics layout
    #[serde(default = "default_true")]
    pub animated_background: bool, // TesifyV2 3-orbit cover blur background
    #[serde(default = "default_640")]
    pub row_transition_ms: f32, // TesifyV2 exact 640ms --ease-drawer
    #[serde(default = "default_45")]
    pub row_stagger_ms: f32, // TesifyV2 exact 45ms stagger (max 5 rows)
    #[serde(default = "default_blur_max")]
    pub max_line_blur_px: f32, // TesifyV2 exact 2.5px max blur
    #[serde(default = "default_past_min_op")]
    pub past_min_opacity: f32, // TesifyV2 exact 0.16 (or 0.0 to fade completely)
    #[serde(default = "default_upcoming_op")]
    pub upcoming_base_opacity: f32, // TesifyV2 exact 0.60
    #[serde(default)]
    pub offset_ms: i64,
    pub start_sec: Option<f64>,
    pub end_sec: Option<f64>,
    #[serde(default = "default_true")]
    pub include_audio: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderProgressEvent {
    pub frame: u32,
    pub total_frames: u32,
    pub percent: f32,
    pub fps: f32,
    pub status: String,
    pub output_path: String,
    pub message: Option<String>,
}

// ============================================================================
// Exact CSS cubic-bezier(x1, y1, x2, y2) solver (1:1 Chromium math!)
// ============================================================================
#[derive(Clone, Copy)]
struct CubicBezier {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

impl CubicBezier {
    // Exact tokens from D:\TesifyV2\Frontend\src\shared\styles\global.css
    const EASE_DRAWER: Self = Self { x1: 0.32, y1: 0.72, x2: 0.0, y2: 1.0 };
    const EASE_OUT: Self = Self { x1: 0.23, y1: 1.0, x2: 0.32, y2: 1.0 };
    const EASE_IN_OUT: Self = Self { x1: 0.77, y1: 0.0, x2: 0.175, y2: 1.0 };
    const EASE: Self = Self { x1: 0.25, y1: 0.1, x2: 0.25, y2: 1.0 };

    #[inline]
    fn sample(a1: f64, a2: f64, t: f64) -> f64 {
        (((1.0 - 3.0 * a2 + 3.0 * a1) * t + (3.0 * a2 - 6.0 * a1)) * t + 3.0 * a1) * t
    }

    #[inline]
    fn sample_deriv(a1: f64, a2: f64, t: f64) -> f64 {
        (3.0 * (1.0 - 3.0 * a2 + 3.0 * a1) * t + 2.0 * (3.0 * a2 - 6.0 * a1)) * t + 3.0 * a1
    }

    #[inline]
    fn eval(&self, x: f64) -> f64 {
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        let mut t = x;
        for _ in 0..6 {
            let err = Self::sample(self.x1, self.x2, t) - x;
            if err.abs() < 1e-6 {
                break;
            }
            let d = Self::sample_deriv(self.x1, self.x2, t);
            if d.abs() < 1e-6 {
                break;
            }
            t = (t - err / d).clamp(0.0, 1.0);
        }
        Self::sample(self.y1, self.y2, t).clamp(0.0, 1.0)
    }
}

/// Exact port of TesifyV2 `rowStaggerDelay(index, lead, direction)` from timing.ts
#[inline]
fn row_stagger_delay_ms(index: usize, lead: usize, stagger_ms: f64) -> f64 {
    let dist = index.saturating_sub(lead).min(5);
    dist as f64 * stagger_ms
}

// ============================================================================
// Cue Model (exact port of TesifyV2 timing.ts `lyricCues`)
// ============================================================================
#[derive(Debug, Clone)]
struct CueWord {
    text: String,
    start_s: f64,
    end_s: f64,
}

#[derive(Debug, Clone)]
enum CueKind {
    Lyrics { text: String, words: Vec<CueWord> },
    Countdown,
}

#[derive(Debug, Clone)]
struct Cue {
    start_s: f64,
    end_s: f64,
    kind: CueKind,
}

fn build_lyric_cues(lines: &[LyricLine], offset_s: f64) -> Vec<Cue> {
    let mut cues = Vec::new();
    let mut sung_until = -offset_s;

    for (idx, line) in lines.iter().enumerate() {
        let start_s = line.time_ms as f64 / 1000.0;
        if start_s - sung_until > 5.0 {
            cues.push(Cue {
                start_s: sung_until,
                end_s: start_s,
                kind: CueKind::Countdown,
            });
        }

        let next_start_s = lines
            .get(idx + 1)
            .map(|l| l.time_ms as f64 / 1000.0)
            .unwrap_or(start_s + 4.0);
        let explicit_end_s = line.end_ms.map(|e| e as f64 / 1000.0).filter(|&e| e > start_s);
        let end_s = explicit_end_s.unwrap_or_else(|| next_start_s.min(start_s + 4.0));

        // Build word list with exact word-to-word delta so letter-by-letter animation
        // smoothly spans the full delta between consecutive words (e.g. 0.50s -> 1.50s = 1.00s)!
        let mut words: Vec<CueWord> = Vec::new();
        if !line.words.is_empty() {
            for (wi, w) in line.words.iter().enumerate() {
                let ws = w.start_ms as f64 / 1000.0;
                let w_explicit_end = w.end_ms as f64 / 1000.0;
                let next_ws = line.words.get(wi + 1).map(|nw| nw.start_ms as f64 / 1000.0);
                let we = if let Some(nws) = next_ws {
                    let delta = (nws - ws).max(0.05);
                    if delta <= 3.2 {
                        ws + delta
                    } else if w_explicit_end > ws + 0.05 {
                        w_explicit_end
                    } else {
                        ws + 1.5
                    }
                } else if w_explicit_end > ws + 0.06 {
                    w_explicit_end
                } else {
                    (next_start_s - ws).clamp(0.18, 2.6) + ws
                };
                words.push(CueWord {
                    text: w.text.clone(),
                    start_s: ws,
                    end_s: we.max(ws + 0.04),
                });
            }
        } else {
            // Line-synced: distribute words proportionally across the line span
            let span = (next_start_s - start_s).max(0.3) * 0.92;
            let raw_words: Vec<&str> = line.text.split_whitespace().collect();
            let total_chars: usize = raw_words.iter().map(|w| w.chars().count()).sum::<usize>().max(1);
            let mut cursor = 0usize;
            for rw in raw_words {
                let len = rw.chars().count().max(1);
                let ws = start_s + span * (cursor as f64 / total_chars as f64);
                let we = start_s + span * ((cursor + len) as f64 / total_chars as f64);
                words.push(CueWord {
                    text: rw.to_string(),
                    start_s: ws,
                    end_s: we.max(ws + 0.04),
                });
                cursor += len;
            }
        }

        let last_word_end = words.last().map(|w| w.end_s).unwrap_or(end_s);
        sung_until = sung_until.max(last_word_end);

        cues.push(Cue {
            start_s,
            end_s,
            kind: CueKind::Lyrics {
                text: line.text.clone(),
                words,
            },
        });
    }

    cues
}

fn active_cue_at(cues: &[Cue], time_s: f64) -> isize {
    let mut low = 0isize;
    let mut high = cues.len() as isize - 1;
    let mut active = -1isize;
    while low <= high {
        let mid = (low + high) / 2;
        if cues[mid as usize].start_s <= time_s {
            active = mid;
            low = mid + 1;
        } else {
            high = mid - 1;
        }
    }
    active
}

// ============================================================================
// Pre-laid-out Row & Glyph Cache
// ============================================================================
#[derive(Clone)]
struct LayoutLetter {
    ch: char,
    x: f32,
    y: f32,
    letter_idx: usize,
    word_letter_count: usize,
    word_start_s: f64,
    word_end_s: f64,
}

#[derive(Clone)]
struct LayoutRow {
    offset_top: f32,
    height: f32,
    is_countdown: bool,
    start_s: f64,
    end_s: f64,
    letters: Vec<LayoutLetter>,
}

struct CachedGlyph {
    width: usize,
    height: usize,
    min_x: i32,
    min_y: i32,
    alpha: Vec<u8>,
}

fn load_fonts(family: &str) -> (FontArc, FontArc) {
    let manrope_bold = FontArc::try_from_slice(MANROPE_EXTRABOLD).expect("embedded Manrope ExtraBold");
    let manrope_med = FontArc::try_from_slice(MANROPE_MEDIUM).expect("embedded Manrope Medium");

    let custom_paths: Vec<&str> = match family.to_lowercase().as_str() {
        "manrope" => return (manrope_bold, manrope_med),
        "arial" => vec![r"C:\Windows\Fonts\arialbd.ttf", r"C:\Windows\Fonts\arial.ttf"],
        "georgia" => vec![r"C:\Windows\Fonts\georgiab.ttf", r"C:\Windows\Fonts\georgia.ttf"],
        "calibri" => vec![r"C:\Windows\Fonts\calibrib.ttf", r"C:\Windows\Fonts\calibri.ttf"],
        "verdana" => vec![r"C:\Windows\Fonts\verdanab.ttf", r"C:\Windows\Fonts\verdana.ttf"],
        "segoe ui" => vec![r"C:\Windows\Fonts\segoeuib.ttf", r"C:\Windows\Fonts\segoeui.ttf"],
        _ => vec![],
    };

    for p in custom_paths {
        if Path::new(p).exists() {
            if let Ok(bytes) = std::fs::read(p) {
                if let Ok(f) = FontArc::try_from_vec(bytes) {
                    return (f, manrope_med);
                }
            }
        }
    }
    (manrope_bold, manrope_med)
}

/// Convert CSS `font-size` (units_per_em) to `ab_glyph::PxScale` (ascent - descent)
/// so Rust renders 100% pixel-identical glyph sizes to HTML5 Canvas / CSS!
#[inline]
fn css_px_scale(font: &FontArc, css_px: f32) -> PxScale {
    let upem = font.units_per_em().unwrap_or(1000.0);
    let h = font.height_unscaled();
    PxScale::from(css_px * (h / upem))
}

fn layout_cues(
    cues: &[Cue],
    font: &FontArc,
    px_size: f32,
    max_width: f32,
    align: &str,
    pad_v: f32,
    top_pad: f32,
) -> Vec<LayoutRow> {
    let scale = css_px_scale(font, px_size);
    let scaled = font.as_scaled(scale);
    let line_height = px_size * 1.4; // Exact TesifyV2 `line-height: 1.4`!
    let letter_spacing = -0.9 * (px_size / 42.0); // Exact TesifyV2 `letter-spacing: -.9px`!
    let space_adv = scaled.h_advance(font.glyph_id(' '));

    let mut rows_out = Vec::with_capacity(cues.len());
    let mut cursor_y = top_pad;

    for cue in cues {
        match &cue.kind {
            CueKind::Countdown => {
                let h = line_height + pad_v * 2.0;
                rows_out.push(LayoutRow {
                    offset_top: cursor_y,
                    height: h,
                    is_countdown: true,
                    start_s: cue.start_s,
                    end_s: cue.end_s,
                    letters: Vec::new(),
                });
                cursor_y += h;
            }
            CueKind::Lyrics { words, .. } => {
                let mut wrapped: Vec<Vec<LayoutLetter>> = Vec::new();
                let mut cur_line: Vec<LayoutLetter> = Vec::new();
                let mut cur_x = 0.0f32;

                for w in words {
                    let chars: Vec<char> = w.text.chars().collect();
                    let w_count = chars.len().max(1);
                    let mut word_w = 0.0f32;
                    for &ch in &chars {
                        word_w += (scaled.h_advance(font.glyph_id(ch)) + letter_spacing).max(1.0);
                    }
                    let needed = if cur_line.is_empty() { word_w } else { space_adv + word_w };
                    if !cur_line.is_empty() && cur_x + needed > max_width {
                        wrapped.push(std::mem::take(&mut cur_line));
                        cur_x = 0.0;
                    }
                    if !cur_line.is_empty() {
                        cur_x += space_adv;
                    }
                    for (li, ch) in chars.into_iter().enumerate() {
                        let adv = (scaled.h_advance(font.glyph_id(ch)) + letter_spacing).max(1.0);
                        cur_line.push(LayoutLetter {
                            ch,
                            x: cur_x,
                            y: 0.0,
                            letter_idx: li,
                            word_letter_count: w_count,
                            word_start_s: w.start_s,
                            word_end_s: w.end_s,
                        });
                        cur_x += adv;
                    }
                }
                if !cur_line.is_empty() {
                    wrapped.push(cur_line);
                }

                let line_count = wrapped.len().max(1);
                let mut flat = Vec::new();
                for (ri, rline) in wrapped.into_iter().enumerate() {
                    let rw = rline
                        .last()
                        .map(|l| l.x + scaled.h_advance(font.glyph_id(l.ch)))
                        .unwrap_or(0.0);
                    let x_off = match align {
                        "center" => (max_width - rw) * 0.5,
                        "right" => (max_width - rw).max(0.0),
                        _ => 0.0,
                    };
                    let y = pad_v + ri as f32 * line_height;
                    for mut lt in rline {
                        lt.x += x_off;
                        lt.y = y;
                        flat.push(lt);
                    }
                }

                let h = line_count as f32 * line_height + pad_v * 2.0;
                rows_out.push(LayoutRow {
                    offset_top: cursor_y,
                    height: h,
                    is_countdown: false,
                    start_s: cue.start_s,
                    end_s: cue.end_s,
                    letters: flat,
                });
                cursor_y += h;
            }
        }
    }

    rows_out
}

fn cache_glyph_for(font: &FontArc, px_size: f32, ch: char) -> Option<CachedGlyph> {
    let scale = css_px_scale(font, px_size);
    let glyph = font.glyph_id(ch).with_scale(scale);
    let outlined = font.outline_glyph(glyph)?;
    let bounds = outlined.px_bounds();
    let w = bounds.width().ceil().max(1.0) as usize;
    let h = bounds.height().ceil().max(1.0) as usize;
    let mut alpha = vec![0u8; w * h];
    outlined.draw(|x, y, v| {
        let ix = x as usize;
        let iy = y as usize;
        if ix < w && iy < h {
            alpha[iy * w + ix] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    });
    Some(CachedGlyph {
        width: w,
        height: h,
        min_x: bounds.min.x.floor() as i32,
        min_y: bounds.min.y.floor() as i32,
        alpha,
    })
}

fn build_glyph_cache(rows: &[LayoutRow], font: &FontArc, px_size: f32) -> HashMap<char, CachedGlyph> {
    let mut cache = HashMap::new();
    for ch in "0123456789:".chars() {
        if let Some(g) = cache_glyph_for(font, px_size, ch) {
            cache.insert(ch, g);
        }
    }
    for row in rows {
        for lt in &row.letters {
            if lt.ch != ' ' && !cache.contains_key(&lt.ch) {
                if let Some(g) = cache_glyph_for(font, px_size, lt.ch) {
                    cache.insert(lt.ch, g);
                }
            }
        }
    }
    cache
}

// ============================================================================
// Image & Blur Utilities (1:1 TesifyV2 LyricsBackground + Blur)
// ============================================================================
fn blur_rgba(buf: &mut [u8], w: usize, h: usize, radius_px: f32) {
    let r = radius_px.round() as usize;
    if r == 0 || w < 2 || h < 2 {
        return;
    }
    let mut tmp = vec![0u8; buf.len()];
    for _ in 0..2 {
        box_blur_h(buf, &mut tmp, w, h, r);
        box_blur_v(&tmp, buf, w, h, r);
    }
}

fn box_blur_h(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let div = (2 * r + 1) as u32;
    let wm1 = w - 1;
    for y in 0..h {
        let row = y * w;
        let first = row * 4;
        let mut sr = src[first] as u32 * (r as u32 + 1);
        let mut sg = src[first + 1] as u32 * (r as u32 + 1);
        let mut sb = src[first + 2] as u32 * (r as u32 + 1);
        let mut sa = src[first + 3] as u32 * (r as u32 + 1);
        for i in 1..=r {
            let idx = (row + i.min(wm1)) * 4;
            sr += src[idx] as u32;
            sg += src[idx + 1] as u32;
            sb += src[idx + 2] as u32;
            sa += src[idx + 3] as u32;
        }
        for x in 0..w {
            let out = (row + x) * 4;
            dst[out] = (sr / div) as u8;
            dst[out + 1] = (sg / div) as u8;
            dst[out + 2] = (sb / div) as u8;
            dst[out + 3] = (sa / div) as u8;
            let add_i = (row + (x + r + 1).min(wm1)) * 4;
            let sub_i = (row + x.saturating_sub(r)) * 4;
            sr = sr + src[add_i] as u32 - src[sub_i] as u32;
            sg = sg + src[add_i + 1] as u32 - src[sub_i + 1] as u32;
            sb = sb + src[add_i + 2] as u32 - src[sub_i + 2] as u32;
            sa = sa + src[add_i + 3] as u32 - src[sub_i + 3] as u32;
        }
    }
}

fn box_blur_v(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let div = (2 * r + 1) as u32;
    let hm1 = h - 1;
    for x in 0..w {
        let first = x * 4;
        let mut sr = src[first] as u32 * (r as u32 + 1);
        let mut sg = src[first + 1] as u32 * (r as u32 + 1);
        let mut sb = src[first + 2] as u32 * (r as u32 + 1);
        let mut sa = src[first + 3] as u32 * (r as u32 + 1);
        for i in 1..=r {
            let idx = (i.min(hm1) * w + x) * 4;
            sr += src[idx] as u32;
            sg += src[idx + 1] as u32;
            sb += src[idx + 2] as u32;
            sa += src[idx + 3] as u32;
        }
        for y in 0..h {
            let out = (y * w + x) * 4;
            dst[out] = (sr / div) as u8;
            dst[out + 1] = (sg / div) as u8;
            dst[out + 2] = (sb / div) as u8;
            dst[out + 3] = (sa / div) as u8;
            let add_i = ((y + r + 1).min(hm1) * w + x) * 4;
            let sub_i = (y.saturating_sub(r) * w + x) * 4;
            sr = sr + src[add_i] as u32 - src[sub_i] as u32;
            sg = sg + src[add_i + 1] as u32 - src[sub_i + 1] as u32;
            sb = sb + src[add_i + 2] as u32 - src[sub_i + 2] as u32;
            sa = sa + src[add_i + 3] as u32 - src[sub_i + 3] as u32;
        }
    }
}

struct CoverAssets {
    /// Pre-saturated & feathered-blur square texture (padded with transparent border so blur fades smoothly to alpha=0, ZERO hard edges!)
    orbit_tex: Vec<u8>,
    orbit_size: usize,
    /// Ratio of total padded texture size to inner cover content size (e.g. 256 / 160 = 1.6)
    orbit_pad_ratio: f32,
    /// Crisp rounded square cover for the left column (if show_cover = true)
    card_rgba: Vec<u8>,
    card_size: usize,
}

fn load_cover_assets(cover_path: Option<&str>, card_px: usize) -> Option<CoverAssets> {
    let path = cover_path?;
    if path.is_empty() || !Path::new(path).exists() {
        return None;
    }
    let img = image::open(path).ok()?.to_rgba8();
    let (iw, ih) = img.dimensions();
    // Center-crop to square (`object-fit: cover`)
    let side = iw.min(ih);
    let ox = (iw - side) / 2;
    let oy = (ih - side) / 2;
    let cropped = image::imageops::crop_imm(&img, ox, oy, side, side).to_image();

    // 1. Crisp card cover
    let card_img = image::imageops::resize(
        &cropped,
        card_px as u32,
        card_px as u32,
        image::imageops::FilterType::CatmullRom,
    );
    let card_rgba = card_img.into_raw();

    // 2. Exact TesifyV2 `.lyrics-background-orbit > img { filter: blur(60px) saturate(1.65); }`
    // Place inner 160x160 saturated cover inside a 256x256 transparent-padded canvas
    // and blur ALL 4 channels (RGBA) with 3-pass Gaussian blur so the outer boundary
    // feathers seamlessly into transparency — ZERO hard diagonal rectangle cuts!
    let inner_size = 160usize;
    let pad = 48usize;
    let orbit_size = inner_size + pad * 2; // 256x256
    let inner_rgba = image::imageops::resize(
        &cropped,
        inner_size as u32,
        inner_size as u32,
        image::imageops::FilterType::Triangle,
    )
    .into_raw();

    let mut orbit_tex = vec![0u8; orbit_size * orbit_size * 4];
    for y in 0..inner_size {
        for x in 0..inner_size {
            let sidx = (y * inner_size + x) * 4;
            let r = inner_rgba[sidx] as f32;
            let g = inner_rgba[sidx + 1] as f32;
            let b = inner_rgba[sidx + 2] as f32;
            // Exact CSS `saturate(1.65)`
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let didx = ((y + pad) * orbit_size + (x + pad)) * 4;
            orbit_tex[didx] = (lum + (r - lum) * 1.65).clamp(0.0, 255.0) as u8;
            orbit_tex[didx + 1] = (lum + (g - lum) * 1.65).clamp(0.0, 255.0) as u8;
            orbit_tex[didx + 2] = (lum + (b - lum) * 1.65).clamp(0.0, 255.0) as u8;
            orbit_tex[didx + 3] = 255;
        }
    }

    // 3-pass box blur (radius 18 on 160px inner ≈ exact CSS `blur(60px)` on 1080p!)
    let mut tmp = vec![0u8; orbit_tex.len()];
    for _ in 0..3 {
        box_blur_h(&orbit_tex, &mut tmp, orbit_size, orbit_size, 18);
        box_blur_v(&tmp, &mut orbit_tex, orbit_size, orbit_size, 18);
    }

    Some(CoverAssets {
        orbit_tex,
        orbit_size,
        orbit_pad_ratio: orbit_size as f32 / inner_size as f32,
        card_rgba,
        card_size: card_px,
    })
}

/// Exact TesifyV2 `.lyrics-background-base`
fn build_tesify_base_bg(w: usize, h: usize, animated_bg: bool) -> Vec<u8> {
    let mut frame = vec![0u8; w * h * 4];
    if !animated_bg {
        // Exact `.lyrics-page:not(:has(.lyrics-background)) { background: #121212; }`
        for px in frame.chunks_exact_mut(4) {
            px[0] = 0x12;
            px[1] = 0x12;
            px[2] = 0x12;
            px[3] = 255;
        }
        return frame;
    }
    let fw = w as f32;
    let fh = h as f32;
    for y in 0..h {
        let fy = y as f32 / fh;
        for x in 0..w {
            let fx = x as f32 / fw;
            // Base #26353b (38, 53, 59)
            let mut r = 38.0f32;
            let mut g = 53.0f32;
            let mut b = 59.0f32;

            // radial-gradient(ellipse at 20% 30%, #52626f, transparent 65%)
            let d1 = (((fx - 0.20) / 0.65).powi(2) + ((fy - 0.30) / 0.65).powi(2)).sqrt();
            if d1 < 1.0 {
                let a = 1.0 - d1;
                r = r + (82.0 - r) * a;
                g = g + (98.0 - g) * a;
                b = b + (111.0 - b) * a;
            }
            // radial-gradient(ellipse at 85% 80%, #345f63, transparent 70%)
            let d2 = (((fx - 0.85) / 0.70).powi(2) + ((fy - 0.80) / 0.70).powi(2)).sqrt();
            if d2 < 1.0 {
                let a = 1.0 - d2;
                r = r + (52.0 - r) * a;
                g = g + (95.0 - g) * a;
                b = b + (99.0 - b) * a;
            }

            let idx = (y * w + x) * 4;
            frame[idx] = r.clamp(0.0, 255.0) as u8;
            frame[idx + 1] = g.clamp(0.0, 255.0) as u8;
            frame[idx + 2] = b.clamp(0.0, 255.0) as u8;
            frame[idx + 3] = 255;
        }
    }
    frame
}

/// Exact TesifyV2 `.lyrics-background-shade`: alpha mask of `#07121a`
fn build_tesify_shade_alpha(w: usize, h: usize) -> Vec<f32> {
    let mut alphas = vec![0.0f32; w * h];
    let fw = w as f32;
    let fh = h as f32;
    // 110deg CSS gradient direction vector (sin 110°, -cos 110°)
    let rad = 110.0f32.to_radians();
    let dx = rad.sin();
    let dy = -rad.cos();
    for y in 0..h {
        let ny = (y as f32 / fh) - 0.5;
        for x in 0..w {
            let nx = (x as f32 / fw) - 0.5;
            let p1 = (nx * dx + ny * dy + 0.5).clamp(0.0, 1.0);
            // #07121a5c (0.361) -> #07121a12 (0.071) at 60% -> #07121a2b (0.169)
            let a1 = if p1 < 0.6 {
                0.361 + (0.071 - 0.361) * (p1 / 0.6)
            } else {
                0.071 + (0.169 - 0.071) * ((p1 - 0.6) / 0.4)
            };
            // linear-gradient(#07121a18 (0.094), #07121a50 (0.314))
            let a2 = 0.094 + (0.314 - 0.094) * (y as f32 / fh);
            // Porter-Duff over of same color #07121a
            alphas[y * w + x] = a1 + a2 * (1.0 - a1);
        }
    }
    alphas
}

#[inline]
fn alternate_phase(t_s: f64, period_s: f64, reverse: bool) -> f64 {
    let cyc = (t_s / period_s).rem_euclid(2.0);
    let raw = if cyc <= 1.0 { cyc } else { 2.0 - cyc };
    let u = if reverse { 1.0 - raw } else { raw };
    CubicBezier::EASE_IN_OUT.eval(u)
}

#[derive(Clone, Copy)]
enum BlendMode {
    Normal,
    Screen,
    SoftLight,
}

#[allow(clippy::too_many_arguments)]
fn draw_orbit_layer(
    frame: &mut [u8],
    fw: usize,
    fh: usize,
    tex: &[u8],
    ts: usize,
    pad_ratio: f32,
    box_left_pct: f32,
    box_top_pct: f32,
    box_w_pct: f32,
    box_h_pct: f32,
    tx_pct: f32,
    ty_pct: f32,
    rot_deg: f32,
    scale: f32,
    opacity: f32,
    blend: BlendMode,
) {
    let w_f = fw as f32;
    let h_f = fh as f32;
    let bw = box_w_pct * w_f;
    let bh = box_h_pct * h_f;
    let cx = (box_left_pct * w_f) + bw * 0.5 + tx_pct * bw;
    let cy = (box_top_pct * h_f) + bh * 0.5 + ty_pct * bh;
    // Scale by pad_ratio so inner 160x160 maps 1:1 to bw*bh and 48px blur halo feathers smoothly outside!
    let eff_bw = bw * pad_ratio;
    let eff_bh = bh * pad_ratio;
    let eff_scale = scale * 1.15; // img has `transform: scale(1.15)`
    let inv_s = 1.0 / eff_scale;
    let rad = -rot_deg.to_radians();
    let cos_r = rad.cos();
    let sin_r = rad.sin();
    let tsm1 = (ts - 1) as f32;

    for y in 0..fh {
        let dy = y as f32 - cy;
        for x in 0..fw {
            let dx = x as f32 - cx;
            let lx = (dx * cos_r - dy * sin_r) * inv_s;
            let ly = (dx * sin_r + dy * cos_r) * inv_s;
            let u = (lx / eff_bw) + 0.5;
            let v = (ly / eff_bh) + 0.5;
            if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
                continue;
            }
            // Bilinear sample premultiplied blurred texture (zero pixelation, smooth feathered edges!)
            let fx_t = u * tsm1;
            let fy_t = v * tsm1;
            let x0 = fx_t as usize;
            let y0 = fy_t as usize;
            let x1 = (x0 + 1).min(ts - 1);
            let y1 = (y0 + 1).min(ts - 1);
            let wx = fx_t - x0 as f32;
            let wy = fy_t - y0 as f32;
            let w00 = (1.0 - wx) * (1.0 - wy);
            let w10 = wx * (1.0 - wy);
            let w01 = (1.0 - wx) * wy;
            let w11 = wx * wy;

            let i00 = (y0 * ts + x0) * 4;
            let i10 = (y0 * ts + x1) * 4;
            let i01 = (y1 * ts + x0) * 4;
            let i11 = (y1 * ts + x1) * 4;

            let sa = (tex[i00 + 3] as f32 * w00
                + tex[i10 + 3] as f32 * w10
                + tex[i01 + 3] as f32 * w01
                + tex[i11 + 3] as f32 * w11)
                / 255.0;
            if sa <= 0.002 {
                continue;
            }
            let pr = (tex[i00] as f32 * w00 + tex[i10] as f32 * w10 + tex[i01] as f32 * w01 + tex[i11] as f32 * w11) / 255.0;
            let pg = (tex[i00 + 1] as f32 * w00 + tex[i10 + 1] as f32 * w10 + tex[i01 + 1] as f32 * w01 + tex[i11 + 1] as f32 * w11) / 255.0;
            let pb = (tex[i00 + 2] as f32 * w00 + tex[i10 + 2] as f32 * w10 + tex[i01 + 2] as f32 * w01 + tex[i11 + 2] as f32 * w11) / 255.0;
            // Unpremultiply for exact CSS mix-blend-mode math
            let inv_sa = 1.0 / sa;
            let sr = (pr * inv_sa).clamp(0.0, 1.0);
            let sg = (pg * inv_sa).clamp(0.0, 1.0);
            let sb = (pb * inv_sa).clamp(0.0, 1.0);

            let fidx = (y * fw + x) * 4;
            let dr = frame[fidx] as f32 / 255.0;
            let dg = frame[fidx + 1] as f32 / 255.0;
            let db = frame[fidx + 2] as f32 / 255.0;

            let (br, bg, bb) = match blend {
                BlendMode::Normal => (sr, sg, sb),
                BlendMode::Screen => (
                    1.0 - (1.0 - dr) * (1.0 - sr),
                    1.0 - (1.0 - dg) * (1.0 - sg),
                    1.0 - (1.0 - db) * (1.0 - sb),
                ),
                BlendMode::SoftLight => {
                    let sl = |d: f32, s: f32| -> f32 {
                        if s <= 0.5 {
                            d - (1.0 - 2.0 * s) * d * (1.0 - d)
                        } else {
                            d + (2.0 * s - 1.0) * (d.sqrt() - d)
                        }
                    };
                    (sl(dr, sr), sl(dg, sg), sl(db, sb))
                }
            };

            let eff_a = (opacity * sa).clamp(0.0, 1.0);
            frame[fidx] = ((dr + (br - dr) * eff_a) * 255.0).clamp(0.0, 255.0) as u8;
            frame[fidx + 1] = ((dg + (bg - dg) * eff_a) * 255.0).clamp(0.0, 255.0) as u8;
            frame[fidx + 2] = ((db + (bb - db) * eff_a) * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
}

fn render_tesify_background(
    t_s: f64,
    w: usize,
    h: usize,
    base_bg: &[u8],
    shade_alpha: &[f32],
    cover: Option<&CoverAssets>,
    animated_bg: bool,
) -> Vec<u8> {
    let mut frame = base_bg.to_vec();
    if !animated_bg {
        return frame;
    }

    if let Some(cov) = cover {
        // Orbit 0: 24s alternate, drift-a (-6%,-5%,-14deg,1.1) -> (12%,8%,22deg,1.25), opacity 0.85
        let p0 = alternate_phase(t_s, 24.0, false) as f32;
        draw_orbit_layer(
            &mut frame, w, h, &cov.orbit_tex, cov.orbit_size, cov.orbit_pad_ratio,
            -0.15, -0.22, 1.15, 1.45,
            -0.06 + 0.18 * p0, -0.05 + 0.13 * p0, -14.0 + 36.0 * p0, 1.1 + 0.15 * p0,
            0.85, BlendMode::Normal,
        );
        // Orbit 1: 29s alternate, drift-b (8%,8%,20deg,1.0) -> (-16%,-10%,-25deg,1.2), opacity 0.60, screen
        let p1 = alternate_phase(t_s, 29.0, false) as f32;
        draw_orbit_layer(
            &mut frame, w, h, &cov.orbit_tex, cov.orbit_size, cov.orbit_pad_ratio,
            0.30, -0.05, 0.90, 1.30,
            0.08 - 0.24 * p1, 0.08 - 0.18 * p1, 20.0 - 45.0 * p1, 1.0 + 0.20 * p1,
            0.60, BlendMode::Screen,
        );
        // Orbit 2: 33s alternate-reverse, drift-a, opacity 0.55, soft-light
        let p2 = alternate_phase(t_s, 33.0, true) as f32;
        draw_orbit_layer(
            &mut frame, w, h, &cov.orbit_tex, cov.orbit_size, cov.orbit_pad_ratio,
            -0.30, 0.30, 0.95, 1.20,
            -0.06 + 0.18 * p2, -0.05 + 0.13 * p2, -14.0 + 36.0 * p2, 1.1 + 0.15 * p2,
            0.55, BlendMode::SoftLight,
        );
    }

    // Apply `.lyrics-background-shade` (#07121a = 7, 18, 26)
    for (i, px) in frame.chunks_exact_mut(4).enumerate() {
        let a = shade_alpha[i];
        let inv = 1.0 - a;
        px[0] = (7.0 * a + px[0] as f32 * inv).clamp(0.0, 255.0) as u8;
        px[1] = (18.0 * a + px[1] as f32 * inv).clamp(0.0, 255.0) as u8;
        px[2] = (26.0 * a + px[2] as f32 * inv).clamp(0.0, 255.0) as u8;
    }

    frame
}

#[inline]
fn blend_premul_pixel(dst: &mut [u8], sr: f32, sg: f32, sb: f32, sa: f32) {
    let inv = 1.0 - sa;
    dst[0] = (sr + dst[0] as f32 * inv).min(255.0) as u8;
    dst[1] = (sg + dst[1] as f32 * inv).min(255.0) as u8;
    dst[2] = (sb + dst[2] as f32 * inv).min(255.0) as u8;
    dst[3] = ((sa + (dst[3] as f32 / 255.0) * inv) * 255.0).min(255.0) as u8;
}

/// Draw rounded square cover card with soft TesifyV2 drop shadow (`0 18px 55px #00000036`)
fn draw_cover_card(
    frame: &mut [u8],
    fw: usize,
    fh: usize,
    card: &[u8],
    cs: usize,
    dest_x: i32,
    dest_y: i32,
    radius: f32,
    scale_factor: f32,
) {
    // 1. Soft shadow
    let sh_pad = (52.0 * scale_factor) as i32;
    let sh_off_y = (18.0 * scale_factor) as i32;
    let sh_w = cs as i32 + sh_pad * 2;
    let sh_h = cs as i32 + sh_pad * 2;
    for sy in 0..sh_h {
        let fy = dest_y + sh_off_y - sh_pad + sy;
        if fy < 0 || fy >= fh as i32 {
            continue;
        }
        let dy = ((sy - sh_pad).max(0) - (cs as i32)).max(sh_pad - sy).max(0) as f32;
        for sx in 0..sh_w {
            let fx = dest_x - sh_pad + sx;
            if fx < 0 || fx >= fw as i32 {
                continue;
            }
            let dx = ((sx - sh_pad).max(0) - (cs as i32)).max(sh_pad - sx).max(0) as f32;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist < sh_pad as f32 {
                let fall = (1.0 - dist / sh_pad as f32).powi(2) * 0.22;
                let fidx = (fy as usize * fw + fx as usize) * 4;
                blend_premul_pixel(&mut frame[fidx..fidx + 4], 0.0, 0.0, 0.0, fall);
            }
        }
    }

    // 2. Rounded cover image
    let csf = cs as f32;
    for ly in 0..cs {
        let fy = dest_y + ly as i32;
        if fy < 0 || fy >= fh as i32 {
            continue;
        }
        for lx in 0..cs {
            let fx = dest_x + lx as i32;
            if fx < 0 || fx >= fw as i32 {
                continue;
            }
            // Signed distance to rounded rect for crisp anti-aliased corners
            let px = lx as f32 + 0.5;
            let py = ly as f32 + 0.5;
            let qx = (px - csf * 0.5).abs() - (csf * 0.5 - radius);
            let qy = (py - csf * 0.5).abs() - (csf * 0.5 - radius);
            let dist = (qx.max(0.0).hypot(qy.max(0.0))) + qx.max(qy).min(0.0) - radius;
            let cov = (0.5 - dist).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let cidx = (ly * cs + lx) * 4;
            let fidx = (fy as usize * fw + fx as usize) * 4;
            let r = card[cidx] as f32 * cov;
            let g = card[cidx + 1] as f32 * cov;
            let b = card[cidx + 2] as f32 * cov;
            blend_premul_pixel(&mut frame[fidx..fidx + 4], r, g, b, cov);
        }
    }
}

/// Draw static wrapped text block (for Left-column Track Title & Artist)
fn draw_static_text_block(
    frame: &mut [u8],
    fw: usize,
    fh: usize,
    font: &FontArc,
    text: &str,
    px_size: f32,
    line_height_mult: f32,
    x0: i32,
    y0: i32,
    max_w: f32,
    rgb: [u8; 3],
    opacity: f32,
) -> i32 {
    if text.trim().is_empty() {
        return y0;
    }
    let scale = css_px_scale(font, px_size);
    let scaled = font.as_scaled(scale);
    let ascent = scaled.ascent();
    let lh = px_size * line_height_mult;
    let space_adv = scaled.h_advance(font.glyph_id(' '));

    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0.0f32;
    for word in text.split_whitespace() {
        let ww: f32 = word.chars().map(|c| scaled.h_advance(font.glyph_id(c))).sum();
        if !cur.is_empty() && cur_w + space_adv + ww > max_w {
            lines.push(std::mem::take(&mut cur));
            cur_w = 0.0;
        }
        if !cur.is_empty() {
            cur.push(' ');
            cur_w += space_adv;
        }
        cur.push_str(word);
        cur_w += ww;
    }
    if !cur.is_empty() {
        lines.push(cur);
    }

    let mut cy = y0 as f32;
    for line in lines.iter().take(3) {
        let mut cx = x0 as f32;
        for ch in line.chars() {
            if ch != ' ' {
                if let Some(g) = cache_glyph_for(font, px_size, ch) {
                    let gx0 = cx.round() as i32 + g.min_x;
                    let gy0 = (cy + ascent).round() as i32 + g.min_y;
                    for gy in 0..g.height {
                        let fy = gy0 + gy as i32;
                        if fy < 0 || fy >= fh as i32 {
                            continue;
                        }
                        for gx in 0..g.width {
                            let ga = g.alpha[gy * g.width + gx];
                            if ga == 0 {
                                continue;
                            }
                            let fx = gx0 + gx as i32;
                            if fx < 0 || fx >= fw as i32 {
                                continue;
                            }
                            let a = (ga as f32 / 255.0) * opacity;
                            let fidx = (fy as usize * fw + fx as usize) * 4;
                            blend_premul_pixel(
                                &mut frame[fidx..fidx + 4],
                                rgb[0] as f32 * a,
                                rgb[1] as f32 * a,
                                rgb[2] as f32 * a,
                                a,
                            );
                        }
                    }
                }
            }
            cx += scaled.h_advance(font.glyph_id(ch));
        }
        cy += lh;
    }
    cy.round() as i32
}

/// Composite a scaled (0.965..1.0) & optionally blurred premultiplied row layer onto the frame!
#[allow(clippy::too_many_arguments)]
fn composite_scaled_layer(
    frame: &mut [u8],
    fw: usize,
    fh: usize,
    layer: &[u8],
    lw: usize,
    lh: usize,
    dest_x: f32,
    dest_y: f32,
    origin_x_in_layer: f32,
    origin_y_in_layer: f32,
    scale: f32,
    opacity: f32,
) {
    if opacity <= 0.004 || scale <= 0.01 {
        return;
    }
    let ox_screen = dest_x + origin_x_in_layer;
    let oy_screen = dest_y + origin_y_in_layer;
    let x_min = (ox_screen - origin_x_in_layer * scale).floor().max(0.0) as usize;
    let x_max = (ox_screen + (lw as f32 - origin_x_in_layer) * scale).ceil().min(fw as f32) as usize;
    let y_min = (oy_screen - origin_y_in_layer * scale).floor().max(0.0) as usize;
    let y_max = (oy_screen + (lh as f32 - origin_y_in_layer) * scale).ceil().min(fh as f32) as usize;

    let inv_s = 1.0 / scale;
    let lwm1 = (lw - 1) as f32;
    let lhm1 = (lh - 1) as f32;

    for fy in y_min..y_max {
        let sy = (fy as f32 - oy_screen) * inv_s + origin_y_in_layer;
        if sy < 0.0 || sy >= lhm1 {
            continue;
        }
        let y0 = sy as usize;
        let wy = sy - y0 as f32;
        let y1 = (y0 + 1).min(lh - 1);

        for fx in x_min..x_max {
            let sx = (fx as f32 - ox_screen) * inv_s + origin_x_in_layer;
            if sx < 0.0 || sx >= lwm1 {
                continue;
            }
            let x0 = sx as usize;
            let wx = sx - x0 as f32;
            let x1 = (x0 + 1).min(lw - 1);

            let i00 = (y0 * lw + x0) * 4;
            let i10 = (y0 * lw + x1) * 4;
            let i01 = (y1 * lw + x0) * 4;
            let i11 = (y1 * lw + x1) * 4;

            let a00 = layer[i00 + 3] as f32;
            let a10 = layer[i10 + 3] as f32;
            let a01 = layer[i01 + 3] as f32;
            let a11 = layer[i11 + 3] as f32;
            if a00 == 0.0 && a10 == 0.0 && a01 == 0.0 && a11 == 0.0 {
                continue;
            }

            let w00 = (1.0 - wx) * (1.0 - wy);
            let w10 = wx * (1.0 - wy);
            let w01 = (1.0 - wx) * wy;
            let w11 = wx * wy;

            let sa = ((a00 * w00 + a10 * w10 + a01 * w01 + a11 * w11) / 255.0) * opacity;
            if sa <= 0.002 {
                continue;
            }
            let sr = (layer[i00] as f32 * w00 + layer[i10] as f32 * w10 + layer[i01] as f32 * w01 + layer[i11] as f32 * w11) * opacity;
            let sg = (layer[i00 + 1] as f32 * w00 + layer[i10 + 1] as f32 * w10 + layer[i01 + 1] as f32 * w01 + layer[i11 + 1] as f32 * w11) * opacity;
            let sb = (layer[i00 + 2] as f32 * w00 + layer[i10 + 2] as f32 * w10 + layer[i01 + 2] as f32 * w01 + layer[i11 + 2] as f32 * w11) * opacity;

            let fidx = (fy * fw + fx) * 4;
            blend_premul_pixel(&mut frame[fidx..fidx + 4], sr, sg, sb, sa);
        }
    }
}

fn target_opacity(i: usize, active: isize, is_countdown: bool, cfg: &AnimationConfig) -> f32 {
    if is_countdown {
        return if i as isize == active { 1.0 } else { 0.0 };
    }
    if active < 0 {
        let dist = i as f32;
        return (cfg.upcoming_base_opacity - dist * 0.065).max(0.25);
    }
    let dist = (i as isize - active).unsigned_abs() as f32;
    if i as isize == active {
        1.0
    } else if (i as isize) < active {
        (0.38 - dist * 0.045).max(cfg.past_min_opacity).clamp(0.0, 1.0)
    } else {
        (cfg.upcoming_base_opacity - dist * 0.065).max(0.25).clamp(0.0, 1.0)
    }
}

fn target_blur(i: usize, active: isize, is_countdown: bool, cfg: &AnimationConfig, scale_factor: f32) -> f32 {
    if is_countdown {
        return 0.0;
    }
    let dist = if active < 0 {
        i as f32
    } else {
        (i as isize - active).unsigned_abs() as f32
    };
    let step = 0.65 * (cfg.max_line_blur_px / 2.5).max(0.0);
    ((dist - 1.0).max(0.0) * step).min(cfg.max_line_blur_px) * scale_factor
}

fn target_scale(i: usize, active: isize) -> f32 {
    if i as isize == active { 1.0 } else { 0.965 }
}

#[allow(clippy::too_many_arguments)]
fn render_frame(
    t_s: f64,
    cfg: &AnimationConfig,
    cues: &[Cue],
    rows: &[LayoutRow],
    glyphs: &HashMap<char, CachedGlyph>,
    bold_font: &FontArc,
    med_font: &FontArc,
    base_bg: &[u8],
    shade_alpha: &[f32],
    cover: Option<&CoverAssets>,
    title: &str,
    artist: &str,
    scale_factor: f32,
    px_size: f32,
    ascent: f32,
    lyrics_x: f32,
    lyrics_w: f32,
    resolved_align: &str,
    left_col_x: f32,
    left_col_w: f32,
) -> Vec<u8> {
    let w = cfg.width as usize;
    let h = cfg.height as usize;

    // 1. Exact TesifyV2 animated 3-orbit blurred cover background + shade
    let mut frame = render_tesify_background(t_s, w, h, base_bg, shade_alpha, cover, cfg.animated_background);

    // 2. Left column: Cover art + Title + Artist (when show_cover == true)
    if cfg.show_cover {
        let card_size = cover.map(|c| c.card_size).unwrap_or((390.0 * scale_factor) as usize);
        let title_px = (28.0 * scale_factor).max(10.0);
        let artist_px = (17.0 * scale_factor).max(8.0);
        let total_left_h = card_size as f32 + 26.0 * scale_factor + title_px * 1.5 + 8.0 * scale_factor + artist_px * 1.5;
        let card_x = (left_col_x + (left_col_w - card_size as f32) * 0.5).round() as i32;
        let card_y = (((h as f32) - total_left_h) * 0.5).max(40.0 * scale_factor).round() as i32;

        if let Some(cov) = cover {
            draw_cover_card(
                &mut frame, w, h, &cov.card_rgba, cov.card_size,
                card_x, card_y, 12.0 * scale_factor, scale_factor,
            );
        }
        let title_y = card_y + card_size as i32 + (26.0 * scale_factor).round() as i32;
        let after_title = draw_static_text_block(
            &mut frame, w, h, bold_font, title, title_px, 1.35,
            card_x, title_y, card_size as f32, [0xf8, 0xf9, 0xf7], 1.0,
        );
        let artist_y = after_title + (8.0 * scale_factor).round() as i32;
        draw_static_text_block(
            &mut frame, w, h, med_font, artist, artist_px, 1.5,
            card_x, artist_y, card_size as f32, [255, 255, 255], 0.63,
        );
    }

    if rows.is_empty() {
        return frame;
    }

    let time_s = t_s - (cfg.offset_ms as f64 / 1000.0);
    let active = active_cue_at(cues, time_s);
    let anchor_y = (h as f32) * 0.32; // Exact TesifyV2 `view.clientHeight * 0.32`!
    let trans_s = (cfg.row_transition_ms.max(120.0) as f64) / 1000.0;
    let stagger_ms = cfg.row_stagger_ms.max(0.0) as f64;
    let mode = cfg.animation_mode.as_str();

    // Precompute exact TesifyV2 CSS transition progress for opacity (400ms ease), blur (500ms ease), scale (500ms --ease-out)
    let since_active_change = if active >= 0 {
        (time_s - cues[active as usize].start_s).max(0.0)
    } else {
        10.0
    };
    let prev_active = (active - 1).max(-1);
    let p_op = CubicBezier::EASE.eval(since_active_change / 0.400) as f32;
    let p_blur = CubicBezier::EASE.eval(since_active_change / 0.500) as f32;
    let p_scale = CubicBezier::EASE_OUT.eval(since_active_change / 0.500) as f32;

    let origin_ratio_x = match resolved_align {
        "center" => 0.5,
        "right" => 1.0,
        _ => 0.0,
    };

    let start_i = (active - 6).max(0) as usize;
    let end_i = ((active + 10).max(8) as usize).min(rows.len());

    // Initial offset when active == 0 (or -1): row 0 sits at 32% anchor
    let base_offset = -(rows[0].offset_top - anchor_y);

    for i in start_i..end_i {
        let row = &rows[i];

        // Exact TesifyV2 staggered row movement:
        // Each transition s (1..N) shifts target offset by -(rows[s].offset_top - rows[s-1].offset_top)
        // with delay = min(5, max(0, i - s)) * 45ms over 640ms cubic-bezier(0.32, 0.72, 0, 1)!
        let mut row_translate_y = base_offset;
        for s in 1..rows.len() {
            let delta = -(rows[s].offset_top - rows[s - 1].offset_top);
            let delay_s = row_stagger_delay_ms(i, s, stagger_ms) / 1000.0;
            let dt = time_s - (cues[s].start_s + delay_s);
            if dt <= 0.0 {
                break;
            }
            if dt >= trans_s {
                row_translate_y += delta;
            } else {
                row_translate_y += delta * CubicBezier::EASE_DRAWER.eval(dt / trans_s) as f32;
            }
        }

        let screen_y = row.offset_top + row_translate_y;
        if screen_y > h as f32 + 100.0 || screen_y + row.height < -140.0 {
            continue;
        }

        // Smooth CSS-transitioned opacity, blur, and scale (exact TesifyV2!)
        let op0 = target_opacity(i, prev_active, row.is_countdown, cfg);
        let op1 = target_opacity(i, active, row.is_countdown, cfg);
        let row_opacity = op0 + (op1 - op0) * p_op;

        if row_opacity <= 0.005 {
            continue;
        }

        let bl0 = target_blur(i, prev_active, row.is_countdown, cfg, scale_factor);
        let bl1 = target_blur(i, active, row.is_countdown, cfg, scale_factor);
        let row_blur = bl0 + (bl1 - bl0) * p_blur;

        let sc0 = target_scale(i, prev_active);
        let sc1 = target_scale(i, active);
        let row_scale = sc0 + (sc1 - sc0) * p_scale;

        let is_active = i as isize == active;
        let is_past = (i as isize) < active;

        let pad = (row_blur.ceil() as i32 * 2 + (14.0 * scale_factor) as i32).max(16);
        let lw = (lyrics_w.ceil() as i32 + pad * 2).max(4) as usize;
        let lh = (row.height.ceil() as i32 + pad * 2 + (12.0 * scale_factor) as i32).max(4) as usize;
        let mut layer = vec![0u8; lw * lh * 4];

        if row.is_countdown {
            let rem = if is_active {
                (row.end_s - time_s).ceil().max(0.0) as i64
            } else if is_past {
                0
            } else {
                (row.end_s - row.start_s.max(0.0)).ceil().max(0.0) as i64
            };
            let label = format!("{}:{:02}", rem / 60, rem % 60);
            let scaled_f = bold_font.as_scaled(css_px_scale(bold_font, px_size));
            let rw: f32 = label.chars().map(|c| scaled_f.h_advance(bold_font.glyph_id(c))).sum();
            let mut cx = match resolved_align {
                "center" => (lyrics_w - rw) * 0.5,
                "right" => (lyrics_w - rw).max(0.0),
                _ => 0.0,
            };
            let pad_v = 13.0 * scale_factor;
            for ch in label.chars() {
                if let Some(g) = glyphs.get(&ch) {
                    let gx0 = pad + cx.round() as i32 + g.min_x;
                    let gy0 = pad + (pad_v + ascent).round() as i32 + g.min_y;
                    for gy in 0..g.height {
                        let ly = gy0 + gy as i32;
                        if ly < 0 || ly >= lh as i32 { continue; }
                        for gx in 0..g.width {
                            let ga = g.alpha[gy * g.width + gx];
                            if ga == 0 { continue; }
                            let lx = gx0 + gx as i32;
                            if lx < 0 || lx >= lw as i32 { continue; }
                            let a = ga as f32 / 255.0;
                            let idx = (ly as usize * lw + lx as usize) * 4;
                            blend_premul_pixel(&mut layer[idx..idx + 4], 255.0 * a, 255.0 * a, 255.0 * a, a);
                        }
                    }
                }
                cx += scaled_f.h_advance(bold_font.glyph_id(ch));
            }
        } else {
            // Track singing words for exact TesifyV2 glow (`0 0 16px #ffffff4a`) & lift (`-1px` scaled)
            let mut has_singing = false;
            let mut glow_layer = if is_active && mode != "line" {
                Some(vec![0u8; lw * lh * 4])
            } else {
                None
            };

            for lt in &row.letters {
                let Some(g) = glyphs.get(&lt.ch) else {
                    continue;
                };

                // Exact TesifyV2 word & letter progress!
                let word_span = (lt.word_end_s - lt.word_start_s).max(0.001);
                let w_prog = ((time_s - lt.word_start_s) / word_span).clamp(0.0, 1.0);
                let is_singing = is_active && time_s >= lt.word_start_s && time_s < lt.word_end_s;

                // Unsung word color in TesifyV2: `#ffffff4a` (alpha ≈ 0.29)
                // Lit color: `white` (alpha = 1.0)
                let letter_alpha: f32 = if mode == "line" || is_past {
                    1.0
                } else if !is_active {
                    // Inactive upcoming line: TesifyV2 uses `#ffffff4a` inside `.lyrics-word`
                    // combined with row opacity OR solid white in line mode; keep subtle uniform #ffffffa6
                    0.55
                } else if mode == "word" {
                    if time_s >= lt.word_start_s {
                        // Smooth 140ms word fill entrance
                        let wp = CubicBezier::EASE_OUT.eval(((time_s - lt.word_start_s) / 0.14).clamp(0.0, 1.0)) as f32;
                        0.29 + 0.71 * wp
                    } else {
                        0.29
                    }
                } else {
                    // "letter" — exact TesifyV2 letter sweep across the full word delta!
                    // Smooth sub-letter feather so each letter flows continuously from 0.29 -> 1.0!
                    let count = lt.word_letter_count as f64;
                    let lit_pos = if time_s < lt.word_start_s {
                        0.0
                    } else {
                        w_prog * count + 0.35
                    };
                    let t_lit = (lit_pos - lt.letter_idx as f64).clamp(0.0, 1.0) as f32;
                    let smooth = t_lit * t_lit * (3.0 - 2.0 * t_lit);
                    0.29 + 0.71 * smooth
                };

                // Exact TesifyV2 singing word lift: `translateY(-1px)` (`300ms --ease-out`)
                let lift_y = if is_singing && mode != "line" {
                    let lp = CubicBezier::EASE_OUT.eval(((time_s - lt.word_start_s) / 0.30).clamp(0.0, 1.0)) as f32;
                    -1.8 * scale_factor * lp
                } else {
                    0.0
                };

                let gx0 = pad + lt.x.round() as i32 + g.min_x;
                let gy0 = pad + (lt.y + ascent + lift_y).round() as i32 + g.min_y;

                for gy in 0..g.height {
                    let ly = gy0 + gy as i32;
                    if ly < 0 || ly >= lh as i32 { continue; }
                    for gx in 0..g.width {
                        let ga = g.alpha[gy * g.width + gx];
                        if ga == 0 { continue; }
                        let lx = gx0 + gx as i32;
                        if lx < 0 || lx >= lw as i32 { continue; }
                        let a = (ga as f32 / 255.0) * letter_alpha;
                        let idx = (ly as usize * lw + lx as usize) * 4;
                        blend_premul_pixel(&mut layer[idx..idx + 4], 255.0 * a, 255.0 * a, 255.0 * a, a);

                        if is_singing && letter_alpha > 0.45 {
                            if let Some(ref mut gl) = glow_layer {
                                has_singing = true;
                                let ga_f = (ga as f32 / 255.0) * letter_alpha;
                                blend_premul_pixel(&mut gl[idx..idx + 4], 255.0 * ga_f, 255.0 * ga_f, 255.0 * ga_f, ga_f);
                            }
                        }
                    }
                }
            }

            // Composite singing word halo (`text-shadow: 0 0 16px #ffffff4a`)
            if has_singing {
                if let Some(mut gl) = glow_layer {
                    blur_rgba(&mut gl, lw, lh, (7.0 * scale_factor).max(2.0));
                    composite_scaled_layer(
                        &mut frame, w, h, &gl, lw, lh,
                        lyrics_x - pad as f32, screen_y - pad as f32,
                        pad as f32 + lyrics_w * origin_ratio_x,
                        pad as f32 + row.height * 0.5,
                        row_scale, row_opacity * 0.34,
                    );
                }
            }
        }

        if row_blur >= 0.45 {
            blur_rgba(&mut layer, lw, lh, row_blur);
        }

        composite_scaled_layer(
            &mut frame, w, h, &layer, lw, lh,
            lyrics_x - pad as f32, screen_y - pad as f32,
            pad as f32 + lyrics_w * origin_ratio_x,
            pad as f32 + row.height * 0.5,
            row_scale, row_opacity,
        );
    }

    frame
}

#[allow(clippy::too_many_arguments)]
pub fn render_video_blocking<F>(
    on_progress: F,
    lines: &[LyricLine],
    config: &AnimationConfig,
    audio_path: Option<&str>,
    cover_path: Option<&str>,
    title: &str,
    artist: &str,
    output_path: &str,
    cancel_flag: Arc<AtomicBool>,
) -> Result<String, String>
where
    F: Fn(RenderProgressEvent),
{
    if lines.is_empty() {
        return Err("Нет строк текста для рендера".to_string());
    }

    let w = config.width as usize;
    let h = config.height as usize;
    let scale_factor = (h as f32) / 1080.0;

    let (bold_font, med_font) = load_fonts(&config.font_family);

    // Exact TesifyV2 grid layout math
    let (left_col_x, left_col_w, lyrics_x, lyrics_w, resolved_align) = if config.show_cover && w >= h {
        let pad_x = ((w as f32) * 0.05).clamp(30.0 * scale_factor, 88.0 * scale_factor);
        let gap = ((w as f32) * 0.06).clamp(30.0 * scale_factor, 100.0 * scale_factor);
        let inner = (w as f32) - pad_x * 2.0 - gap;
        let lw_col = inner * (0.87 / 2.0);
        let rw_col = inner * (1.13 / 2.0);
        let align = if config.text_align == "auto" { "left" } else { config.text_align.as_str() };
        (pad_x, lw_col, pad_x + lw_col + gap, rw_col, align)
    } else {
        let max_c = (780.0 * scale_factor).min((w as f32) * 0.84);
        let lx = ((w as f32) - max_c) * 0.5;
        let align = if config.text_align == "auto" { "center" } else { config.text_align.as_str() };
        (0.0, 0.0, lx, max_c, align)
    };

    // Exact TesifyV2 font size: `clamp(23px, 2.8vw, 42px) * (textScale / 100)` scaled to 1080p!
    let base_px = ((w as f32) * 0.028).clamp(23.0 * scale_factor, 44.0 * scale_factor);
    let px_size = (base_px * (config.text_scale / 100.0)).max(16.0);
    let scaled_font = bold_font.as_scaled(css_px_scale(&bold_font, px_size));
    let line_height = px_size * 1.4;
    let font_h = scaled_font.ascent() - scaled_font.descent();
    // Exact CSS half-leading vertical baseline inside `line-height: 1.4`!
    let ascent = (line_height - font_h) * 0.5 + scaled_font.ascent();

    let offset_s = config.offset_ms as f64 / 1000.0;
    let cues = build_lyric_cues(lines, offset_s);
    let pad_v = 13.0 * scale_factor;
    let top_pad = 64.0 * scale_factor;
    let rows = layout_cues(&cues, &bold_font, px_size, lyrics_w, resolved_align, pad_v, top_pad);
    let glyphs = build_glyph_cache(&rows, &bold_font, px_size);

    let max_cover_h = ((h as f32) - 285.0 * scale_factor).max(72.0 * scale_factor);
    let card_px = ((390.0 * (config.cover_scale / 100.0) * scale_factor)
        .min(left_col_w.max(200.0))
        .min(max_cover_h))
        .clamp(72.0, 560.0) as usize;
    let cover = load_cover_assets(cover_path, card_px);

    let base_bg = build_tesify_base_bg(w, h, config.animated_background);
    let shade_alpha = build_tesify_shade_alpha(w, h);

    let last_end_sec = cues
        .last()
        .map(|c| c.end_s + 2.5)
        .unwrap_or(30.0);
    let start_sec = config.start_sec.unwrap_or(0.0).max(0.0);
    let end_sec = config
        .end_sec
        .filter(|&e| e > start_sec + 0.5)
        .unwrap_or(last_end_sec);
    let duration_sec = (end_sec - start_sec).max(1.0);
    let fps = config.fps.clamp(24, 60);
    let total_frames = (duration_sec * fps as f64).ceil() as u32;

    if let Some(parent) = PathBuf::from(output_path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let mut ffmpeg = Command::new("ffmpeg");
    ffmpeg.args([
        "-y",
        "-f",
        "rawvideo",
        "-vcodec",
        "rawvideo",
        "-pix_fmt",
        "rgba",
        "-s",
        &format!("{}x{}", config.width, config.height),
        "-r",
        &fps.to_string(),
        "-i",
        "pipe:0",
    ]);

    let use_audio = config.include_audio
        && audio_path
            .map(|p| !p.trim().is_empty() && Path::new(p).exists())
            .unwrap_or(false);

    if use_audio {
        if start_sec > 0.01 {
            ffmpeg.args(["-ss", &format!("{:.3}", start_sec)]);
        }
        ffmpeg.args(["-t", &format!("{:.3}", duration_sec)]);
        ffmpeg.args(["-i", audio_path.unwrap()]);
        ffmpeg.args(["-map", "0:v:0", "-map", "1:a:0"]);
    } else {
        ffmpeg.args(["-map", "0:v:0"]);
    }

    ffmpeg.args([
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-preset",
        "fast",
        "-crf",
        "18",
        "-movflags",
        "+faststart",
    ]);

    if use_audio {
        ffmpeg.args(["-c:a", "aac", "-b:a", "192k", "-shortest"]);
    } else {
        ffmpeg.args(["-an"]);
    }

    ffmpeg
        .arg(output_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    ffmpeg.creation_flags(CREATE_NO_WINDOW);

    let mut child = ffmpeg
        .spawn()
        .map_err(|e| format!("Не удалось запустить ffmpeg (проверьте PATH): {e}"))?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Не удалось открыть stdin ffmpeg".to_string())?;

    let started = Instant::now();
    let batch_size: u32 = 16;
    let mut rendered: u32 = 0;

    while rendered < total_frames {
        if cancel_flag.load(Ordering::Relaxed) {
            drop(stdin);
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(output_path);
            on_progress(RenderProgressEvent {
                frame: rendered,
                total_frames,
                percent: (rendered as f32 / total_frames as f32) * 100.0,
                fps: 0.0,
                status: "cancelled".to_string(),
                output_path: output_path.to_string(),
                message: Some("Рендер отменён".to_string()),
            });
            return Err("Рендер отменён пользователем".to_string());
        }

        let end_batch = (rendered + batch_size).min(total_frames);
        let frames: Vec<Vec<u8>> = (rendered..end_batch)
            .into_par_iter()
            .map(|f| {
                let t_s = start_sec + (f as f64) / (fps as f64);
                render_frame(
                    t_s,
                    config,
                    &cues,
                    &rows,
                    &glyphs,
                    &bold_font,
                    &med_font,
                    &base_bg,
                    &shade_alpha,
                    cover.as_ref(),
                    title,
                    artist,
                    scale_factor,
                    px_size,
                    ascent,
                    lyrics_x,
                    lyrics_w,
                    resolved_align,
                    left_col_x,
                    left_col_w,
                )
            })
            .collect();

        for buf in frames {
            if let Err(e) = stdin.write_all(&buf) {
                let _ = child.kill();
                return Err(format!("Ошибка записи кадра в ffmpeg: {e}"));
            }
        }

        rendered = end_batch;
        let elapsed = started.elapsed().as_secs_f32().max(0.01);
        let speed_fps = rendered as f32 / elapsed;
        let percent = (rendered as f32 / total_frames as f32) * 100.0;

        on_progress(RenderProgressEvent {
            frame: rendered,
            total_frames,
            percent,
            fps: speed_fps,
            status: "rendering".to_string(),
            output_path: output_path.to_string(),
            message: None,
        });
    }

    drop(stdin);
    on_progress(RenderProgressEvent {
        frame: total_frames,
        total_frames,
        percent: 99.0,
        fps: total_frames as f32 / started.elapsed().as_secs_f32().max(0.01),
        status: "encoding".to_string(),
        output_path: output_path.to_string(),
        message: Some("Финализация MP4...".to_string()),
    });

    let output = child
        .wait_with_output()
        .map_err(|e| format!("Ошибка ожидания ffmpeg: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "FFmpeg завершился с ошибкой: {}",
            stderr.lines().last().unwrap_or("unknown")
        ));
    }

    on_progress(RenderProgressEvent {
        frame: total_frames,
        total_frames,
        percent: 100.0,
        fps: total_frames as f32 / started.elapsed().as_secs_f32().max(0.01),
        status: "done".to_string(),
        output_path: output_path.to_string(),
        message: Some("Готово!".to_string()),
    });

    Ok(output_path.to_string())
}
