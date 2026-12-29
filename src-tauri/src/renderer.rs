use std::collections::HashMap;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::lyrics::types::LyricLine;
use crate::translit::build_transcription;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

static MANROPE_EXTRABOLD: &[u8] = include_bytes!("../assets/fonts/Manrope-ExtraBold.ttf");
static MANROPE_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Manrope-Medium.ttf");

fn default_true() -> bool { true }
fn default_mode() -> String { "letter".to_string() }
fn default_font() -> String { "Manrope".to_string() }
fn default_align() -> String { "left".to_string() }
fn default_100() -> f32 { 100.0 }
fn default_row_gap() -> f32 { 13.0 }
fn default_line_height() -> f32 { 1.4 }
fn default_bg_gap() -> f32 { -2.0 }
fn default_bg_scale() -> f32 { 68.0 }
fn default_roman_gap() -> f32 { 1.0 }
fn default_cover_meta_gap() -> f32 { 26.0 }
fn default_title_artist_gap() -> f32 { 8.0 }
fn default_white() -> String { "#ffffff".to_string() }
fn default_bg_type() -> String { "orbits".to_string() }
fn default_bg_solid() -> String { "#121212".to_string() }
fn default_bg_grad_start() -> String { "#1e293b".to_string() }
fn default_bg_grad_end() -> String { "#0f172a".to_string() }
fn default_135() -> f32 { 135.0 }
fn default_bg_dim() -> f32 { 0.35 }
fn default_ru() -> String { "ru".to_string() }
fn default_45() -> f32 { 45.0 }
fn default_640() -> f32 { 640.0 }
fn default_past_min_op() -> f32 { 0.16 }
fn default_upcoming_op() -> f32 { 0.60 }
fn default_blur_max() -> f32 { 2.5 }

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
    pub font_family: String,
    #[serde(default = "default_100")]
    pub text_scale: f32,
    #[serde(default = "default_100")]
    pub cover_scale: f32,
    #[serde(default = "default_100")]
    pub title_scale: f32,
    #[serde(default = "default_100")]
    pub artist_scale: f32,
    #[serde(default = "default_row_gap")]
    pub row_gap_px: f32,
    #[serde(default = "default_line_height")]
    pub line_height_mult: f32,
    #[serde(default = "default_bg_gap")]
    pub bg_vocal_gap_px: f32,
    #[serde(default = "default_bg_scale")]
    pub bg_vocal_scale: f32,
    #[serde(default = "default_roman_gap")]
    pub roman_gap_px: f32,
    #[serde(default = "default_cover_meta_gap")]
    pub cover_meta_gap_px: f32,
    #[serde(default = "default_title_artist_gap")]
    pub title_artist_gap_px: f32,
    #[serde(default = "default_100")]
    pub columns_gap_scale: f32,
    #[serde(default = "default_align")]
    pub text_align: String, // "left" | "center" | "right"
    #[serde(default = "default_align")]
    pub meta_align: String, // "left" | "center" | "right"
    #[serde(default = "default_true")]
    pub show_cover: bool,
    #[serde(default = "default_true")]
    pub show_title: bool,
    #[serde(default = "default_true")]
    pub show_artist: bool,
    #[serde(default = "default_true")]
    pub animated_background: bool,
    #[serde(default = "default_true")]
    pub split_bg_vocals: bool,
    #[serde(default = "default_true")]
    pub duet_alignment: bool,
    #[serde(default)]
    pub show_romanization: bool,
    #[serde(default)]
    pub show_translation: bool,
    #[serde(default = "default_ru")]
    pub translation_lang: String,
    #[serde(default = "default_roman_gap")]
    pub translation_gap_px: f32,
    #[serde(default)]
    pub transparent_background: bool,
    #[serde(default = "default_white")]
    pub text_color: String,
    #[serde(default = "default_white")]
    pub inactive_text_color: String,
    #[serde(default = "default_white")]
    pub glow_color: String,
    #[serde(default = "default_100")]
    pub glow_intensity: f32,
    #[serde(default = "default_bg_type")]
    pub bg_type: String, // "orbits" | "solid" | "gradient" | "image" | "video" | "transparent"
    #[serde(default = "default_bg_solid")]
    pub bg_solid_color: String,
    #[serde(default = "default_bg_grad_start")]
    pub bg_gradient_start: String,
    #[serde(default = "default_bg_grad_end")]
    pub bg_gradient_end: String,
    #[serde(default = "default_135")]
    pub bg_gradient_angle: f32,
    #[serde(default)]
    pub bg_media_path: Option<String>,
    #[serde(default)]
    pub bg_media_url: Option<String>,
    #[serde(default)]
    pub bg_blur_px: f32,
    #[serde(default = "default_bg_dim")]
    pub bg_dim_opacity: f32,
    #[serde(default)]
    pub intro_outro_split: bool,
    #[serde(default = "default_640")]
    pub row_transition_ms: f32,
    #[serde(default = "default_45")]
    pub row_stagger_ms: f32,
    #[serde(default = "default_blur_max")]
    pub max_line_blur_px: f32,
    #[serde(default = "default_past_min_op")]
    pub past_min_opacity: f32,
    #[serde(default = "default_upcoming_op")]
    pub upcoming_base_opacity: f32,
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
// Auto-detect Hardware GPU H.264 Encoder (NVENC / AMF / QSV -> fallback x264)
// ============================================================================
#[derive(Clone, Copy, Debug)]
enum VideoEncoder {
    Nvenc,
    Amf,
    Qsv,
    X264,
}

static DETECTED_ENCODER: OnceLock<VideoEncoder> = OnceLock::new();

fn detect_video_encoder() -> VideoEncoder {
    *DETECTED_ENCODER.get_or_init(|| {
        for (name, enc) in [
            ("h264_nvenc", VideoEncoder::Nvenc),
            ("h264_amf", VideoEncoder::Amf),
            ("h264_qsv", VideoEncoder::Qsv),
        ] {
            let mut cmd = Command::new(crate::ytmusic::resolve_tool_bin("ffmpeg"));
            cmd.args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=256x256:d=0.05",
                "-c:v",
                name,
                "-f",
                "null",
                "-",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
            #[cfg(target_os = "windows")]
            cmd.creation_flags(CREATE_NO_WINDOW);
            if let Ok(status) = cmd.status() {
                if status.success() {
                    return enc;
                }
            }
        }
        VideoEncoder::X264
    })
}

// ============================================================================
// Exact CSS cubic-bezier(x1, y1, x2, y2) solver (1:1 TesifyV2!)
// ============================================================================
#[derive(Clone, Copy)]
struct CubicBezier {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

impl CubicBezier {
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

#[inline]
fn row_stagger_delay_ms(index: usize, lead: usize, stagger_ms: f64) -> f64 {
    let dist = index.saturating_sub(lead).min(5);
    dist as f64 * stagger_ms
}

#[inline]
fn css_px_scale(font: &FontArc, css_px: f32) -> PxScale {
    let upem = font.units_per_em().unwrap_or(1000.0);
    let h = font.height_unscaled();
    PxScale::from(css_px * (h / upem))
}

// ============================================================================
// Cue Model (exact port of TesifyV2 timing.ts)
// ============================================================================
#[derive(Debug, Clone)]
struct CueWord {
    text: String,
    start_s: f64,
    end_s: f64,
}

#[derive(Debug, Clone)]
enum CueKind {
    Lyrics {
        words: Vec<CueWord>,
        bg_words: Vec<CueWord>,
        romanization: Option<String>,
        translation: Option<String>,
        is_duet_right: bool,
    },
    Countdown,
}

#[derive(Debug, Clone)]
struct Cue {
    start_s: f64,
    end_s: f64,
    kind: CueKind,
}

fn build_line_words(line: &LyricLine, next_start_s: f64) -> Vec<CueWord> {
    let start_s = line.time_ms as f64 / 1000.0;
    let mut words: Vec<CueWord> = Vec::new();
    if !line.words.is_empty() {
        for (wi, w) in line.words.iter().enumerate() {
            let ws = w.start_ms as f64 / 1000.0;
            let w_explicit_end = w.end_ms as f64 / 1000.0;
            let next_ws = line.words.get(wi + 1).map(|nw| nw.start_ms as f64 / 1000.0);
            let we = if let Some(nws) = next_ws {
                if nws > ws + 0.04 && (w_explicit_end <= ws + 0.06 || nws >= w_explicit_end - 0.02) {
                    let delta = nws - ws;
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
                    ws + 0.5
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
        let explicit_end_s = line.end_ms.map(|e| e as f64 / 1000.0).filter(|&e| e > start_s);
        let span_end = explicit_end_s.unwrap_or(next_start_s);
        let span = (span_end - start_s).max(0.3) * 0.92;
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
    words
}

fn is_open_paren(c: char) -> bool {
    c == '(' || c == '（'
}

fn is_close_paren(c: char) -> bool {
    c == ')' || c == '）'
}

fn is_orphan_punct(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| matches!(c, ',' | '.' | ';' | ':' | '!' | '?' | '-' | '—' | '–'))
}

fn strip_outer_parens_from_bg(bg_words: &mut Vec<CueWord>) {
    if bg_words.is_empty() {
        return;
    }
    let starts_open = bg_words
        .first()
        .and_then(|w| w.text.chars().next())
        .map(is_open_paren)
        .unwrap_or(false);
    let ends_close = bg_words
        .last()
        .and_then(|w| w.text.chars().last())
        .map(is_close_paren)
        .unwrap_or(false);
    if starts_open && ends_close {
        if let Some(first) = bg_words.first_mut() {
            let mut chars = first.text.chars();
            chars.next();
            first.text = chars.as_str().trim_start().to_string();
        }
        if let Some(last) = bg_words.last_mut() {
            let mut chars = last.text.chars();
            chars.next_back();
            last.text = chars.as_str().trim_end().to_string();
        }
        bg_words.retain(|w| !w.text.trim().is_empty());
    }
}

/// Extract balanced `(...)` / `（...）` spans into parallel backing vocal words,
/// preserving exact per-word timing (or proportional timing inside mixed tokens).
fn split_parenthesized_words(words: Vec<CueWord>) -> (Vec<CueWord>, Vec<CueWord>) {
    if words.is_empty() {
        return (words, Vec::new());
    }

    let word_chars: Vec<Vec<char>> = words.iter().map(|w| w.text.chars().collect()).collect();
    let total_chars: usize = word_chars.iter().map(|v| v.len()).sum();
    let mut in_bg = vec![false; total_chars];
    let mut outer_paren = vec![false; total_chars];
    let mut stack: Vec<usize> = Vec::new();
    let mut flat_idx = 0usize;
    let mut any_bg = false;

    for chars in &word_chars {
        for &ch in chars {
            if is_open_paren(ch) {
                stack.push(flat_idx);
            } else if is_close_paren(ch) {
                if let Some(open_idx) = stack.pop() {
                    if stack.is_empty() && flat_idx > open_idx + 1 {
                        outer_paren[open_idx] = true;
                        outer_paren[flat_idx] = true;
                        for flag in &mut in_bg[(open_idx + 1)..flat_idx] {
                            *flag = true;
                        }
                        any_bg = true;
                    }
                }
            }
            flat_idx += 1;
        }
    }

    if !any_bg {
        return (words, Vec::new());
    }

    let mut main_out: Vec<CueWord> = Vec::new();
    let mut bg_out: Vec<CueWord> = Vec::new();
    let mut cursor = 0usize;

    for (wi, w) in words.iter().enumerate() {
        let chars = &word_chars[wi];
        let mut runs: Vec<(bool, String)> = Vec::new();

        for (ci, &ch) in chars.iter().enumerate() {
            let gidx = cursor + ci;
            if outer_paren[gidx] {
                continue;
            }
            let bg = in_bg[gidx];
            if let Some((last_bg, last_str)) = runs.last_mut() {
                if *last_bg == bg {
                    last_str.push(ch);
                    continue;
                }
            }
            runs.push((bg, ch.to_string()));
        }
        cursor += chars.len();

        // Attach trailing punctuation directly after `)` to the bg run so no orphan `,` sits on main
        if runs.len() == 2 && runs[0].0 && !runs[1].0 && is_orphan_punct(runs[1].1.trim()) {
            let punct = runs.pop().unwrap().1;
            runs[0].1.push_str(&punct);
        }

        let cleaned: Vec<(bool, String)> = runs
            .into_iter()
            .filter_map(|(bg, s)| {
                let t = s.trim().to_string();
                (!t.is_empty()).then_some((bg, t))
            })
            .collect();

        if cleaned.is_empty() {
            continue;
        }
        if cleaned.len() == 1 {
            let (bg, text) = cleaned.into_iter().next().unwrap();
            let cw = CueWord {
                text,
                start_s: w.start_s,
                end_s: w.end_s,
            };
            if bg {
                bg_out.push(cw);
            } else {
                main_out.push(cw);
            }
        } else {
            let span = (w.end_s - w.start_s).max(0.04);
            let sum_len: usize = cleaned.iter().map(|(_, s)| s.chars().count()).sum::<usize>().max(1);
            let mut acc = 0usize;
            for (bg, text) in cleaned {
                let len = text.chars().count().max(1);
                let rs = w.start_s + span * (acc as f64 / sum_len as f64);
                let re = w.start_s + span * ((acc + len) as f64 / sum_len as f64);
                let cw = CueWord {
                    text,
                    start_s: rs,
                    end_s: re.max(rs + 0.04),
                };
                if bg {
                    bg_out.push(cw);
                } else {
                    main_out.push(cw);
                }
                acc += len;
            }
        }
    }

    if bg_out.is_empty() {
        return (words, Vec::new());
    }
    (main_out, bg_out)
}

fn build_lyric_cues(
    lines: &[LyricLine],
    offset_s: f64,
    split_bg_vocals: bool,
    duet_alignment: bool,
    show_romanization: bool,
    show_translation: bool,
    suppress_initial_countdown: bool,
) -> Vec<Cue> {
    let mut cues: Vec<Cue> = Vec::new();
    let mut sung_until = -offset_s;

    for (idx, line) in lines.iter().enumerate() {
        let start_s = line.time_ms as f64 / 1000.0;
        let next_start_s = lines
            .get(idx + 1)
            .map(|l| l.time_ms as f64 / 1000.0)
            .unwrap_or(start_s + 4.0);
        let explicit_end_s = line.end_ms.map(|e| e as f64 / 1000.0).filter(|&e| e > start_s);
        let base_end_s = explicit_end_s.unwrap_or_else(|| next_start_s.min(start_s + 4.0));

        let raw_words = build_line_words(line, next_start_s);
        let (main_words, mut bg_words) = if split_bg_vocals {
            let (m, mut inline_bg) = split_parenthesized_words(raw_words);
            if let Some(bg_line) = line.background.as_deref() {
                let mut struct_bg = build_line_words(bg_line, next_start_s);
                strip_outer_parens_from_bg(&mut struct_bg);
                inline_bg.extend(struct_bg);
            }
            inline_bg.sort_by(|a, b| a.start_s.partial_cmp(&b.start_s).unwrap_or(std::cmp::Ordering::Equal));
            (m, inline_bg)
        } else {
            (raw_words, Vec::new())
        };

        // If the entire line was in parentheses (or bg-only) and overlaps the previous main line,
        // attach it directly as the previous line's parallel backing sub-line!
        if split_bg_vocals && main_words.is_empty() && !bg_words.is_empty() {
            if let Some(prev) = cues.last_mut() {
                let prev_start = prev.start_s;
                let prev_end = prev.end_s;
                if let CueKind::Lyrics {
                    words: prev_main,
                    bg_words: prev_bg,
                    ..
                } = &mut prev.kind
                {
                    if !prev_main.is_empty() && start_s >= prev_start - 0.15 && start_s < prev_end - 0.05 {
                        let bg_end = bg_words.last().map(|w| w.end_s).unwrap_or(base_end_s);
                        prev_bg.append(&mut bg_words);
                        prev_bg.sort_by(|a, b| {
                            a.start_s.partial_cmp(&b.start_s).unwrap_or(std::cmp::Ordering::Equal)
                        });
                        prev.end_s = prev.end_s.max(base_end_s).max(bg_end);
                        sung_until = sung_until.max(prev.end_s);
                        continue;
                    }
                }
            }
        }

        if main_words.is_empty() && bg_words.is_empty() {
            continue;
        }

        if start_s - sung_until > 5.0 && !(suppress_initial_countdown && cues.is_empty()) {
            cues.push(Cue {
                start_s: sung_until,
                end_s: start_s,
                kind: CueKind::Countdown,
            });
        }

        let last_main_end = main_words.last().map(|w| w.end_s).unwrap_or(base_end_s);
        let last_bg_end = bg_words.last().map(|w| w.end_s).unwrap_or(base_end_s);
        let end_s = base_end_s.max(last_main_end).max(last_bg_end);
        sung_until = sung_until.max(end_s);

        let is_duet_right = duet_alignment && line.alignment.as_deref() == Some("end");
        let romanization = if show_romanization {
            let main_plain = if !main_words.is_empty() {
                main_words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
            } else {
                bg_words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
            };
            build_transcription(&main_plain, line.romanization.as_deref())
        } else {
            None
        };

        let translation = if show_translation {
            line.translation
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        } else {
            None
        };

        cues.push(Cue {
            start_s,
            end_s,
            kind: CueKind::Lyrics {
                words: main_words,
                bg_words,
                romanization,
                translation,
                is_duet_right,
            },
        });
    }

    cues
}

#[inline]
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
// Pre-laid-out Row + Pre-Baked 1-Channel Alpha Blur Pyramid!
// ============================================================================
#[derive(Clone, Copy, PartialEq, Eq)]
enum LetterKind {
    Main,
    Bg,
    Roman,
    Translation,
}

#[derive(Clone)]
struct LayoutLetter {
    ch: char,
    x: f32,
    y: f32,
    letter_idx: usize,
    word_letter_count: usize,
    word_start_s: f64,
    word_end_s: f64,
    kind: LetterKind,
}

struct CachedGlyph {
    width: usize,
    height: usize,
    min_x: i32,
    min_y: i32,
    alpha: Vec<u8>,
}

struct LayoutRow {
    offset_top: f32,
    height: f32,
    is_countdown: bool,
    origin_ratio_x: f32,
    start_s: f64,
    end_s: f64,
    letters: Vec<LayoutLetter>,
    /// Tight horizontal crop inside `lyrics_w` so inactive/active masks are minimal!
    bbox_x: i32,
    mask_w: usize,
    mask_h: usize,
    pad: i32,
    /// Pre-baked 1-channel `u8` masks indexed by blur radius `0..=max_blur_r`!
    /// Inactive rows (~12 of 13 on screen) do ZERO rasterization & ZERO blur per frame!
    blur_masks: Vec<Vec<u8>>,
}

fn load_fonts(family: &str) -> (FontArc, FontArc) {
    let manrope_bold = FontArc::try_from_slice(MANROPE_EXTRABOLD).expect("embedded Manrope ExtraBold");
    let manrope_med = FontArc::try_from_slice(MANROPE_MEDIUM).expect("embedded Manrope Medium");

    if let Some(custom_path) = crate::fonts::find_custom_font_path(family) {
        if let Ok(bytes) = std::fs::read(&custom_path) {
            if let Ok(f) = FontArc::try_from_vec(bytes) {
                return (f.clone(), f);
            }
        }
    }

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

/// Fast O(N) 1-channel `u8` 2-pass separable box blur (4x faster than RGBA!)
fn blur_alpha_1ch(src_in: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    if r == 0 || w < 2 || h < 2 {
        return src_in.to_vec();
    }
    let mut buf = src_in.to_vec();
    let mut tmp = vec![0u8; buf.len()];
    let div = (2 * r + 1) as u32;
    let wm1 = w - 1;
    let hm1 = h - 1;

    for _ in 0..2 {
        // Horizontal
        for y in 0..h {
            let row = y * w;
            let mut sum = buf[row] as u32 * (r as u32 + 1);
            for i in 1..=r {
                sum += buf[row + i.min(wm1)] as u32;
            }
            for x in 0..w {
                tmp[row + x] = (sum / div) as u8;
                sum = sum + buf[row + (x + r + 1).min(wm1)] as u32 - buf[row + x.saturating_sub(r)] as u32;
            }
        }
        // Vertical
        for x in 0..w {
            let mut sum = tmp[x] as u32 * (r as u32 + 1);
            for i in 1..=r {
                sum += tmp[i.min(hm1) * w + x] as u32;
            }
            for y in 0..h {
                buf[y * w + x] = (sum / div) as u8;
                sum = sum + tmp[(y + r + 1).min(hm1) * w + x] as u32 - tmp[y.saturating_sub(r) * w + x] as u32;
            }
        }
    }
    buf
}

struct BakedLayout {
    rows: Vec<LayoutRow>,
    glyphs: HashMap<char, CachedGlyph>,
    bg_glyphs: HashMap<char, CachedGlyph>,
    roman_glyphs: HashMap<char, CachedGlyph>,
    bg_ascent: f32,
    roman_ascent: f32,
}

#[allow(clippy::too_many_arguments)]
fn layout_and_bake_rows(
    cues: &[Cue],
    bold_font: &FontArc,
    med_font: &FontArc,
    px_size: f32,
    ascent: f32,
    line_height_mult: f32,
    bg_vocal_scale: f32,
    bg_vocal_gap_px: f32,
    roman_gap_px: f32,
    translation_gap_px: f32,
    max_width: f32,
    default_align: &str,
    pad_v: f32,
    top_pad: f32,
    max_blur_px: f32,
    scale_factor: f32,
) -> BakedLayout {
    let scale = css_px_scale(bold_font, px_size);
    let scaled = bold_font.as_scaled(scale);
    let line_height = px_size * line_height_mult.clamp(1.0, 2.0);
    let letter_spacing = -0.9 * (px_size / 42.0);
    let space_adv = scaled.h_advance(bold_font.glyph_id(' '));

    let bg_px_size = (px_size * (bg_vocal_scale.clamp(45.0, 100.0) / 100.0)).max(11.0);
    let bg_scale = css_px_scale(bold_font, bg_px_size);
    let bg_scaled = bold_font.as_scaled(bg_scale);
    let bg_line_height = bg_px_size * 1.32;
    let bg_font_h = bg_scaled.ascent() - bg_scaled.descent();
    let bg_ascent = (bg_line_height - bg_font_h) * 0.5 + bg_scaled.ascent();
    let bg_letter_spacing = -0.6 * (bg_px_size / 42.0);
    let bg_space_adv = bg_scaled.h_advance(bold_font.glyph_id(' '));

    let roman_px_size = (px_size * 0.48).max(10.0);
    let roman_scale = css_px_scale(med_font, roman_px_size);
    let roman_scaled = med_font.as_scaled(roman_scale);
    let roman_line_height = roman_px_size * 1.35;
    let roman_font_h = roman_scaled.ascent() - roman_scaled.descent();
    let roman_ascent = (roman_line_height - roman_font_h) * 0.5 + roman_scaled.ascent();
    let roman_letter_spacing = -0.2 * (roman_px_size / 42.0);
    let roman_space_adv = roman_scaled.h_advance(med_font.glyph_id(' '));

    let mut glyphs: HashMap<char, CachedGlyph> = HashMap::new();
    let mut bg_glyphs: HashMap<char, CachedGlyph> = HashMap::new();
    let mut roman_glyphs: HashMap<char, CachedGlyph> = HashMap::new();
    for ch in "0123456789:-".chars() {
        if let Some(g) = cache_glyph_for(bold_font, px_size, ch) {
            glyphs.insert(ch, g);
        }
    }

    let has_any_duet = cues
        .iter()
        .any(|c| matches!(c.kind, CueKind::Lyrics { is_duet_right: true, .. }));

    let max_blur_r = (max_blur_px.ceil() as usize).min(32);
    let row_pad = ((max_blur_r as i32) * 2 + (14.0 * scale_factor) as i32).max(16);

    let mut rows_out = Vec::with_capacity(cues.len());
    let mut cursor_y = top_pad;

    for cue in cues {
        match &cue.kind {
            CueKind::Countdown => {
                let h = line_height + pad_v * 2.0;
                let base_origin = match default_align {
                    "center" => 0.5,
                    "right" => 1.0,
                    _ => 0.0,
                };
                rows_out.push(LayoutRow {
                    offset_top: cursor_y,
                    height: h,
                    is_countdown: true,
                    origin_ratio_x: base_origin,
                    start_s: cue.start_s,
                    end_s: cue.end_s,
                    letters: Vec::new(),
                    bbox_x: 0,
                    mask_w: 0,
                    mask_h: 0,
                    pad: row_pad,
                    blur_masks: Vec::new(),
                });
                cursor_y += h;
            }
            CueKind::Lyrics {
                words,
                bg_words,
                romanization,
                translation,
                is_duet_right,
            } => {
                let row_align = if has_any_duet {
                    if *is_duet_right { "right" } else { "left" }
                } else {
                    default_align
                };
                let origin_ratio_x = match row_align {
                    "center" => 0.5,
                    "right" => 1.0,
                    _ => 0.0,
                };

                // 1. Wrap main vocal words
                let mut wrapped_main: Vec<Vec<LayoutLetter>> = Vec::new();
                if !words.is_empty() {
                    let mut cur_line: Vec<LayoutLetter> = Vec::new();
                    let mut cur_x = 0.0f32;
                    for w in words {
                        let chars: Vec<char> = w.text.chars().collect();
                        let w_count = chars.len().max(1);
                        let mut word_w = 0.0f32;
                        for &ch in &chars {
                            if ch != ' ' && !glyphs.contains_key(&ch) {
                                if let Some(g) = cache_glyph_for(bold_font, px_size, ch) {
                                    glyphs.insert(ch, g);
                                }
                            }
                            word_w += (scaled.h_advance(bold_font.glyph_id(ch)) + letter_spacing).max(1.0);
                        }
                        let needed = if cur_line.is_empty() { word_w } else { space_adv + word_w };
                        if !cur_line.is_empty() && cur_x + needed > max_width {
                            wrapped_main.push(std::mem::take(&mut cur_line));
                            cur_x = 0.0;
                        }
                        if !cur_line.is_empty() {
                            cur_x += space_adv;
                        }
                        for (li, ch) in chars.into_iter().enumerate() {
                            let adv = (scaled.h_advance(bold_font.glyph_id(ch)) + letter_spacing).max(1.0);
                            cur_line.push(LayoutLetter {
                                ch,
                                x: cur_x,
                                y: 0.0,
                                letter_idx: li,
                                word_letter_count: w_count,
                                word_start_s: w.start_s,
                                word_end_s: w.end_s,
                                kind: LetterKind::Main,
                            });
                            cur_x += adv;
                        }
                    }
                    if !cur_line.is_empty() {
                        wrapped_main.push(cur_line);
                    }
                }

                // 2. Wrap parallel backing vocal sub-line words (smaller font, tight vertical gap!)
                let mut wrapped_bg: Vec<Vec<LayoutLetter>> = Vec::new();
                if !bg_words.is_empty() {
                    let mut cur_line: Vec<LayoutLetter> = Vec::new();
                    let mut cur_x = 0.0f32;
                    for w in bg_words {
                        let chars: Vec<char> = w.text.chars().collect();
                        let w_count = chars.len().max(1);
                        let mut word_w = 0.0f32;
                        for &ch in &chars {
                            if ch != ' ' && !bg_glyphs.contains_key(&ch) {
                                if let Some(g) = cache_glyph_for(bold_font, bg_px_size, ch) {
                                    bg_glyphs.insert(ch, g);
                                }
                            }
                            word_w += (bg_scaled.h_advance(bold_font.glyph_id(ch)) + bg_letter_spacing).max(1.0);
                        }
                        let needed = if cur_line.is_empty() { word_w } else { bg_space_adv + word_w };
                        if !cur_line.is_empty() && cur_x + needed > max_width {
                            wrapped_bg.push(std::mem::take(&mut cur_line));
                            cur_x = 0.0;
                        }
                        if !cur_line.is_empty() {
                            cur_x += bg_space_adv;
                        }
                        for (li, ch) in chars.into_iter().enumerate() {
                            let adv = (bg_scaled.h_advance(bold_font.glyph_id(ch)) + bg_letter_spacing).max(1.0);
                            cur_line.push(LayoutLetter {
                                ch,
                                x: cur_x,
                                y: 0.0,
                                letter_idx: li,
                                word_letter_count: w_count,
                                word_start_s: w.start_s,
                                word_end_s: w.end_s,
                                kind: LetterKind::Bg,
                            });
                            cur_x += adv;
                        }
                    }
                    if !cur_line.is_empty() {
                        wrapped_bg.push(cur_line);
                    }
                }

                // 3. Wrap optional transcription / romanization sub-line
                let mut wrapped_roman: Vec<Vec<LayoutLetter>> = Vec::new();
                if let Some(ref rom) = romanization {
                    let mut cur_line: Vec<LayoutLetter> = Vec::new();
                    let mut cur_x = 0.0f32;
                    for word in rom.split_whitespace() {
                        let chars: Vec<char> = word.chars().collect();
                        let mut word_w = 0.0f32;
                        for &ch in &chars {
                            if ch != ' ' && !roman_glyphs.contains_key(&ch) {
                                if let Some(g) = cache_glyph_for(med_font, roman_px_size, ch) {
                                    roman_glyphs.insert(ch, g);
                                }
                            }
                            word_w += (roman_scaled.h_advance(med_font.glyph_id(ch)) + roman_letter_spacing).max(1.0);
                        }
                        let needed = if cur_line.is_empty() { word_w } else { roman_space_adv + word_w };
                        if !cur_line.is_empty() && cur_x + needed > max_width {
                            wrapped_roman.push(std::mem::take(&mut cur_line));
                            cur_x = 0.0;
                        }
                        if !cur_line.is_empty() {
                            cur_x += roman_space_adv;
                        }
                        for ch in chars {
                            let adv = (roman_scaled.h_advance(med_font.glyph_id(ch)) + roman_letter_spacing).max(1.0);
                            cur_line.push(LayoutLetter {
                                ch,
                                x: cur_x,
                                y: 0.0,
                                letter_idx: 0,
                                word_letter_count: 1,
                                word_start_s: cue.start_s,
                                word_end_s: cue.end_s,
                                kind: LetterKind::Roman,
                            });
                            cur_x += adv;
                        }
                    }
                    if !cur_line.is_empty() {
                        wrapped_roman.push(cur_line);
                    }
                }

                let main_lines = wrapped_main.len();
                let bg_lines = wrapped_bg.len();
                let roman_lines = wrapped_roman.len();
                let mut flat = Vec::new();
                let mut min_lx = i32::MAX;
                let mut max_lx = i32::MIN;

                for (ri, rline) in wrapped_main.into_iter().enumerate() {
                    let rw = rline
                        .last()
                        .map(|l| l.x + scaled.h_advance(bold_font.glyph_id(l.ch)))
                        .unwrap_or(0.0);
                    let x_off = match row_align {
                        "center" => (max_width - rw) * 0.5,
                        "right" => (max_width - rw).max(0.0),
                        _ => 0.0,
                    };
                    let y = pad_v + ri as f32 * line_height;
                    for mut lt in rline {
                        lt.x += x_off;
                        lt.y = y;
                        if let Some(g) = glyphs.get(&lt.ch) {
                            let gx0 = lt.x.round() as i32 + g.min_x;
                            let gx1 = gx0 + g.width as i32;
                            min_lx = min_lx.min(gx0);
                            max_lx = max_lx.max(gx1);
                        }
                        flat.push(lt);
                    }
                }

                let eff_pad_v = if main_lines == 0 && bg_lines > 0 {
                    (pad_v * 0.65).max(0.0)
                } else {
                    pad_v
                };
                // Configurable gap between main vocal line and background vocal sub-line
                let bg_top_y = if main_lines > 0 {
                    pad_v + main_lines as f32 * line_height + bg_vocal_gap_px * scale_factor
                } else {
                    eff_pad_v
                };

                for (ri, rline) in wrapped_bg.into_iter().enumerate() {
                    let rw = rline
                        .last()
                        .map(|l| l.x + bg_scaled.h_advance(bold_font.glyph_id(l.ch)))
                        .unwrap_or(0.0);
                    let x_off = match row_align {
                        "center" => (max_width - rw) * 0.5,
                        "right" => (max_width - rw).max(0.0),
                        _ => 0.0,
                    };
                    let y = bg_top_y + ri as f32 * bg_line_height;
                    for mut lt in rline {
                        lt.x += x_off;
                        lt.y = y;
                        if let Some(g) = bg_glyphs.get(&lt.ch) {
                            let gx0 = lt.x.round() as i32 + g.min_x;
                            let gx1 = gx0 + g.width as i32;
                            min_lx = min_lx.min(gx0);
                            max_lx = max_lx.max(gx1);
                        }
                        flat.push(lt);
                    }
                }

                let after_vocals_y = if main_lines > 0 && bg_lines > 0 {
                    bg_top_y + bg_lines as f32 * bg_line_height
                } else if main_lines == 0 && bg_lines > 0 {
                    eff_pad_v + bg_lines as f32 * bg_line_height
                } else {
                    pad_v + main_lines.max(1) as f32 * line_height
                };

                let roman_top_y = after_vocals_y + roman_gap_px * scale_factor;
                for (ri, rline) in wrapped_roman.into_iter().enumerate() {
                    let rw = rline
                        .last()
                        .map(|l| l.x + roman_scaled.h_advance(med_font.glyph_id(l.ch)))
                        .unwrap_or(0.0);
                    let x_off = match row_align {
                        "center" => (max_width - rw) * 0.5,
                        "right" => (max_width - rw).max(0.0),
                        _ => 0.0,
                    };
                    let y = roman_top_y + ri as f32 * roman_line_height;
                    for mut lt in rline {
                        lt.x += x_off;
                        lt.y = y;
                        if let Some(g) = roman_glyphs.get(&lt.ch) {
                            let gx0 = lt.x.round() as i32 + g.min_x;
                            let gx1 = gx0 + g.width as i32;
                            min_lx = min_lx.min(gx0);
                            max_lx = max_lx.max(gx1);
                        }
                        flat.push(lt);
                    }
                }

                // 4. Wrap optional translation sub-line
                let mut wrapped_trans: Vec<Vec<LayoutLetter>> = Vec::new();
                if let Some(tr_str) = translation.as_deref() {
                    let mut cur_line: Vec<LayoutLetter> = Vec::new();
                    let mut cur_x = 0.0f32;
                    for word in tr_str.split_whitespace() {
                        let chars: Vec<char> = word.chars().collect();
                        let mut word_w = 0.0f32;
                        for &ch in &chars {
                            if ch != ' ' && !roman_glyphs.contains_key(&ch) {
                                if let Some(g) = cache_glyph_for(med_font, roman_px_size, ch) {
                                    roman_glyphs.insert(ch, g);
                                }
                            }
                            word_w += (roman_scaled.h_advance(med_font.glyph_id(ch)) + roman_letter_spacing).max(1.0);
                        }
                        let needed = if cur_line.is_empty() { word_w } else { roman_space_adv + word_w };
                        if !cur_line.is_empty() && cur_x + needed > max_width {
                            wrapped_trans.push(std::mem::take(&mut cur_line));
                            cur_x = 0.0;
                        }
                        if !cur_line.is_empty() {
                            cur_x += roman_space_adv;
                        }
                        for ch in chars {
                            let adv = (roman_scaled.h_advance(med_font.glyph_id(ch)) + roman_letter_spacing).max(1.0);
                            cur_line.push(LayoutLetter {
                                ch,
                                x: cur_x,
                                y: 0.0,
                                letter_idx: 0,
                                word_letter_count: 1,
                                word_start_s: cue.start_s,
                                word_end_s: cue.end_s,
                                kind: LetterKind::Translation,
                            });
                            cur_x += adv;
                        }
                    }
                    if !cur_line.is_empty() {
                        wrapped_trans.push(cur_line);
                    }
                }
                let trans_lines = wrapped_trans.len();
                let after_roman_y = if roman_lines > 0 {
                    roman_top_y + roman_lines as f32 * roman_line_height
                } else {
                    after_vocals_y
                };
                let trans_top_y = after_roman_y + translation_gap_px * scale_factor;
                for (ri, rline) in wrapped_trans.into_iter().enumerate() {
                    let rw = rline
                        .last()
                        .map(|l| l.x + roman_scaled.h_advance(med_font.glyph_id(l.ch)))
                        .unwrap_or(0.0);
                    let x_off = match row_align {
                        "center" => (max_width - rw) * 0.5,
                        "right" => (max_width - rw).max(0.0),
                        _ => 0.0,
                    };
                    let y = trans_top_y + ri as f32 * roman_line_height;
                    for mut lt in rline {
                        lt.x += x_off;
                        lt.y = y;
                        if let Some(g) = roman_glyphs.get(&lt.ch) {
                            let gx0 = lt.x.round() as i32 + g.min_x;
                            let gx1 = gx0 + g.width as i32;
                            min_lx = min_lx.min(gx0);
                            max_lx = max_lx.max(gx1);
                        }
                        flat.push(lt);
                    }
                }

                let h = if trans_lines > 0 {
                    trans_top_y + trans_lines as f32 * roman_line_height + eff_pad_v
                } else if roman_lines > 0 {
                    roman_top_y + roman_lines as f32 * roman_line_height + eff_pad_v
                } else {
                    after_vocals_y + eff_pad_v
                };

                if min_lx > max_lx {
                    min_lx = 0;
                    max_lx = 4;
                }
                let bbox_x = min_lx;
                let mask_w = ((max_lx - min_lx) + row_pad * 2).max(4) as usize;
                let mask_h = (h.ceil() as i32 + row_pad * 2 + (8.0 * scale_factor) as i32).max(4) as usize;

                // Pre-bake base (r=0) crisp 1-channel alpha mask!
                let mut base_mask = vec![0u8; mask_w * mask_h];
                for lt in &flat {
                    let (g_opt, cur_ascent, weight256) = match lt.kind {
                        LetterKind::Main => (glyphs.get(&lt.ch), ascent, 256u32),
                        LetterKind::Bg => (bg_glyphs.get(&lt.ch), bg_ascent, 218u32),
                        LetterKind::Roman | LetterKind::Translation => (roman_glyphs.get(&lt.ch), roman_ascent, 168u32),
                    };
                    let Some(g) = g_opt else { continue };
                    let gx0 = row_pad + (lt.x.round() as i32 - bbox_x) + g.min_x;
                    let gy0 = row_pad + (lt.y + cur_ascent).round() as i32 + g.min_y;
                    for gy in 0..g.height {
                        let ly = gy0 + gy as i32;
                        if ly < 0 || ly >= mask_h as i32 { continue; }
                        let row_off = ly as usize * mask_w;
                        let g_off = gy * g.width;
                        for gx in 0..g.width {
                            let ga = g.alpha[g_off + gx] as u32;
                            if ga == 0 { continue; }
                            let lx = gx0 + gx as i32;
                            if lx < 0 || lx >= mask_w as i32 { continue; }
                            let s = (ga * weight256) >> 8;
                            let dst = &mut base_mask[row_off + lx as usize];
                            let d = *dst as u32;
                            *dst = (s + ((d * (255 - s) + 128) >> 8)).min(255) as u8;
                        }
                    }
                }

                // Pre-bake quantized blur pyramid (0..=max_blur_r) — zero per-frame blur on inactive rows!
                let mut blur_masks = Vec::with_capacity(max_blur_r + 1);
                blur_masks.push(base_mask);
                for r in 1..=max_blur_r {
                    blur_masks.push(blur_alpha_1ch(&blur_masks[0], mask_w, mask_h, r));
                }

                rows_out.push(LayoutRow {
                    offset_top: cursor_y,
                    height: h,
                    is_countdown: false,
                    origin_ratio_x,
                    start_s: cue.start_s,
                    end_s: cue.end_s,
                    letters: flat,
                    bbox_x,
                    mask_w,
                    mask_h,
                    pad: row_pad,
                    blur_masks,
                });
                cursor_y += h;
            }
        }
    }

    BakedLayout {
        rows: rows_out,
        glyphs,
        bg_glyphs,
        roman_glyphs,
        bg_ascent,
        roman_ascent,
    }
}

// ============================================================================
// Quarter-Res Feathered 3-Orbit Background + Fast Integer Bilinear Upscale
// ============================================================================
fn box_blur_rgba_h(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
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

fn box_blur_rgba_v(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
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
    orbit_tex: Vec<u8>,
    orbit_size: usize,
    orbit_pad_ratio: f32,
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
    let side = iw.min(ih);
    let cropped = image::imageops::crop_imm(&img, (iw - side) / 2, (ih - side) / 2, side, side).to_image();

    let card_rgba = image::imageops::resize(
        &cropped,
        card_px as u32,
        card_px as u32,
        image::imageops::FilterType::CatmullRom,
    )
    .into_raw();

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
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let didx = ((y + pad) * orbit_size + (x + pad)) * 4;
            orbit_tex[didx] = (lum + (r - lum) * 1.65).clamp(0.0, 255.0) as u8;
            orbit_tex[didx + 1] = (lum + (g - lum) * 1.65).clamp(0.0, 255.0) as u8;
            orbit_tex[didx + 2] = (lum + (b - lum) * 1.65).clamp(0.0, 255.0) as u8;
            orbit_tex[didx + 3] = 255;
        }
    }

    let mut tmp = vec![0u8; orbit_tex.len()];
    for _ in 0..3 {
        box_blur_rgba_h(&orbit_tex, &mut tmp, orbit_size, orbit_size, 18);
        box_blur_rgba_v(&tmp, &mut orbit_tex, orbit_size, orbit_size, 18);
    }

    Some(CoverAssets {
        orbit_tex,
        orbit_size,
        orbit_pad_ratio: orbit_size as f32 / inner_size as f32,
        card_rgba,
        card_size: card_px,
    })
}

fn parse_hex_rgb(hex: &str, fallback: [u8; 3]) -> [u8; 3] {
    let s = hex.trim().trim_start_matches('#');
    if s.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&s[0..2], 16),
            u8::from_str_radix(&s[2..4], 16),
            u8::from_str_radix(&s[4..6], 16),
        ) {
            return [r, g, b];
        }
    } else if s.len() == 3 {
        let mut out = [0u8; 3];
        let mut ok = true;
        for (i, ch) in s.chars().enumerate() {
            if let Some(d) = ch.to_digit(16) {
                out[i] = (d as u8) * 17;
            } else {
                ok = false;
                break;
            }
        }
        if ok {
            return out;
        }
    }
    fallback
}

fn build_solid_bg_rgb(w: usize, h: usize, color: [u8; 3]) -> Vec<u8> {
    let mut buf = vec![0u8; w * h * 3];
    for px in buf.chunks_exact_mut(3) {
        px[0] = color[0];
        px[1] = color[1];
        px[2] = color[2];
    }
    buf
}

fn build_gradient_bg_rgb(w: usize, h: usize, c0: [u8; 3], c1: [u8; 3], angle_deg: f32) -> Vec<u8> {
    let mut buf = vec![0u8; w * h * 3];
    let rad = angle_deg.to_radians();
    let dx = rad.sin();
    let dy = -rad.cos();
    let fw = w.max(1) as f32;
    let fh = h.max(1) as f32;
    for y in 0..h {
        let ny = (y as f32 / fh) - 0.5;
        let row = y * w * 3;
        for x in 0..w {
            let nx = (x as f32 / fw) - 0.5;
            let t = ((nx * dx + ny * dy) + 0.5).clamp(0.0, 1.0);
            let idx = row + x * 3;
            buf[idx] = (c0[0] as f32 + (c1[0] as f32 - c0[0] as f32) * t).round().clamp(0.0, 255.0) as u8;
            buf[idx + 1] = (c0[1] as f32 + (c1[1] as f32 - c0[1] as f32) * t).round().clamp(0.0, 255.0) as u8;
            buf[idx + 2] = (c0[2] as f32 + (c1[2] as f32 - c0[2] as f32) * t).round().clamp(0.0, 255.0) as u8;
        }
    }
    buf
}

fn load_custom_bg_image_rgb(
    path: &str,
    w: usize,
    h: usize,
    blur_px: f32,
    dim_opacity: f32,
    scale_factor: f32,
) -> Option<Vec<u8>> {
    if path.trim().is_empty() || !Path::new(path).exists() {
        return None;
    }
    let img = image::open(path).ok()?.to_rgba8();
    let (iw, ih) = img.dimensions();
    if iw == 0 || ih == 0 {
        return None;
    }
    let target_aspect = w as f32 / h.max(1) as f32;
    let img_aspect = iw as f32 / ih as f32;
    let (cw, ch, cx, cy) = if img_aspect > target_aspect {
        let new_w = ((ih as f32) * target_aspect).round().clamp(1.0, iw as f32) as u32;
        (new_w, ih, (iw - new_w) / 2, 0)
    } else {
        let new_h = ((iw as f32) / target_aspect).round().clamp(1.0, ih as f32) as u32;
        (iw, new_h, 0, (ih - new_h) / 2)
    };
    let cropped = image::imageops::crop_imm(&img, cx, cy, cw, ch).to_image();

    let rgba = if blur_px > 0.5 {
        let bw = (w / 4).max(160);
        let bh = (h / 4).max(90);
        let mut small = image::imageops::resize(
            &cropped,
            bw as u32,
            bh as u32,
            image::imageops::FilterType::Triangle,
        )
        .into_raw();
        let rad = ((blur_px * scale_factor * 0.25).round() as usize).clamp(1, 32);
        let mut tmp = vec![0u8; small.len()];
        for _ in 0..3 {
            box_blur_rgba_h(&small, &mut tmp, bw, bh, rad);
            box_blur_rgba_v(&tmp, &mut small, bw, bh, rad);
        }
        let small_img = image::RgbaImage::from_raw(bw as u32, bh as u32, small)?;
        image::imageops::resize(&small_img, w as u32, h as u32, image::imageops::FilterType::Triangle)
            .into_raw()
    } else {
        image::imageops::resize(&cropped, w as u32, h as u32, image::imageops::FilterType::CatmullRom)
            .into_raw()
    };

    let keep = (1.0 - dim_opacity.clamp(0.0, 0.95)).clamp(0.05, 1.0);
    let mut rgb = vec![0u8; w * h * 3];
    for (i, px) in rgba.chunks_exact(4).enumerate() {
        let o = i * 3;
        rgb[o] = (px[0] as f32 * keep).round() as u8;
        rgb[o + 1] = (px[1] as f32 * keep).round() as u8;
        rgb[o + 2] = (px[2] as f32 * keep).round() as u8;
    }
    Some(rgb)
}

struct VideoBgReader {
    child: std::process::Child,
    stdout: BufReader<std::process::ChildStdout>,
    frame_len: usize,
    dim_keep256: u32,
}

impl VideoBgReader {
    fn open(
        path: &str,
        w: usize,
        h: usize,
        fps: u32,
        blur_px: f32,
        dim_opacity: f32,
        scale_factor: f32,
    ) -> Option<Self> {
        if path.trim().is_empty() || !Path::new(path).exists() {
            return None;
        }
        let mut vf = format!(
            "scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},fps={fps}"
        );
        if blur_px > 0.5 {
            let sigma = (blur_px * scale_factor * 0.55).clamp(0.5, 40.0);
            vf.push_str(&format!(",gblur=sigma={sigma:.2}"));
        }
        let mut cmd = Command::new(crate::ytmusic::resolve_tool_bin("ffmpeg"));
        cmd.args([
            "-v",
            "error",
            "-stream_loop",
            "-1",
            "-i",
            path,
            "-vf",
            &vf,
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
        #[cfg(target_os = "windows")]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd.spawn().ok()?;
        let stdout = BufReader::with_capacity(4 * 1024 * 1024, child.stdout.take()?);
        let keep = (1.0 - dim_opacity.clamp(0.0, 0.95)).clamp(0.05, 1.0);
        Some(Self {
            child,
            stdout,
            frame_len: w * h * 3,
            dim_keep256: (keep * 256.0).round() as u32,
        })
    }

    fn read_frame(&mut self) -> Option<Vec<u8>> {
        let mut buf = vec![0u8; self.frame_len];
        if self.stdout.read_exact(&mut buf).is_err() {
            return None;
        }
        if self.dim_keep256 < 255 {
            let k = self.dim_keep256;
            for b in &mut buf {
                *b = ((*b as u32 * k + 128) >> 8) as u8;
            }
        }
        Some(buf)
    }
}

impl Drop for VideoBgReader {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn build_tesify_base_bg_rgb(w: usize, h: usize) -> Vec<u8> {
    let mut frame = vec![0u8; w * h * 3];
    let fw = w as f32;
    let fh = h as f32;
    for y in 0..h {
        let fy = y as f32 / fh;
        for x in 0..w {
            let fx = x as f32 / fw;
            let mut r = 38.0f32;
            let mut g = 53.0f32;
            let mut b = 59.0f32;
            let d1 = (((fx - 0.20) / 0.65).powi(2) + ((fy - 0.30) / 0.65).powi(2)).sqrt();
            if d1 < 1.0 {
                let a = 1.0 - d1;
                r += (82.0 - r) * a;
                g += (98.0 - g) * a;
                b += (111.0 - b) * a;
            }
            let d2 = (((fx - 0.85) / 0.70).powi(2) + ((fy - 0.80) / 0.70).powi(2)).sqrt();
            if d2 < 1.0 {
                let a = 1.0 - d2;
                r += (52.0 - r) * a;
                g += (95.0 - g) * a;
                b += (99.0 - b) * a;
            }
            let idx = (y * w + x) * 3;
            frame[idx] = r.clamp(0.0, 255.0) as u8;
            frame[idx + 1] = g.clamp(0.0, 255.0) as u8;
            frame[idx + 2] = b.clamp(0.0, 255.0) as u8;
        }
    }
    frame
}

fn build_tesify_shade_alpha(w: usize, h: usize) -> Vec<f32> {
    let mut alphas = vec![0.0f32; w * h];
    let fw = w as f32;
    let fh = h as f32;
    let rad = 110.0f32.to_radians();
    let dx = rad.sin();
    let dy = -rad.cos();
    for y in 0..h {
        let ny = (y as f32 / fh) - 0.5;
        for x in 0..w {
            let nx = (x as f32 / fw) - 0.5;
            let p1 = (nx * dx + ny * dy + 0.5).clamp(0.0, 1.0);
            let a1 = if p1 < 0.6 {
                0.361 + (0.071 - 0.361) * (p1 / 0.6)
            } else {
                0.071 + (0.169 - 0.071) * ((p1 - 0.6) / 0.4)
            };
            let a2 = 0.094 + (0.314 - 0.094) * (y as f32 / fh);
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
fn draw_orbit_layer_rgb(
    bg: &mut [u8],
    bw_px: usize,
    bh_px: usize,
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
    let w_f = bw_px as f32;
    let h_f = bh_px as f32;
    let bw = box_w_pct * w_f;
    let bh = box_h_pct * h_f;
    let cx = (box_left_pct * w_f) + bw * 0.5 + tx_pct * bw;
    let cy = (box_top_pct * h_f) + bh * 0.5 + ty_pct * bh;
    let eff_bw = bw * pad_ratio;
    let eff_bh = bh * pad_ratio;
    let inv_s = 1.0 / (scale * 1.15);
    let rad = -rot_deg.to_radians();
    let cos_r = rad.cos() * inv_s;
    let sin_r = rad.sin() * inv_s;
    let inv_ebw = 1.0 / eff_bw;
    let inv_ebh = 1.0 / eff_bh;
    let tsm1 = (ts - 1) as f32;

    for y in 0..bh_px {
        let dy = y as f32 - cy;
        let row_base = y * bw_px;
        for x in 0..bw_px {
            let dx = x as f32 - cx;
            let u = (dx * cos_r - dy * sin_r) * inv_ebw + 0.5;
            let v = (dx * sin_r + dy * cos_r) * inv_ebh + 0.5;
            if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
                continue;
            }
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
                * (1.0 / 255.0);
            if sa <= 0.002 {
                continue;
            }
            let inv_sa = 1.0 / (sa * 255.0);
            let sr = ((tex[i00] as f32 * w00 + tex[i10] as f32 * w10 + tex[i01] as f32 * w01 + tex[i11] as f32 * w11) * inv_sa).clamp(0.0, 1.0);
            let sg = ((tex[i00 + 1] as f32 * w00 + tex[i10 + 1] as f32 * w10 + tex[i01 + 1] as f32 * w01 + tex[i11 + 1] as f32 * w11) * inv_sa).clamp(0.0, 1.0);
            let sb = ((tex[i00 + 2] as f32 * w00 + tex[i10 + 2] as f32 * w10 + tex[i01 + 2] as f32 * w01 + tex[i11 + 2] as f32 * w11) * inv_sa).clamp(0.0, 1.0);

            let fidx = (row_base + x) * 3;
            let dr = bg[fidx] as f32 * (1.0 / 255.0);
            let dg = bg[fidx + 1] as f32 * (1.0 / 255.0);
            let db = bg[fidx + 2] as f32 * (1.0 / 255.0);

            let (br, bgc, bb) = match blend {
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
            bg[fidx] = ((dr + (br - dr) * eff_a) * 255.0).clamp(0.0, 255.0) as u8;
            bg[fidx + 1] = ((dg + (bgc - dg) * eff_a) * 255.0).clamp(0.0, 255.0) as u8;
            bg[fidx + 2] = ((db + (bb - db) * eff_a) * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
}

/// Fast integer bilinear upscale of quarter-res `rgb24` background into full-res `rgb24` frame!
fn upscale_rgb_bilinear(src: &[u8], sw: usize, sh: usize, dst: &mut [u8], dw: usize, dh: usize) {
    let x_step = (((sw - 1) as u64) << 16) / (dw.saturating_sub(1).max(1) as u64);
    let y_step = (((sh - 1) as u64) << 16) / (dh.saturating_sub(1).max(1) as u64);

    // Precompute X indices & weights for instant inner loop
    let mut x_lut: Vec<(usize, usize, u32)> = Vec::with_capacity(dw);
    let mut fx = 0u64;
    for _ in 0..dw {
        let x0 = (fx >> 16) as usize;
        let x1 = (x0 + 1).min(sw - 1);
        let wx = ((fx & 0xFFFF) >> 8) as u32; // 0..255
        x_lut.push((x0 * 3, x1 * 3, wx));
        fx += x_step;
    }

    let mut fy = 0u64;
    for y in 0..dh {
        let y0 = (fy >> 16) as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let wy = ((fy & 0xFFFF) >> 8) as u32;
        let inv_wy = 256 - wy;
        let row0 = &src[y0 * sw * 3..(y0 + 1) * sw * 3];
        let row1 = &src[y1 * sw * 3..(y1 + 1) * sw * 3];
        let dst_row = &mut dst[y * dw * 3..(y + 1) * dw * 3];

        for (x, &(i0, i1, wx)) in x_lut.iter().enumerate() {
            let inv_wx = 256 - wx;
            let w00 = inv_wx * inv_wy;
            let w10 = wx * inv_wy;
            let w01 = inv_wx * wy;
            let w11 = wx * wy;
            let d = x * 3;
            dst_row[d] = ((row0[i0] as u32 * w00 + row0[i1] as u32 * w10 + row1[i0] as u32 * w01 + row1[i1] as u32 * w11) >> 16) as u8;
            dst_row[d + 1] = ((row0[i0 + 1] as u32 * w00 + row0[i1 + 1] as u32 * w10 + row1[i0 + 1] as u32 * w01 + row1[i1 + 1] as u32 * w11) >> 16) as u8;
            dst_row[d + 2] = ((row0[i0 + 2] as u32 * w00 + row0[i1 + 2] as u32 * w10 + row1[i0 + 2] as u32 * w01 + row1[i1 + 2] as u32 * w11) >> 16) as u8;
        }
        fy += y_step;
    }
}

fn render_tesify_background_into_rgb(
    t_s: f64,
    w: usize,
    h: usize,
    bg_w: usize,
    bg_h: usize,
    base_bg_small: &[u8],
    shade_small: &[f32],
    cover: Option<&CoverAssets>,
    animated_bg: bool,
    out_rgb: &mut [u8],
) {
    if !animated_bg {
        out_rgb.fill(0x12);
        return;
    }

    let mut small = base_bg_small.to_vec();

    if let Some(cov) = cover {
        let p0 = alternate_phase(t_s, 24.0, false) as f32;
        draw_orbit_layer_rgb(
            &mut small, bg_w, bg_h, &cov.orbit_tex, cov.orbit_size, cov.orbit_pad_ratio,
            -0.15, -0.22, 1.15, 1.45,
            -0.06 + 0.18 * p0, -0.05 + 0.13 * p0, -14.0 + 36.0 * p0, 1.1 + 0.15 * p0,
            0.85, BlendMode::Normal,
        );
        let p1 = alternate_phase(t_s, 29.0, false) as f32;
        draw_orbit_layer_rgb(
            &mut small, bg_w, bg_h, &cov.orbit_tex, cov.orbit_size, cov.orbit_pad_ratio,
            0.30, -0.05, 0.90, 1.30,
            0.08 - 0.24 * p1, 0.08 - 0.18 * p1, 20.0 - 45.0 * p1, 1.0 + 0.20 * p1,
            0.60, BlendMode::Screen,
        );
        let p2 = alternate_phase(t_s, 33.0, true) as f32;
        draw_orbit_layer_rgb(
            &mut small, bg_w, bg_h, &cov.orbit_tex, cov.orbit_size, cov.orbit_pad_ratio,
            -0.30, 0.30, 0.95, 1.20,
            -0.06 + 0.18 * p2, -0.05 + 0.13 * p2, -14.0 + 36.0 * p2, 1.1 + 0.15 * p2,
            0.55, BlendMode::SoftLight,
        );
    }

    // Apply shade at quarter-res (16x faster!)
    for (i, px) in small.chunks_exact_mut(3).enumerate() {
        let a = shade_small[i];
        let inv = 1.0 - a;
        px[0] = (7.0 * a + px[0] as f32 * inv).clamp(0.0, 255.0) as u8;
        px[1] = (18.0 * a + px[1] as f32 * inv).clamp(0.0, 255.0) as u8;
        px[2] = (26.0 * a + px[2] as f32 * inv).clamp(0.0, 255.0) as u8;
    }

    upscale_rgb_bilinear(&small, bg_w, bg_h, out_rgb, w, h);
}

// ============================================================================
// Pre-Rendered Static Left Column Sprite (Cover + Shadow + Title + Artist)
// ============================================================================
struct StaticOverlay {
    x: i32,
    y: i32,
    w: usize,
    h: usize,
    /// Premultiplied RGBA pixels
    rgba: Vec<u8>,
}

fn blend_rgba_over_rgba(dst: &mut [u8], sr: f32, sg: f32, sb: f32, sa: f32) {
    let inv = 1.0 - sa;
    dst[0] = (sr + dst[0] as f32 * inv).min(255.0) as u8;
    dst[1] = (sg + dst[1] as f32 * inv).min(255.0) as u8;
    dst[2] = (sb + dst[2] as f32 * inv).min(255.0) as u8;
    dst[3] = ((sa + (dst[3] as f32 / 255.0) * inv) * 255.0).min(255.0) as u8;
}

#[allow(clippy::too_many_arguments)]
fn draw_static_text_into_rgba(
    buf: &mut [u8],
    bw: usize,
    bh: usize,
    font: &FontArc,
    text: &str,
    px_size: f32,
    line_height_mult: f32,
    x0: i32,
    y0: i32,
    max_w: f32,
    align: &str,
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

    let mut lines: Vec<(String, f32)> = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0.0f32;
    for word in text.split_whitespace() {
        let ww: f32 = word.chars().map(|c| scaled.h_advance(font.glyph_id(c))).sum();
        if !cur.is_empty() && cur_w + space_adv + ww > max_w {
            lines.push((std::mem::take(&mut cur), cur_w));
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
        lines.push((cur, cur_w));
    }

    let mut cy = y0 as f32;
    for (line, lw) in lines.iter().take(3) {
        let x_off = match align {
            "center" => ((max_w - *lw) * 0.5).max(0.0),
            "right" => (max_w - *lw).max(0.0),
            _ => 0.0,
        };
        let mut cx = x0 as f32 + x_off;
        for ch in line.chars() {
            if ch != ' ' {
                if let Some(g) = cache_glyph_for(font, px_size, ch) {
                    let gx0 = cx.round() as i32 + g.min_x;
                    let gy0 = (cy + ascent).round() as i32 + g.min_y;
                    for gy in 0..g.height {
                        let fy = gy0 + gy as i32;
                        if fy < 0 || fy >= bh as i32 { continue; }
                        for gx in 0..g.width {
                            let ga = g.alpha[gy * g.width + gx];
                            if ga == 0 { continue; }
                            let fx = gx0 + gx as i32;
                            if fx < 0 || fx >= bw as i32 { continue; }
                            let a = (ga as f32 / 255.0) * opacity;
                            let idx = (fy as usize * bw + fx as usize) * 4;
                            blend_rgba_over_rgba(
                                &mut buf[idx..idx + 4],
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

fn measure_wrapped_text_height(
    font: &FontArc,
    text: &str,
    px_size: f32,
    line_height_mult: f32,
    max_w: f32,
) -> f32 {
    if text.trim().is_empty() {
        return 0.0;
    }
    let scaled = font.as_scaled(css_px_scale(font, px_size));
    let space_adv = scaled.h_advance(font.glyph_id(' '));
    let mut lines = 0usize;
    let mut cur_w = 0.0f32;
    let mut has_cur = false;
    for word in text.split_whitespace() {
        let ww: f32 = word.chars().map(|c| scaled.h_advance(font.glyph_id(c))).sum();
        if has_cur && cur_w + space_adv + ww > max_w {
            lines += 1;
            cur_w = 0.0;
            has_cur = false;
        }
        if has_cur {
            cur_w += space_adv;
        }
        cur_w += ww;
        has_cur = true;
    }
    if has_cur {
        lines += 1;
    }
    lines.min(3) as f32 * (px_size * line_height_mult)
}

#[allow(clippy::too_many_arguments)]
fn bake_left_column_overlay(
    fw: usize,
    fh: usize,
    left_col_x: f32,
    left_col_w: f32,
    cover: Option<&CoverAssets>,
    bold_font: &FontArc,
    med_font: &FontArc,
    title: &str,
    artist: &str,
    show_cover: bool,
    show_title: bool,
    show_artist: bool,
    title_scale: f32,
    artist_scale: f32,
    cover_meta_gap_px: f32,
    title_artist_gap_px: f32,
    meta_align: &str,
    scale_factor: f32,
) -> StaticOverlay {
    let card_size = if show_cover {
        cover.map(|c| c.card_size).unwrap_or((390.0 * scale_factor) as usize)
    } else {
        0
    };
    let meta_w = if show_cover {
        (card_size as f32).max(240.0 * scale_factor).min(left_col_w)
    } else {
        left_col_w
    };
    let title_px = (28.0 * (title_scale / 100.0) * scale_factor).max(10.0);
    let artist_px = (17.0 * (artist_scale / 100.0) * scale_factor).max(8.0);

    let title_str = if show_title { title.trim() } else { "" };
    let artist_str = if show_artist { artist.trim() } else { "" };
    let title_h = measure_wrapped_text_height(bold_font, title_str, title_px, 1.32, meta_w);
    let artist_h = measure_wrapped_text_height(med_font, artist_str, artist_px, 1.45, meta_w);
    let cov_gap = if show_cover && (title_h > 0.0 || artist_h > 0.0) { cover_meta_gap_px.max(0.0) * scale_factor } else { 0.0 };
    let ta_gap = if title_h > 0.0 && artist_h > 0.0 { title_artist_gap_px.max(0.0) * scale_factor } else { 0.0 };

    let total_left_h = card_size as f32 + cov_gap + title_h + ta_gap + artist_h;
    let block_x = (left_col_x + (left_col_w - meta_w) * 0.5).round() as i32;
    let card_x = (left_col_x + (left_col_w - card_size as f32) * 0.5).round() as i32;
    let top_y = (((fh as f32) - total_left_h) * 0.5).max(36.0 * scale_factor).round() as i32;

    let sh_pad = (52.0 * scale_factor) as i32;
    let sh_off_y = (18.0 * scale_factor) as i32;

    let min_x = card_x.min(block_x);
    let max_x = (card_x + card_size as i32).max(block_x + meta_w.ceil() as i32);
    let ox = (min_x - sh_pad).max(0);
    let oy = (top_y - sh_pad).max(0);
    let ox_end = (max_x + sh_pad).min(fw as i32);
    let oy_end = (top_y + total_left_h.ceil() as i32 + sh_pad + (36.0 * scale_factor) as i32).min(fh as i32);
    let ow = (ox_end - ox).max(4) as usize;
    let oh = (oy_end - oy).max(4) as usize;
    let mut rgba = vec![0u8; ow * oh * 4];

    let local_cx = card_x - ox;
    let local_cy = top_y - oy;
    let local_bx = block_x - ox;

    if show_cover {
        if let Some(cov) = cover {
            let cs = cov.card_size;
            let sh_w = cs as i32 + sh_pad * 2;
            let sh_h = cs as i32 + sh_pad * 2;
            for sy in 0..sh_h {
                let fy = local_cy + sh_off_y - sh_pad + sy;
                if fy < 0 || fy >= oh as i32 { continue; }
                let dy = ((sy - sh_pad).max(0) - (cs as i32)).max(sh_pad - sy).max(0) as f32;
                for sx in 0..sh_w {
                    let fx = local_cx - sh_pad + sx;
                    if fx < 0 || fx >= ow as i32 { continue; }
                    let dx = ((sx - sh_pad).max(0) - (cs as i32)).max(sh_pad - sx).max(0) as f32;
                    let dist = (dx * dx + dy * dy).sqrt();
                    if dist < sh_pad as f32 {
                        let fall = (1.0 - dist / sh_pad as f32).powi(2) * 0.22;
                        let idx = (fy as usize * ow + fx as usize) * 4;
                        blend_rgba_over_rgba(&mut rgba[idx..idx + 4], 0.0, 0.0, 0.0, fall);
                    }
                }
            }

            let radius = (12.0 * scale_factor).min(cs as f32 * 0.18);
            let csf = cs as f32;
            for ly in 0..cs {
                let fy = local_cy + ly as i32;
                if fy < 0 || fy >= oh as i32 { continue; }
                for lx in 0..cs {
                    let fx = local_cx + lx as i32;
                    if fx < 0 || fx >= ow as i32 { continue; }
                    let px = lx as f32 + 0.5;
                    let py = ly as f32 + 0.5;
                    let qx = (px - csf * 0.5).abs() - (csf * 0.5 - radius);
                    let qy = (py - csf * 0.5).abs() - (csf * 0.5 - radius);
                    let dist = (qx.max(0.0).hypot(qy.max(0.0))) + qx.max(qy).min(0.0) - radius;
                    let cov_a = (0.5 - dist).clamp(0.0, 1.0);
                    if cov_a <= 0.0 { continue; }
                    let cidx = (ly * cs + lx) * 4;
                    let oidx = (fy as usize * ow + fx as usize) * 4;
                    blend_rgba_over_rgba(
                        &mut rgba[oidx..oidx + 4],
                        cov.card_rgba[cidx] as f32 * cov_a,
                        cov.card_rgba[cidx + 1] as f32 * cov_a,
                        cov.card_rgba[cidx + 2] as f32 * cov_a,
                        cov_a,
                    );
                }
            }
        }
    }

    let mut cur_y = local_cy + card_size as i32 + cov_gap.round() as i32;
    if !title_str.is_empty() {
        cur_y = draw_static_text_into_rgba(
            &mut rgba, ow, oh, bold_font, title_str, title_px, 1.32,
            local_bx, cur_y, meta_w, meta_align, [0xf8, 0xf9, 0xf7], 1.0,
        );
        cur_y += ta_gap.round() as i32;
    }
    if !artist_str.is_empty() {
        draw_static_text_into_rgba(
            &mut rgba, ow, oh, med_font, artist_str, artist_px, 1.45,
            local_bx, cur_y, meta_w, meta_align, [255, 255, 255], 0.63,
        );
    }

    StaticOverlay { x: ox, y: oy, w: ow, h: oh, rgba }
}

/// Pre-rendered static top header card for 9:16 vertical Reels / TikTok / Shorts layout!
#[allow(clippy::too_many_arguments)]
fn bake_portrait_header_overlay(
    fw: usize,
    fh: usize,
    pad_x: f32,
    top_y: f32,
    cover: Option<&CoverAssets>,
    bold_font: &FontArc,
    med_font: &FontArc,
    title: &str,
    artist: &str,
    show_cover: bool,
    show_title: bool,
    show_artist: bool,
    title_scale: f32,
    artist_scale: f32,
    cover_meta_gap_px: f32,
    title_artist_gap_px: f32,
    meta_align: &str,
    scale_factor: f32,
) -> (StaticOverlay, f32) {
    let card_size = if show_cover {
        cover.map(|c| c.card_size).unwrap_or((112.0 * scale_factor).round() as usize)
    } else {
        0
    };
    let card_x = pad_x.round() as i32;
    let card_y = top_y.round() as i32;
    let sh_pad = (28.0 * scale_factor).round() as i32;
    let sh_off_y = (10.0 * scale_factor).round() as i32;

    let text_gap = if show_cover && card_size > 0 { (cover_meta_gap_px.max(0.0) * scale_factor).round() as i32 } else { 0 };
    let text_abs_x = card_x + card_size as i32 + text_gap;
    let text_max_w = ((fw as f32 - pad_x) - text_abs_x as f32).max(120.0 * scale_factor);

    let title_px = (30.0 * (title_scale / 100.0) * scale_factor).max(12.0);
    let artist_px = (21.0 * (artist_scale / 100.0) * scale_factor).max(10.0);
    let title_str = if show_title { title.trim() } else { "" };
    let artist_str = if show_artist { artist.trim() } else { "" };
    let title_h = measure_wrapped_text_height(bold_font, title_str, title_px, 1.24, text_max_w);
    let artist_h = measure_wrapped_text_height(med_font, artist_str, artist_px, 1.30, text_max_w);
    let ta_gap = if title_h > 0.0 && artist_h > 0.0 { title_artist_gap_px.max(0.0) * scale_factor } else { 0.0 };
    let block_h = title_h + ta_gap + artist_h;
    let header_h = (card_size as f32).max(block_h);

    let ox = (card_x - sh_pad).max(0);
    let oy = (card_y - sh_pad).max(0);
    let ox_end = (fw as i32 - pad_x.round() as i32 + sh_pad).min(fw as i32);
    let oy_end = (card_y + header_h.ceil() as i32 + sh_pad + (32.0 * scale_factor) as i32).min(fh as i32);
    let ow = (ox_end - ox).max(4) as usize;
    let oh = (oy_end - oy).max(4) as usize;
    let mut rgba = vec![0u8; ow * oh * 4];

    let local_cx = card_x - ox;
    let local_cy = card_y - oy;

    if show_cover {
        if let Some(cov) = cover {
            let cs = cov.card_size;
            let sh_w = cs as i32 + sh_pad * 2;
            let sh_h = cs as i32 + sh_pad * 2;
            for sy in 0..sh_h {
                let fy = local_cy + sh_off_y - sh_pad + sy;
                if fy < 0 || fy >= oh as i32 { continue; }
                let dy = ((sy - sh_pad).max(0) - (cs as i32)).max(sh_pad - sy).max(0) as f32;
                for sx in 0..sh_w {
                    let fx = local_cx - sh_pad + sx;
                    if fx < 0 || fx >= ow as i32 { continue; }
                    let dx = ((sx - sh_pad).max(0) - (cs as i32)).max(sh_pad - sx).max(0) as f32;
                    let dist = (dx * dx + dy * dy).sqrt();
                    if dist < sh_pad as f32 {
                        let fall = (1.0 - dist / sh_pad as f32).powi(2) * 0.24;
                        let idx = (fy as usize * ow + fx as usize) * 4;
                        blend_rgba_over_rgba(&mut rgba[idx..idx + 4], 0.0, 0.0, 0.0, fall);
                    }
                }
            }

            let radius = (16.0 * scale_factor).min(cs as f32 * 0.22);
            let csf = cs as f32;
            for ly in 0..cs {
                let fy = local_cy + ly as i32;
                if fy < 0 || fy >= oh as i32 { continue; }
                for lx in 0..cs {
                    let fx = local_cx + lx as i32;
                    if fx < 0 || fx >= ow as i32 { continue; }
                    let px = lx as f32 + 0.5;
                    let py = ly as f32 + 0.5;
                    let qx = (px - csf * 0.5).abs() - (csf * 0.5 - radius);
                    let qy = (py - csf * 0.5).abs() - (csf * 0.5 - radius);
                    let dist = (qx.max(0.0).hypot(qy.max(0.0))) + qx.max(qy).min(0.0) - radius;
                    let cov_a = (0.5 - dist).clamp(0.0, 1.0);
                    if cov_a <= 0.0 { continue; }
                    let cidx = (ly * cs + lx) * 4;
                    let oidx = (fy as usize * ow + fx as usize) * 4;
                    blend_rgba_over_rgba(
                        &mut rgba[oidx..oidx + 4],
                        cov.card_rgba[cidx] as f32 * cov_a,
                        cov.card_rgba[cidx + 1] as f32 * cov_a,
                        cov.card_rgba[cidx + 2] as f32 * cov_a,
                        cov_a,
                    );
                }
            }
        }
    }

    let text_x = text_abs_x - ox;
    let mut cur_y = local_cy + (((header_h - block_h) * 0.5).max(0.0)).round() as i32;
    if !title_str.is_empty() {
        cur_y = draw_static_text_into_rgba(
            &mut rgba, ow, oh, bold_font, title_str, title_px, 1.24,
            text_x, cur_y, text_max_w, meta_align, [0xf8, 0xf9, 0xf7], 1.0,
        );
        cur_y += ta_gap.round() as i32;
    }
    if !artist_str.is_empty() {
        draw_static_text_into_rgba(
            &mut rgba, ow, oh, med_font, artist_str, artist_px, 1.30,
            text_x, cur_y, text_max_w, meta_align, [255, 255, 255], 0.68,
        );
    }

    let header_bottom = top_y + header_h + 34.0 * scale_factor;
    (StaticOverlay { x: ox, y: oy, w: ow, h: oh, rgba }, header_bottom)
}

// ============================================================================
// Unified Frame Canvas: Fast 3-ch `rgb24` (opaque) + Premultiplied 4-ch `rgba` (alpha)!
// ============================================================================
enum FrameCanvas {
    Rgb(Vec<u8>),
    /// Premultiplied RGBA while compositing; unpremultiplied once in `into_bytes()`
    Rgba(Vec<u8>),
}

impl FrameCanvas {
    fn blit_overlay(&mut self, fw: usize, fh: usize, ov: &StaticOverlay) {
        match self {
            FrameCanvas::Rgb(frame) => blit_overlay_rgb(frame, fw, fh, ov),
            FrameCanvas::Rgba(frame) => {
                let y0 = 0.max(-ov.y) as usize;
                let y1 = (ov.h as i32).min(fh as i32 - ov.y).max(0) as usize;
                let x0 = 0.max(-ov.x) as usize;
                let x1 = (ov.w as i32).min(fw as i32 - ov.x).max(0) as usize;
                for ly in y0..y1 {
                    let fy = (ov.y + ly as i32) as usize;
                    let f_row = fy * fw * 4;
                    let o_row = ly * ov.w * 4;
                    for lx in x0..x1 {
                        let oidx = o_row + lx * 4;
                        let sa = ov.rgba[oidx + 3] as u32;
                        if sa == 0 { continue; }
                        let fidx = f_row + (ov.x + lx as i32) as usize * 4;
                        if sa == 255 {
                            frame[fidx..fidx + 4].copy_from_slice(&ov.rgba[oidx..oidx + 4]);
                        } else {
                            let inv = 255 - sa;
                            frame[fidx] = (ov.rgba[oidx] as u32 + ((frame[fidx] as u32 * inv + 128) >> 8)).min(255) as u8;
                            frame[fidx + 1] = (ov.rgba[oidx + 1] as u32 + ((frame[fidx + 1] as u32 * inv + 128) >> 8)).min(255) as u8;
                            frame[fidx + 2] = (ov.rgba[oidx + 2] as u32 + ((frame[fidx + 2] as u32 * inv + 128) >> 8)).min(255) as u8;
                            frame[fidx + 3] = (sa + ((frame[fidx + 3] as u32 * inv + 128) >> 8)).min(255) as u8;
                        }
                    }
                }
            }
        }
    }

    /// Bilinear transformed blit of premultiplied `StaticOverlay` around its center (for intro/outro hero glide)
    #[allow(clippy::too_many_arguments)]
    fn blit_overlay_transformed(
        &mut self,
        fw: usize,
        fh: usize,
        ov: &StaticOverlay,
        dx: f32,
        dy: f32,
        scale: f32,
    ) {
        if dx.abs() < 0.25 && dy.abs() < 0.25 && (scale - 1.0).abs() < 0.002 {
            self.blit_overlay(fw, fh, ov);
            return;
        }
        let cx_local = ov.w as f32 * 0.5;
        let cy_local = ov.h as f32 * 0.5;
        let cx_dst = ov.x as f32 + cx_local + dx;
        let cy_dst = ov.y as f32 + cy_local + dy;

        let x_min = (cx_dst - cx_local * scale).floor().max(0.0) as usize;
        let x_max = (cx_dst + cx_local * scale).ceil().min(fw as f32) as usize;
        let y_min = (cy_dst - cy_local * scale).floor().max(0.0) as usize;
        let y_max = (cy_dst + cy_local * scale).ceil().min(fh as f32) as usize;
        if x_min >= x_max || y_min >= y_max {
            return;
        }

        let inv_s = 1.0 / scale.max(0.05);
        let ow = ov.w;
        let oh = ov.h;
        let owm1 = (ow - 1) as i32;
        let ohm1 = (oh - 1) as i32;

        for fy in y_min..y_max {
            let sy = (fy as f32 + 0.5 - cy_dst) * inv_s + cy_local - 0.5;
            let y0 = sy.floor() as i32;
            if y0 < 0 || y0 >= ohm1 { continue; }
            let wy = (sy - y0 as f32).clamp(0.0, 1.0);
            let iy0 = y0 as usize * ow;
            let iy1 = (y0 as usize + 1) * ow;

            for fx in x_min..x_max {
                let sx = (fx as f32 + 0.5 - cx_dst) * inv_s + cx_local - 0.5;
                let x0 = sx.floor() as i32;
                if x0 < 0 || x0 >= owm1 { continue; }
                let wx = (sx - x0 as f32).clamp(0.0, 1.0);
                let xu = x0 as usize;
                let i00 = (iy0 + xu) * 4;
                let i10 = (iy0 + xu + 1) * 4;
                let i01 = (iy1 + xu) * 4;
                let i11 = (iy1 + xu + 1) * 4;

                let a00 = ov.rgba[i00 + 3] as f32;
                let a10 = ov.rgba[i10 + 3] as f32;
                let a01 = ov.rgba[i01 + 3] as f32;
                let a11 = ov.rgba[i11 + 3] as f32;
                if a00 + a10 + a01 + a11 <= 0.5 { continue; }

                let w00 = (1.0 - wx) * (1.0 - wy);
                let w10 = wx * (1.0 - wy);
                let w01 = (1.0 - wx) * wy;
                let w11 = wx * wy;

                let sr = (ov.rgba[i00] as f32 * w00 + ov.rgba[i10] as f32 * w10 + ov.rgba[i01] as f32 * w01 + ov.rgba[i11] as f32 * w11).round() as u32;
                let sg = (ov.rgba[i00 + 1] as f32 * w00 + ov.rgba[i10 + 1] as f32 * w10 + ov.rgba[i01 + 1] as f32 * w01 + ov.rgba[i11 + 1] as f32 * w11).round() as u32;
                let sb = (ov.rgba[i00 + 2] as f32 * w00 + ov.rgba[i10 + 2] as f32 * w10 + ov.rgba[i01 + 2] as f32 * w01 + ov.rgba[i11 + 2] as f32 * w11).round() as u32;
                let sa = (a00 * w00 + a10 * w10 + a01 * w01 + a11 * w11).round().min(255.0) as u32;
                if sa == 0 { continue; }
                let inv = 255 - sa;

                match self {
                    FrameCanvas::Rgb(frame) => {
                        let fidx = (fy * fw + fx) * 3;
                        frame[fidx] = (sr + ((frame[fidx] as u32 * inv + 128) >> 8)).min(255) as u8;
                        frame[fidx + 1] = (sg + ((frame[fidx + 1] as u32 * inv + 128) >> 8)).min(255) as u8;
                        frame[fidx + 2] = (sb + ((frame[fidx + 2] as u32 * inv + 128) >> 8)).min(255) as u8;
                    }
                    FrameCanvas::Rgba(frame) => {
                        let fidx = (fy * fw + fx) * 4;
                        frame[fidx] = (sr + ((frame[fidx] as u32 * inv + 128) >> 8)).min(255) as u8;
                        frame[fidx + 1] = (sg + ((frame[fidx + 1] as u32 * inv + 128) >> 8)).min(255) as u8;
                        frame[fidx + 2] = (sb + ((frame[fidx + 2] as u32 * inv + 128) >> 8)).min(255) as u8;
                        frame[fidx + 3] = (sa + ((frame[fidx + 3] as u32 * inv + 128) >> 8)).min(255) as u8;
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn blit_white_alpha(
        &mut self,
        fw: usize,
        fh: usize,
        mask: &[u8],
        mw: usize,
        mh: usize,
        dest_x: f32,
        dest_y: f32,
        origin_x_in_mask: f32,
        origin_y_in_mask: f32,
        scale: f32,
        opacity: f32,
    ) {
        self.blit_colored_alpha(
            fw, fh, mask, mw, mh, dest_x, dest_y, origin_x_in_mask, origin_y_in_mask, scale, opacity, [255, 255, 255],
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn blit_colored_alpha(
        &mut self,
        fw: usize,
        fh: usize,
        mask: &[u8],
        mw: usize,
        mh: usize,
        dest_x: f32,
        dest_y: f32,
        origin_x_in_mask: f32,
        origin_y_in_mask: f32,
        scale: f32,
        opacity: f32,
        color: [u8; 3],
    ) {
        match self {
            FrameCanvas::Rgb(frame) => blit_colored_alpha_rgb(
                frame, fw, fh, mask, mw, mh, dest_x, dest_y, origin_x_in_mask, origin_y_in_mask, scale, opacity, color,
            ),
            FrameCanvas::Rgba(frame) => blit_colored_alpha_rgba(
                frame, fw, fh, mask, mw, mh, dest_x, dest_y, origin_x_in_mask, origin_y_in_mask, scale, opacity, color,
            ),
        }
    }

    fn fill_rounded_rect_white(
        &mut self,
        fw: usize,
        fh: usize,
        rx: f32,
        ry: f32,
        rw: f32,
        rh: f32,
        radius: f32,
        opacity: f32,
    ) {
        if rw <= 0.5 || rh <= 0.5 || opacity <= 0.002 {
            return;
        }
        let r = radius.min(rw * 0.5).min(rh * 0.5);
        let x0 = (rx.floor() as i32 - 1).max(0) as usize;
        let x1 = (rx + rw).ceil().min(fw as f32) as usize;
        let y0 = (ry.floor() as i32 - 1).max(0) as usize;
        let y1 = (ry + rh).ceil().min(fh as f32) as usize;
        let cx = rx + rw * 0.5;
        let cy = ry + rh * 0.5;
        let hx = rw * 0.5 - r;
        let hy = rh * 0.5 - r;

        match self {
            FrameCanvas::Rgb(frame) => {
                for fy in y0..y1 {
                    let qy = (fy as f32 + 0.5 - cy).abs() - hy;
                    let row_off = fy * fw * 3;
                    for fx in x0..x1 {
                        let qx = (fx as f32 + 0.5 - cx).abs() - hx;
                        let dist = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
                        let cov = (0.5 - dist).clamp(0.0, 1.0);
                        if cov <= 0.0 { continue; }
                        let a = (cov * opacity * 256.0).round() as u32;
                        let idx = row_off + fx * 3;
                        let dr = frame[idx] as u32;
                        let dg = frame[idx + 1] as u32;
                        let db = frame[idx + 2] as u32;
                        frame[idx] = (dr + (((255 - dr) * a + 128) >> 8)) as u8;
                        frame[idx + 1] = (dg + (((255 - dg) * a + 128) >> 8)) as u8;
                        frame[idx + 2] = (db + (((255 - db) * a + 128) >> 8)) as u8;
                    }
                }
            }
            FrameCanvas::Rgba(frame) => {
                for fy in y0..y1 {
                    let qy = (fy as f32 + 0.5 - cy).abs() - hy;
                    let row_off = fy * fw * 4;
                    for fx in x0..x1 {
                        let qx = (fx as f32 + 0.5 - cx).abs() - hx;
                        let dist = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
                        let cov = (0.5 - dist).clamp(0.0, 1.0);
                        if cov <= 0.0 { continue; }
                        let a = (cov * opacity * 255.0).round().clamp(0.0, 255.0) as u32;
                        let inv = 255 - a;
                        let idx = row_off + fx * 4;
                        frame[idx] = (a + ((frame[idx] as u32 * inv + 128) >> 8)).min(255) as u8;
                        frame[idx + 1] = (a + ((frame[idx + 1] as u32 * inv + 128) >> 8)).min(255) as u8;
                        frame[idx + 2] = (a + ((frame[idx + 2] as u32 * inv + 128) >> 8)).min(255) as u8;
                        frame[idx + 3] = (a + ((frame[idx + 3] as u32 * inv + 128) >> 8)).min(255) as u8;
                    }
                }
            }
        }
    }

    fn into_bytes(self) -> Vec<u8> {
        match self {
            FrameCanvas::Rgb(v) => v,
            FrameCanvas::Rgba(mut v) => {
                // Convert premultiplied RGBA -> straight RGBA for FFmpeg ProRes 4444 / VP9 Alpha
                for px in v.chunks_exact_mut(4) {
                    let a = px[3] as u32;
                    if a > 0 && a < 255 {
                        px[0] = ((px[0] as u32 * 255 + (a >> 1)) / a).min(255) as u8;
                        px[1] = ((px[1] as u32 * 255 + (a >> 1)) / a).min(255) as u8;
                        px[2] = ((px[2] as u32 * 255 + (a >> 1)) / a).min(255) as u8;
                    }
                }
                v
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn blit_colored_alpha_rgba(
    frame: &mut [u8],
    fw: usize,
    fh: usize,
    mask: &[u8],
    mw: usize,
    mh: usize,
    dest_x: f32,
    dest_y: f32,
    origin_x_in_mask: f32,
    origin_y_in_mask: f32,
    scale: f32,
    opacity: f32,
    color: [u8; 3],
) {
    let op256 = (opacity.clamp(0.0, 1.0) * 256.0).round() as u32;
    if op256 == 0 || mw == 0 || mh == 0 {
        return;
    }
    let cr = color[0] as u32;
    let cg = color[1] as u32;
    let cb = color[2] as u32;

    if (scale - 1.0).abs() < 0.002 {
        let dx = dest_x.round() as i32;
        let dy = dest_y.round() as i32;
        let y0 = 0.max(-dy) as usize;
        let y1 = (mh as i32).min(fh as i32 - dy).max(0) as usize;
        let x0 = 0.max(-dx) as usize;
        let x1 = (mw as i32).min(fw as i32 - dx).max(0) as usize;

        for ly in y0..y1 {
            let fy = (dy + ly as i32) as usize;
            let f_row = fy * fw * 4;
            let m_row = ly * mw;
            for lx in x0..x1 {
                let ma = mask[m_row + lx] as u32;
                if ma == 0 { continue; }
                let a = ((ma * op256) >> 8).min(255);
                let inv = 255 - a;
                let sr = (cr * a + 128) >> 8;
                let sg = (cg * a + 128) >> 8;
                let sb = (cb * a + 128) >> 8;
                let fidx = f_row + (dx + lx as i32) as usize * 4;
                frame[fidx] = (sr + ((frame[fidx] as u32 * inv + 128) >> 8)).min(255) as u8;
                frame[fidx + 1] = (sg + ((frame[fidx + 1] as u32 * inv + 128) >> 8)).min(255) as u8;
                frame[fidx + 2] = (sb + ((frame[fidx + 2] as u32 * inv + 128) >> 8)).min(255) as u8;
                frame[fidx + 3] = (a + ((frame[fidx + 3] as u32 * inv + 128) >> 8)).min(255) as u8;
            }
        }
        return;
    }

    let ox_screen = dest_x + origin_x_in_mask;
    let oy_screen = dest_y + origin_y_in_mask;
    let x_min = (ox_screen - origin_x_in_mask * scale).floor().max(0.0) as usize;
    let x_max = (ox_screen + (mw as f32 - origin_x_in_mask) * scale).ceil().min(fw as f32) as usize;
    let y_min = (oy_screen - origin_y_in_mask * scale).floor().max(0.0) as usize;
    let y_max = (oy_screen + (mh as f32 - origin_y_in_mask) * scale).ceil().min(fh as f32) as usize;
    if x_min >= x_max || y_min >= y_max {
        return;
    }

    let inv_s = 1.0 / scale;
    let mwm1 = (mw - 1) as i32;
    let mhm1 = (mh - 1) as i32;
    let step_fp = (inv_s * 65536.0) as i32;
    let start_sx_fp = (((x_min as f32 - ox_screen) * inv_s + origin_x_in_mask) * 65536.0) as i32;
    let mut sy_fp = (((y_min as f32 - oy_screen) * inv_s + origin_y_in_mask) * 65536.0) as i32;

    for fy in y_min..y_max {
        let y0 = sy_fp >> 16;
        if y0 >= 0 && y0 < mhm1 {
            let wy = ((sy_fp & 0xFFFF) >> 8) as u32;
            let inv_wy = 256 - wy;
            let r0 = &mask[y0 as usize * mw..(y0 as usize + 1) * mw];
            let r1 = &mask[(y0 as usize + 1) * mw..(y0 as usize + 2) * mw];
            let f_row = fy * fw * 4;
            let mut sx_fp = start_sx_fp;

            for fx in x_min..x_max {
                let x0 = sx_fp >> 16;
                if x0 >= 0 && x0 < mwm1 {
                    let xu = x0 as usize;
                    let a00 = r0[xu] as u32;
                    let a10 = r0[xu + 1] as u32;
                    let a01 = r1[xu] as u32;
                    let a11 = r1[xu + 1] as u32;
                    if (a00 | a10 | a01 | a11) != 0 {
                        let wx = ((sx_fp & 0xFFFF) >> 8) as u32;
                        let inv_wx = 256 - wx;
                        let ma = (a00 * inv_wx * inv_wy + a10 * wx * inv_wy + a01 * inv_wx * wy + a11 * wx * wy) >> 16;
                        let a = ((ma * op256) >> 8).min(255);
                        if a > 0 {
                            let inv = 255 - a;
                            let sr = (cr * a + 128) >> 8;
                            let sg = (cg * a + 128) >> 8;
                            let sb = (cb * a + 128) >> 8;
                            let fidx = f_row + fx * 4;
                            frame[fidx] = (sr + ((frame[fidx] as u32 * inv + 128) >> 8)).min(255) as u8;
                            frame[fidx + 1] = (sg + ((frame[fidx + 1] as u32 * inv + 128) >> 8)).min(255) as u8;
                            frame[fidx + 2] = (sb + ((frame[fidx + 2] as u32 * inv + 128) >> 8)).min(255) as u8;
                            frame[fidx + 3] = (a + ((frame[fidx + 3] as u32 * inv + 128) >> 8)).min(255) as u8;
                        }
                    }
                }
                sx_fp += step_fp;
            }
        }
        sy_fp += step_fp;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_portrait_progress_bar(
    canvas: &mut FrameCanvas,
    w: usize,
    h: usize,
    pad_x: f32,
    t_s: f64,
    total_dur_s: f64,
    scale_factor: f32,
    med_font: &FontArc,
    clock_glyphs: &HashMap<char, CachedGlyph>,
    clock_px: f32,
    clock_ascent: f32,
) {
    let bar_w = (w as f32) - pad_x * 2.0;
    let bar_h = (7.0 * scale_factor).max(3.0);
    let bar_y = (h as f32) - 108.0 * scale_factor;
    let radius = bar_h * 0.5;
    let progress = (t_s / total_dur_s.max(1.0)).clamp(0.0, 1.0) as f32;

    canvas.fill_rounded_rect_white(w, h, pad_x, bar_y, bar_w, bar_h, radius, 0.22);
    if progress > 0.002 {
        canvas.fill_rounded_rect_white(w, h, pad_x, bar_y, (bar_w * progress).max(bar_h), bar_h, radius, 0.88);
    }

    let elapsed = t_s.max(0.0).floor() as i64;
    let remaining = (total_dur_s - t_s).max(0.0).ceil() as i64;
    let left_label = format!("{}:{:02}", elapsed / 60, elapsed % 60);
    let right_label = format!("-{}:{:02}", remaining / 60, remaining % 60);
    let scaled = med_font.as_scaled(css_px_scale(med_font, clock_px));
    let label_y = bar_y + bar_h + 12.0 * scale_factor;

    let paint_label = |canvas: &mut FrameCanvas, label: &str, start_x: f32| {
        let rw: f32 = label.chars().map(|c| scaled.h_advance(med_font.glyph_id(c))).sum();
        let pad = 4i32;
        let mw = (rw.ceil() as i32 + pad * 2).max(4) as usize;
        let mh = ((clock_px * 1.4).ceil() as i32 + pad * 2).max(4) as usize;
        let mut mask = vec![0u8; mw * mh];
        let mut cx = 0.0f32;
        for ch in label.chars() {
            if let Some(g) = clock_glyphs.get(&ch) {
                let gx0 = pad + cx.round() as i32 + g.min_x;
                let gy0 = pad + clock_ascent.round() as i32 + g.min_y;
                for gy in 0..g.height {
                    let ly = gy0 + gy as i32;
                    if ly < 0 || ly >= mh as i32 { continue; }
                    for gx in 0..g.width {
                        let ga = g.alpha[gy * g.width + gx];
                        if ga == 0 { continue; }
                        let lx = gx0 + gx as i32;
                        if lx < 0 || lx >= mw as i32 { continue; }
                        mask[ly as usize * mw + lx as usize] = ga;
                    }
                }
            }
            cx += scaled.h_advance(med_font.glyph_id(ch));
        }
        canvas.blit_white_alpha(w, h, &mask, mw, mh, start_x - pad as f32, label_y - pad as f32, 0.0, 0.0, 1.0, 0.56);
    };

    paint_label(canvas, &left_label, pad_x);
    let right_w: f32 = right_label.chars().map(|c| scaled.h_advance(med_font.glyph_id(c))).sum();
    paint_label(canvas, &right_label, (w as f32) - pad_x - right_w);
}

/// Blit pre-rendered static RGBA overlay onto `rgb24` frame in ~0.1ms!
fn blit_overlay_rgb(frame: &mut [u8], fw: usize, fh: usize, ov: &StaticOverlay) {
    let y0 = 0.max(-ov.y) as usize;
    let y1 = (ov.h as i32).min(fh as i32 - ov.y).max(0) as usize;
    let x0 = 0.max(-ov.x) as usize;
    let x1 = (ov.w as i32).min(fw as i32 - ov.x).max(0) as usize;

    for ly in y0..y1 {
        let fy = (ov.y + ly as i32) as usize;
        let f_row = fy * fw * 3;
        let o_row = ly * ov.w * 4;
        for lx in x0..x1 {
            let oidx = o_row + lx * 4;
            let sa = ov.rgba[oidx + 3] as u32;
            if sa == 0 {
                continue;
            }
            let fidx = f_row + (ov.x + lx as i32) as usize * 3;
            if sa == 255 {
                frame[fidx] = ov.rgba[oidx];
                frame[fidx + 1] = ov.rgba[oidx + 1];
                frame[fidx + 2] = ov.rgba[oidx + 2];
            } else {
                let inv = 255 - sa;
                frame[fidx] = (ov.rgba[oidx] as u32 + ((frame[fidx] as u32 * inv + 128) >> 8)).min(255) as u8;
                frame[fidx + 1] = (ov.rgba[oidx + 1] as u32 + ((frame[fidx + 1] as u32 * inv + 128) >> 8)).min(255) as u8;
                frame[fidx + 2] = (ov.rgba[oidx + 2] as u32 + ((frame[fidx + 2] as u32 * inv + 128) >> 8)).min(255) as u8;
            }
        }
    }
}

// ============================================================================
// Ultra-Fast Pure-White 1-Channel Alpha Mask Blitter onto `rgb24`!
// Since all lyrics text is pure white (255,255,255):
//   out = dst + ((255 - dst) * eff_a + 128) >> 8
// ============================================================================
#[allow(clippy::too_many_arguments)]
fn blit_colored_alpha_rgb(
    frame: &mut [u8],
    fw: usize,
    fh: usize,
    mask: &[u8],
    mw: usize,
    mh: usize,
    dest_x: f32,
    dest_y: f32,
    origin_x_in_mask: f32,
    origin_y_in_mask: f32,
    scale: f32,
    opacity: f32,
    color: [u8; 3],
) {
    let op256 = (opacity.clamp(0.0, 1.0) * 256.0).round() as u32;
    if op256 == 0 || mw == 0 || mh == 0 {
        return;
    }
    let cr = color[0] as i32;
    let cg = color[1] as i32;
    let cb = color[2] as i32;

    if (scale - 1.0).abs() < 0.002 {
        let dx = dest_x.round() as i32;
        let dy = dest_y.round() as i32;
        let y0 = 0.max(-dy) as usize;
        let y1 = (mh as i32).min(fh as i32 - dy).max(0) as usize;
        let x0 = 0.max(-dx) as usize;
        let x1 = (mw as i32).min(fw as i32 - dx).max(0) as usize;

        for ly in y0..y1 {
            let fy = (dy + ly as i32) as usize;
            let f_row = fy * fw * 3;
            let m_row = ly * mw;
            for lx in x0..x1 {
                let ma = mask[m_row + lx] as u32;
                if ma == 0 {
                    continue;
                }
                let a = ((ma * op256) >> 8).min(256) as i32;
                let fidx = f_row + (dx + lx as i32) as usize * 3;
                let dr = frame[fidx] as i32;
                let dg = frame[fidx + 1] as i32;
                let db = frame[fidx + 2] as i32;
                frame[fidx] = (dr + (((cr - dr) * a + 128) >> 8)).clamp(0, 255) as u8;
                frame[fidx + 1] = (dg + (((cg - dg) * a + 128) >> 8)).clamp(0, 255) as u8;
                frame[fidx + 2] = (db + (((cb - db) * a + 128) >> 8)).clamp(0, 255) as u8;
            }
        }
        return;
    }

    let ox_screen = dest_x + origin_x_in_mask;
    let oy_screen = dest_y + origin_y_in_mask;
    let x_min = (ox_screen - origin_x_in_mask * scale).floor().max(0.0) as usize;
    let x_max = (ox_screen + (mw as f32 - origin_x_in_mask) * scale).ceil().min(fw as f32) as usize;
    let y_min = (oy_screen - origin_y_in_mask * scale).floor().max(0.0) as usize;
    let y_max = (oy_screen + (mh as f32 - origin_y_in_mask) * scale).ceil().min(fh as f32) as usize;
    if x_min >= x_max || y_min >= y_max {
        return;
    }

    let inv_s = 1.0 / scale;
    let mwm1 = (mw - 1) as i32;
    let mhm1 = (mh - 1) as i32;
    let step_fp = (inv_s * 65536.0) as i32;
    let start_sx_fp = (((x_min as f32 - ox_screen) * inv_s + origin_x_in_mask) * 65536.0) as i32;
    let mut sy_fp = (((y_min as f32 - oy_screen) * inv_s + origin_y_in_mask) * 65536.0) as i32;

    for fy in y_min..y_max {
        let y0 = sy_fp >> 16;
        if y0 >= 0 && y0 < mhm1 {
            let wy = ((sy_fp & 0xFFFF) >> 8) as u32;
            let inv_wy = 256 - wy;
            let r0 = &mask[y0 as usize * mw..(y0 as usize + 1) * mw];
            let r1 = &mask[(y0 as usize + 1) * mw..(y0 as usize + 2) * mw];
            let f_row = fy * fw * 3;
            let mut sx_fp = start_sx_fp;

            for fx in x_min..x_max {
                let x0 = sx_fp >> 16;
                if x0 >= 0 && x0 < mwm1 {
                    let xu = x0 as usize;
                    let a00 = r0[xu] as u32;
                    let a10 = r0[xu + 1] as u32;
                    let a01 = r1[xu] as u32;
                    let a11 = r1[xu + 1] as u32;
                    if (a00 | a10 | a01 | a11) != 0 {
                        let wx = ((sx_fp & 0xFFFF) >> 8) as u32;
                        let inv_wx = 256 - wx;
                        let ma = (a00 * inv_wx * inv_wy + a10 * wx * inv_wy + a01 * inv_wx * wy + a11 * wx * wy) >> 16;
                        let a = ((ma * op256) >> 8).min(256) as i32;
                        if a > 0 {
                            let fidx = f_row + fx * 3;
                            let dr = frame[fidx] as i32;
                            let dg = frame[fidx + 1] as i32;
                            let db = frame[fidx + 2] as i32;
                            frame[fidx] = (dr + (((cr - dr) * a + 128) >> 8)).clamp(0, 255) as u8;
                            frame[fidx + 1] = (dg + (((cg - dg) * a + 128) >> 8)).clamp(0, 255) as u8;
                            frame[fidx + 2] = (db + (((cb - db) * a + 128) >> 8)).clamp(0, 255) as u8;
                        }
                    }
                }
                sx_fp += step_fp;
            }
        }
        sy_fp += step_fp;
    }
}

#[inline]
fn target_opacity(i: usize, active: isize, is_countdown: bool, cfg: &AnimationConfig) -> f32 {
    if is_countdown {
        return if i as isize == active { 1.0 } else { 0.0 };
    }
    if active < 0 {
        return (cfg.upcoming_base_opacity - i as f32 * 0.065).max(0.25);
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

#[inline]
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

#[inline]
fn target_scale(i: usize, active: isize) -> f32 {
    if i as isize == active { 1.0 } else { 0.965 }
}

#[inline]
fn intro_outro_progress(t_s: f64, first_lyric_t: f64, last_lyric_end_t: f64, enabled: bool) -> (f32, f32) {
    if !enabled {
        return (1.0, 1.0);
    }
    let intro_dur = if first_lyric_t < 1.2 {
        (first_lyric_t * 0.85).clamp(0.55, 0.95)
    } else {
        0.95
    };
    let intro_start = if first_lyric_t < 1.2 {
        0.0
    } else {
        (first_lyric_t - 1.05).max(0.35)
    };
    let outro_dur = 1.05;
    let outro_start = last_lyric_end_t + 0.45;

    let p_intro = CubicBezier::EASE_DRAWER.eval(((t_s - intro_start) / intro_dur).clamp(0.0, 1.0));
    let p_outro = CubicBezier::EASE_DRAWER.eval(((t_s - outro_start) / outro_dur).clamp(0.0, 1.0));
    let cover_split = (p_intro * (1.0 - p_outro)) as f32;

    let l_in = CubicBezier::EASE_DRAWER
        .eval(((t_s - (intro_start + 0.10)) / (intro_dur * 0.92)).clamp(0.0, 1.0));
    let l_out = CubicBezier::EASE_DRAWER
        .eval(((t_s - (outro_start - 0.08)) / (outro_dur * 0.82)).clamp(0.0, 1.0));
    let lyrics_vis = (l_in * (1.0 - l_out)) as f32;

    (cover_split, lyrics_vis)
}

#[allow(clippy::too_many_arguments)]
fn render_frame(
    t_s: f64,
    total_dur_s: f64,
    first_lyric_t: f64,
    last_lyric_end_t: f64,
    cfg: &AnimationConfig,
    cues: &[Cue],
    baked: &BakedLayout,
    bold_font: &FontArc,
    med_font: &FontArc,
    clock_glyphs: &HashMap<char, CachedGlyph>,
    clock_px: f32,
    clock_ascent: f32,
    bg_w: usize,
    bg_h: usize,
    base_bg_small: &[u8],
    shade_small: &[f32],
    custom_bg_rgb: Option<&[u8]>,
    cover: Option<&CoverAssets>,
    static_overlay: Option<&StaticOverlay>,
    scale_factor: f32,
    px_size: f32,
    ascent: f32,
    left_col_x: f32,
    left_col_w: f32,
    lyrics_x: f32,
    lyrics_w: f32,
    resolved_align: &str,
    is_portrait: bool,
    portrait_top_clip: f32,
    active_rgb: [u8; 3],
    inactive_rgb: [u8; 3],
    glow_rgb: [u8; 3],
    effective_transparent: bool,
) -> Vec<u8> {
    let w = cfg.width as usize;
    let h = cfg.height as usize;

    let mut canvas = if effective_transparent {
        FrameCanvas::Rgba(vec![0u8; w * h * 4])
    } else if let Some(bg_rgb) = custom_bg_rgb {
        FrameCanvas::Rgb(bg_rgb.to_vec())
    } else {
        let mut rgb = vec![0u8; w * h * 3];
        render_tesify_background_into_rgb(
            t_s, w, h, bg_w, bg_h, base_bg_small, shade_small, cover, cfg.animated_background, &mut rgb,
        );
        FrameCanvas::Rgb(rgb)
    };

    let has_meta = cfg.show_cover || cfg.show_title || cfg.show_artist;
    let (cover_split, lyrics_vis) = intro_outro_progress(
        t_s,
        first_lyric_t,
        last_lyric_end_t,
        cfg.intro_outro_split && has_meta,
    );

    // Static cover/title overlay (landscape left column OR portrait 9:16 top header)
    if let Some(ov) = static_overlay {
        if cover_split < 0.999 {
            if is_portrait {
                let dy = ((h as f32) * 0.36 - 88.0 * scale_factor) * (1.0 - cover_split);
                let sc = 1.0 + 0.16 * (1.0 - cover_split);
                canvas.blit_overlay_transformed(w, h, ov, 0.0, dy, sc);
            } else {
                let left_center_x = left_col_x + left_col_w * 0.5;
                let dx = ((w as f32) * 0.5 - left_center_x) * (1.0 - cover_split);
                let sc = 1.0 + 0.08 * (1.0 - cover_split);
                canvas.blit_overlay_transformed(w, h, ov, dx, 0.0, sc);
            }
        } else {
            canvas.blit_overlay(w, h, ov);
        }
    }

    // Portrait 9:16 bottom progress bar
    if is_portrait && has_meta {
        draw_portrait_progress_bar(
            &mut canvas,
            w,
            h,
            68.0 * scale_factor,
            t_s,
            total_dur_s,
            scale_factor,
            med_font,
            clock_glyphs,
            clock_px,
            clock_ascent,
        );
    }

    let rows = &baked.rows;
    if rows.is_empty() || lyrics_vis <= 0.004 {
        return canvas.into_bytes();
    }

    let lyrics_slide_x = if !is_portrait && lyrics_vis < 0.999 {
        ((w as f32) * 0.5 - (lyrics_x + lyrics_w * 0.38)) * 0.55 * (1.0 - lyrics_vis)
    } else {
        0.0
    };
    let lyrics_slide_y = if is_portrait && lyrics_vis < 0.999 {
        72.0 * scale_factor * (1.0 - lyrics_vis)
    } else {
        0.0
    };
    let eff_lyrics_x = lyrics_x + lyrics_slide_x;

    let time_s = t_s - (cfg.offset_ms as f64 / 1000.0);
    let active = active_cue_at(cues, time_s);
    let anchor_y = if is_portrait && has_meta {
        ((h as f32) * 0.36).max(portrait_top_clip + 90.0 * scale_factor)
    } else {
        (h as f32) * 0.32
    };
    let trans_s = (cfg.row_transition_ms.max(120.0) as f64) / 1000.0;
    let stagger_ms = cfg.row_stagger_ms.max(0.0) as f64;
    let mode = cfg.animation_mode.as_str();

    let since_active_change = if active >= 0 {
        (time_s - cues[active as usize].start_s).max(0.0)
    } else {
        10.0
    };
    let prev_active = (active - 1).max(-1);
    let p_op = CubicBezier::EASE.eval(since_active_change / 0.400) as f32;
    let p_blur = CubicBezier::EASE.eval(since_active_change / 0.500) as f32;
    let p_scale = CubicBezier::EASE_OUT.eval(since_active_change / 0.500) as f32;

    let start_i = (active - 6).max(0) as usize;
    let end_i = ((active + 10).max(8) as usize).min(rows.len());
    let base_offset = -(rows[0].offset_top - anchor_y);

    let portrait_bottom_clip = (h as f32) - 148.0 * scale_factor;
    let fade_zone = 110.0 * scale_factor;

    for i in start_i..end_i {
        let row = &rows[i];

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

        let screen_y = row.offset_top + row_translate_y + lyrics_slide_y;
        if screen_y > h as f32 + 100.0 || screen_y + row.height < -140.0 {
            continue;
        }

        // Smooth vertical viewport clipping for 9:16 + intro/outro fade!
        let viewport_fade = (if is_portrait && has_meta {
            let top_f = ((screen_y - portrait_top_clip) / fade_zone).clamp(0.0, 1.0);
            let bot_f = ((portrait_bottom_clip - (screen_y + row.height)) / fade_zone).clamp(0.0, 1.0);
            top_f.min(bot_f)
        } else {
            1.0
        }) * lyrics_vis;
        if viewport_fade <= 0.005 {
            continue;
        }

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
        let origin_ratio_x = row.origin_ratio_x;

        // Countdown cue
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
            let pad = row.pad;
            let mw = (rw.ceil() as i32 + pad * 2).max(4) as usize;
            let mh = (row.height.ceil() as i32 + pad * 2).max(4) as usize;
            let mut mask = vec![0u8; mw * mh];
            let x_start = cx;
            let pad_v = cfg.row_gap_px.max(0.0) * scale_factor;
            for ch in label.chars() {
                if let Some(g) = baked.glyphs.get(&ch) {
                    let gx0 = pad + (cx - x_start).round() as i32 + g.min_x;
                    let gy0 = pad + (pad_v + ascent).round() as i32 + g.min_y;
                    for gy in 0..g.height {
                        let ly = gy0 + gy as i32;
                        if ly < 0 || ly >= mh as i32 { continue; }
                        for gx in 0..g.width {
                            let ga = g.alpha[gy * g.width + gx];
                            if ga == 0 { continue; }
                            let lx = gx0 + gx as i32;
                            if lx < 0 || lx >= mw as i32 { continue; }
                            mask[ly as usize * mw + lx as usize] = ga;
                        }
                    }
                }
                cx += scaled_f.h_advance(bold_font.glyph_id(ch));
            }
            canvas.blit_colored_alpha(
                w, h, &mask, mw, mh,
                eff_lyrics_x + x_start - pad as f32, screen_y - pad as f32,
                pad as f32 + rw * origin_ratio_x, pad as f32 + row.height * 0.5,
                row_scale, row_opacity * viewport_fade,
                if is_active { active_rgb } else { inactive_rgb },
            );
            continue;
        }

        if row.blur_masks.is_empty() {
            continue;
        }

        let origin_x_in_mask = (lyrics_w * origin_ratio_x) - row.bbox_x as f32 + row.pad as f32;
        let origin_y_in_mask = row.pad as f32 + row.height * 0.5;
        let dest_x = eff_lyrics_x + row.bbox_x as f32 - row.pad as f32;
        let dest_y = screen_y - row.pad as f32;
        let glow_factor = (cfg.glow_intensity.clamp(0.0, 200.0)) / 100.0;

        // FAST PATH for ALL inactive rows (or line-mode active row):
        // Uses pre-baked 1-channel blur pyramid -> ZERO glyph rasterization, ZERO blur per frame!
        if !is_active || mode == "line" {
            let eff_opacity = if mode == "line" {
                row_opacity
            } else {
                let eff0 = if prev_active < 0 || (i as isize) > prev_active {
                    op0 * 0.55
                } else {
                    op0
                };
                let eff1 = if is_past { op1 } else { op1 * 0.55 };
                eff0 + (eff1 - eff0) * p_op
            };
            let blur_idx = (row_blur.round() as usize).min(row.blur_masks.len() - 1);
            if is_active && mode == "line" && glow_factor > 0.01 {
                let gr = (7.0 * scale_factor * (0.75 + 0.25 * glow_factor)).round().max(2.0) as usize;
                let gmask = blur_alpha_1ch(&row.blur_masks[0], row.mask_w, row.mask_h, gr);
                canvas.blit_colored_alpha(
                    w, h, &gmask, row.mask_w, row.mask_h,
                    dest_x, dest_y, origin_x_in_mask, origin_y_in_mask,
                    row_scale, (0.30 * glow_factor).min(0.95) * eff_opacity * viewport_fade,
                    glow_rgb,
                );
            }
            canvas.blit_colored_alpha(
                w, h, &row.blur_masks[blur_idx], row.mask_w, row.mask_h,
                dest_x, dest_y, origin_x_in_mask, origin_y_in_mask,
                row_scale, eff_opacity * viewport_fade,
                if is_active { active_rgb } else { inactive_rgb },
            );
            continue;
        }

        // ACTIVE ROW in "letter" / "word" mode: dynamic 1-channel alpha painting!
        let unsung_base = (op0 * 0.55) + (0.29 - op0 * 0.55) * p_op;
        let roman_active_alpha = (op0 * 0.55 * 0.62) + (0.68 - op0 * 0.55 * 0.62) * p_op;
        let mw = row.mask_w;
        let mh = row.mask_h;
        let split_colors = active_rgb != inactive_rgb;
        let mut mask = vec![0u8; mw * mh];
        let mut unlit_mask = if split_colors { vec![0u8; mw * mh] } else { Vec::new() };
        let mut glow_mask = vec![0u8; mw * mh];
        let mut has_singing = false;
        let mut has_unlit_split = false;

        for lt in &row.letters {
            let (g_opt, cur_ascent, letter_alpha, lift_y, add_glow, lit_ratio): (Option<&CachedGlyph>, f32, f32, f32, bool, f32) = match lt.kind {
                LetterKind::Roman | LetterKind::Translation => (
                    baked.roman_glyphs.get(&lt.ch),
                    baked.roman_ascent,
                    roman_active_alpha,
                    0.0,
                    false,
                    1.0,
                ),
                LetterKind::Main | LetterKind::Bg => {
                    let is_bg = lt.kind == LetterKind::Bg;
                    let (g_opt, cur_ascent, base_unsung, lit_target, lift_mult) = if is_bg {
                        (baked.bg_glyphs.get(&lt.ch), baked.bg_ascent, unsung_base * 0.85, 0.88f32, 0.72f32)
                    } else {
                        (baked.glyphs.get(&lt.ch), ascent, unsung_base, 1.0f32, 1.0f32)
                    };
                    let word_span = (lt.word_end_s - lt.word_start_s).max(0.001);
                    let w_prog = ((time_s - lt.word_start_s) / word_span).clamp(0.0, 1.0);
                    let is_word_singing = time_s >= lt.word_start_s && time_s < lt.word_end_s;

                    let (alpha, lift, glow, l_ratio) = if mode == "word" {
                        let wp = if time_s >= lt.word_start_s {
                            CubicBezier::EASE_OUT
                                .eval(((time_s - lt.word_start_s) / 0.14).clamp(0.0, 1.0))
                                as f32
                        } else {
                            0.0
                        };
                        let alpha = base_unsung + (lit_target - base_unsung) * wp;
                        let lift = if is_word_singing {
                            let lp = CubicBezier::EASE_OUT
                                .eval(((time_s - lt.word_start_s) / 0.30).clamp(0.0, 1.0))
                                as f32;
                            -2.0 * scale_factor * lift_mult * lp
                        } else {
                            0.0
                        };
                        (alpha, lift, is_word_singing && alpha > 0.42, wp)
                    } else {
                        let count = lt.word_letter_count as f64;
                        let lit_pos = if time_s < lt.word_start_s {
                            0.0
                        } else {
                            w_prog * count + 0.35
                        };
                        let t_lit = (lit_pos - lt.letter_idx as f64).clamp(0.0, 1.0) as f32;
                        let smooth = t_lit * t_lit * (3.0 - 2.0 * t_lit);
                        let alpha = base_unsung + (lit_target - base_unsung) * smooth;

                        let slot = word_span / count;
                        let l_start = lt.word_start_s + (lt.letter_idx as f64) * slot;
                        let wave_dur = (slot * 1.45).max(0.22);
                        let u = (time_s - l_start) / wave_dur;
                        let (lift, letter_singing) = if u > 0.0 && u < 1.0 {
                            let arch = (std::f64::consts::PI * u.powf(0.72)).sin().max(0.0) as f32;
                            (-3.2 * scale_factor * lift_mult * arch, true)
                        } else {
                            (0.0, false)
                        };
                        (alpha, lift, letter_singing && alpha > 0.42, smooth)
                    };
                    (g_opt, cur_ascent, alpha, lift, glow, l_ratio)
                }
            };

            let Some(g) = g_opt else { continue };
            let gx0 = row.pad + (lt.x.round() as i32 - row.bbox_x) + g.min_x;
            let gy0 = row.pad + (lt.y + cur_ascent + lift_y).round() as i32 + g.min_y;
            if add_glow && glow_factor > 0.01 {
                has_singing = true;
            }
            let use_unlit_buf = split_colors && lit_ratio < 0.5;
            if use_unlit_buf {
                has_unlit_split = true;
            }
            let la256 = (letter_alpha * 256.0).round() as u32;

            for gy in 0..g.height {
                let ly = gy0 + gy as i32;
                if ly < 0 || ly >= mh as i32 { continue; }
                let m_row = ly as usize * mw;
                let g_row = gy * g.width;
                for gx in 0..g.width {
                    let ga = g.alpha[g_row + gx] as u32;
                    if ga == 0 { continue; }
                    let lx = gx0 + gx as i32;
                    if lx < 0 || lx >= mw as i32 { continue; }
                    let s = (ga * la256) >> 8;
                    let idx = m_row + lx as usize;
                    if use_unlit_buf {
                        let d = unlit_mask[idx] as u32;
                        unlit_mask[idx] = (s + ((d * (255 - s) + 128) >> 8)).min(255) as u8;
                    } else {
                        let d = mask[idx] as u32;
                        mask[idx] = (s + ((d * (255 - s) + 128) >> 8)).min(255) as u8;
                    }
                    if add_glow && glow_factor > 0.01 {
                        let gd = glow_mask[idx] as u32;
                        glow_mask[idx] = (s + ((gd * (255 - s) + 128) >> 8)).min(255) as u8;
                    }
                }
            }
        }

        if has_singing && glow_factor > 0.01 {
            let gr = (7.0 * scale_factor * (0.75 + 0.25 * glow_factor)).round().max(2.0) as usize;
            let blurred_glow = blur_alpha_1ch(&glow_mask, mw, mh, gr);
            canvas.blit_colored_alpha(
                w, h, &blurred_glow, mw, mh,
                dest_x, dest_y, origin_x_in_mask, origin_y_in_mask,
                row_scale, (0.34 * glow_factor).min(0.98) * viewport_fade,
                glow_rgb,
            );
        }

        if has_unlit_split {
            if row_blur >= 0.6 {
                let blurred_u = blur_alpha_1ch(&unlit_mask, mw, mh, row_blur.round() as usize);
                canvas.blit_colored_alpha(
                    w, h, &blurred_u, mw, mh,
                    dest_x, dest_y, origin_x_in_mask, origin_y_in_mask,
                    row_scale, viewport_fade, inactive_rgb,
                );
            } else {
                canvas.blit_colored_alpha(
                    w, h, &unlit_mask, mw, mh,
                    dest_x, dest_y, origin_x_in_mask, origin_y_in_mask,
                    row_scale, viewport_fade, inactive_rgb,
                );
            }
        }

        if row_blur >= 0.6 {
            let blurred = blur_alpha_1ch(&mask, mw, mh, row_blur.round() as usize);
            canvas.blit_colored_alpha(
                w, h, &blurred, mw, mh,
                dest_x, dest_y, origin_x_in_mask, origin_y_in_mask,
                row_scale, viewport_fade, active_rgb,
            );
        } else {
            canvas.blit_colored_alpha(
                w, h, &mask, mw, mh,
                dest_x, dest_y, origin_x_in_mask, origin_y_in_mask,
                row_scale, viewport_fade, active_rgb,
            );
        }
    }

    canvas.into_bytes()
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
    F: Fn(RenderProgressEvent) + Sync + Send,
{
    if lines.is_empty() {
        return Err("Нет строк текста для рендера".to_string());
    }

    let w = config.width as usize;
    let h = config.height as usize;
    let is_portrait = h > w;
    let scale_factor = (w.min(h) as f32) / 1080.0;

    let (bold_font, med_font) = load_fonts(&config.font_family);

    let has_meta = config.show_cover || config.show_title || config.show_artist;
    let resolved_align = match config.text_align.as_str() {
        "center" => "center",
        "right" => "right",
        _ => "left",
    };
    let resolved_meta_align = match config.meta_align.as_str() {
        "center" => "center",
        "right" => "right",
        _ => "left",
    };

    let (left_col_x, left_col_w, lyrics_x, lyrics_w) = if is_portrait {
        let pad_x = 68.0 * scale_factor;
        (0.0, 0.0, pad_x, (w as f32) - pad_x * 2.0)
    } else if has_meta {
        let pad_x = ((w as f32) * 0.05).clamp(30.0 * scale_factor, 88.0 * scale_factor);
        let base_gap = ((w as f32) * 0.055).clamp(28.0 * scale_factor, 96.0 * scale_factor);
        let gap = (base_gap * (config.columns_gap_scale.clamp(0.0, 220.0) / 100.0)).min((w as f32) * 0.25);
        let inner = (w as f32) - pad_x * 2.0 - gap;
        let left_weight = if config.show_cover {
            (0.87 + ((config.cover_scale - 100.0).max(0.0) / 100.0) * 0.18).min(1.05)
        } else {
            0.76
        };
        let lw_col = inner * (left_weight / 2.0);
        let rw_col = inner - lw_col;
        (pad_x, lw_col, pad_x + lw_col + gap, rw_col)
    } else {
        let max_c = (980.0 * scale_factor).min((w as f32) * 0.86);
        let lx = ((w as f32) - max_c) * 0.5;
        (0.0, 0.0, lx, max_c)
    };

    let base_px = if is_portrait {
        46.0 * scale_factor
    } else {
        ((w as f32) * 0.028).clamp(23.0 * scale_factor, 44.0 * scale_factor)
    };
    let px_size = (base_px * (config.text_scale / 100.0)).max(14.0);
    let scaled_font = bold_font.as_scaled(css_px_scale(&bold_font, px_size));
    let line_height_mult = config.line_height_mult.clamp(1.0, 2.0);
    let line_height = px_size * line_height_mult;
    let font_h = scaled_font.ascent() - scaled_font.descent();
    let ascent = (line_height - font_h) * 0.5 + scaled_font.ascent();

    let offset_s = config.offset_ms as f64 / 1000.0;
    let cues = build_lyric_cues(
        lines,
        offset_s,
        config.split_bg_vocals,
        config.duet_alignment,
        config.show_romanization,
        config.show_translation,
        config.intro_outro_split && has_meta,
    );
    let first_lyric_t = cues
        .iter()
        .find(|c| matches!(c.kind, CueKind::Lyrics { .. }))
        .map(|c| c.start_s + offset_s)
        .unwrap_or(0.0);
    let last_lyric_end_t = cues
        .iter()
        .rev()
        .find(|c| matches!(c.kind, CueKind::Lyrics { .. }))
        .map(|c| c.end_s + offset_s)
        .unwrap_or(30.0);
    let pad_v = config.row_gap_px.max(0.0) * scale_factor;
    let top_pad = 64.0 * scale_factor;
    let baked = layout_and_bake_rows(
        &cues,
        &bold_font,
        &med_font,
        px_size,
        ascent,
        line_height_mult,
        config.bg_vocal_scale,
        config.bg_vocal_gap_px,
        config.roman_gap_px,
        config.translation_gap_px,
        lyrics_w,
        resolved_align,
        pad_v,
        top_pad,
        config.max_line_blur_px * scale_factor,
        scale_factor,
    );

    let card_px = if is_portrait {
        (112.0 * (config.cover_scale / 100.0) * scale_factor).clamp(44.0 * scale_factor, 240.0 * scale_factor) as usize
    } else {
        let max_cover_h = ((h as f32) - 140.0 * scale_factor).max(72.0 * scale_factor);
        ((390.0 * (config.cover_scale / 100.0) * scale_factor)
            .min(left_col_w.max(200.0))
            .min(max_cover_h))
        .clamp(64.0, 1440.0) as usize
    };
    let cover = load_cover_assets(cover_path, card_px);

    let (static_overlay, portrait_top_clip) = if has_meta {
        if is_portrait {
            let (ov, top_clip) = bake_portrait_header_overlay(
                w,
                h,
                68.0 * scale_factor,
                88.0 * scale_factor,
                cover.as_ref(),
                &bold_font,
                &med_font,
                title,
                artist,
                config.show_cover,
                config.show_title,
                config.show_artist,
                config.title_scale,
                config.artist_scale,
                config.cover_meta_gap_px,
                config.title_artist_gap_px,
                resolved_meta_align,
                scale_factor,
            );
            (Some(ov), top_clip)
        } else {
            let ov = bake_left_column_overlay(
                w,
                h,
                left_col_x,
                left_col_w,
                cover.as_ref(),
                &bold_font,
                &med_font,
                title,
                artist,
                config.show_cover,
                config.show_title,
                config.show_artist,
                config.title_scale,
                config.artist_scale,
                config.cover_meta_gap_px,
                config.title_artist_gap_px,
                resolved_meta_align,
                scale_factor,
            );
            (Some(ov), 0.0)
        }
    } else {
        (None, 0.0)
    };

    // Pre-cache tiny clock glyphs for 9:16 bottom progress bar
    let clock_px = (20.0 * scale_factor).max(10.0);
    let clock_scaled = med_font.as_scaled(css_px_scale(&med_font, clock_px));
    let clock_ascent = clock_scaled.ascent();
    let mut clock_glyphs = HashMap::new();
    if is_portrait && has_meta {
        for ch in "0123456789:-".chars() {
            if let Some(g) = cache_glyph_for(&med_font, clock_px, ch) {
                clock_glyphs.insert(ch, g);
            }
        }
    }

    let active_rgb = parse_hex_rgb(&config.text_color, [255, 255, 255]);
    let inactive_rgb = parse_hex_rgb(&config.inactive_text_color, [255, 255, 255]);
    let glow_rgb = parse_hex_rgb(&config.glow_color, [255, 255, 255]);
    let effective_transparent = config.transparent_background || config.bg_type == "transparent";

    // Quarter-res background grids (only needed for default orbits mode!)
    let bg_w = (w / 4).max(160);
    let bg_h = (h / 4).max(90);
    let needs_orbits_bg = !effective_transparent && config.bg_type == "orbits";
    let (base_bg_small, shade_small) = if needs_orbits_bg {
        (build_tesify_base_bg_rgb(bg_w, bg_h), build_tesify_shade_alpha(bg_w, bg_h))
    } else {
        (Vec::new(), Vec::new())
    };

    // Pre-bake static custom backgrounds (solid / gradient / image) or open video bg reader
    let mut static_custom_bg: Option<Vec<u8>> = None;
    let mut video_bg_reader: Option<VideoBgReader> = None;
    if !effective_transparent {
        match config.bg_type.as_str() {
            "solid" => {
                let c = parse_hex_rgb(&config.bg_solid_color, [18, 18, 18]);
                static_custom_bg = Some(build_solid_bg_rgb(w, h, c));
            }
            "gradient" => {
                let c0 = parse_hex_rgb(&config.bg_gradient_start, [30, 41, 59]);
                let c1 = parse_hex_rgb(&config.bg_gradient_end, [15, 23, 42]);
                static_custom_bg = Some(build_gradient_bg_rgb(w, h, c0, c1, config.bg_gradient_angle));
            }
            "image" => {
                if let Some(p) = config.bg_media_path.as_deref() {
                    static_custom_bg = load_custom_bg_image_rgb(
                        p, w, h, config.bg_blur_px, config.bg_dim_opacity, scale_factor,
                    );
                }
                if static_custom_bg.is_none() {
                    static_custom_bg = Some(build_solid_bg_rgb(w, h, parse_hex_rgb(&config.bg_solid_color, [18, 18, 18])));
                }
            }
            "video" => {
                if let Some(p) = config.bg_media_path.as_deref() {
                    video_bg_reader = VideoBgReader::open(
                        p, w, h, config.fps.clamp(24, 120), config.bg_blur_px, config.bg_dim_opacity, scale_factor,
                    );
                }
                if video_bg_reader.is_none() {
                    static_custom_bg = Some(build_solid_bg_rgb(w, h, parse_hex_rgb(&config.bg_solid_color, [18, 18, 18])));
                }
            }
            _ => {}
        }
    }

    let last_end_sec = if config.intro_outro_split && has_meta {
        (last_lyric_end_t + 2.8).max(cues.last().map(|c| c.end_s + 2.5).unwrap_or(30.0))
    } else {
        cues.last().map(|c| c.end_s + 2.5).unwrap_or(30.0)
    };
    let start_sec = config.start_sec.unwrap_or(0.0).max(0.0);
    let end_sec = config
        .end_sec
        .filter(|&e| e > start_sec + 0.5)
        .unwrap_or(last_end_sec);
    let duration_sec = (end_sec - start_sec).max(1.0);
    let fps = config.fps.clamp(24, 120);
    let total_frames = (duration_sec * fps as f64).ceil() as u32;

    if let Some(parent) = PathBuf::from(output_path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let is_webm = output_path.to_lowercase().ends_with(".webm");
    let raw_pix_fmt = if effective_transparent { "rgba" } else { "rgb24" };

    let mut ffmpeg = Command::new(crate::ytmusic::resolve_tool_bin("ffmpeg"));
    ffmpeg.args([
        "-y",
        "-f",
        "rawvideo",
        "-vcodec",
        "rawvideo",
        "-pix_fmt",
        raw_pix_fmt,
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

    if effective_transparent {
        if is_webm {
            ffmpeg.args([
                "-c:v", "libvpx-vp9",
                "-pix_fmt", "yuva420p",
                "-auto-alt-ref", "0",
                "-b:v", "0",
                "-crf", "24",
                "-deadline", "realtime",
                "-cpu-used", "5",
                "-row-mt", "1",
            ]);
        } else {
            // ProRes 4444 (.mov) — fast encoding & native alpha in Premiere / DaVinci / After Effects / CapCut
            ffmpeg.args([
                "-c:v", "prores_ks",
                "-profile:v", "4",
                "-vendor", "apl0",
                "-pix_fmt", "yuva444p10le",
            ]);
        }
    } else {
        let encoder = detect_video_encoder();
        match encoder {
            VideoEncoder::Nvenc => {
                ffmpeg.args([
                    "-c:v", "h264_nvenc",
                    "-preset", "p4",
                    "-rc", "vbr",
                    "-cq", "19",
                    "-b:v", "0",
                    "-pix_fmt", "yuv420p",
                ]);
            }
            VideoEncoder::Amf => {
                ffmpeg.args([
                    "-c:v", "h264_amf",
                    "-quality", "speed",
                    "-rc", "cqp",
                    "-qp_i", "19",
                    "-qp_p", "19",
                    "-pix_fmt", "yuv420p",
                ]);
            }
            VideoEncoder::Qsv => {
                ffmpeg.args([
                    "-c:v", "h264_qsv",
                    "-preset", "veryfast",
                    "-global_quality", "19",
                    "-pix_fmt", "yuv420p",
                ]);
            }
            VideoEncoder::X264 => {
                ffmpeg.args([
                    "-c:v", "libx264",
                    "-preset", "veryfast",
                    "-crf", "19",
                    "-pix_fmt", "yuv420p",
                ]);
            }
        }
        ffmpeg.args(["-movflags", "+faststart"]);
    }

    if use_audio {
        if effective_transparent && is_webm {
            ffmpeg.args(["-c:a", "libopus", "-b:a", "192k", "-shortest"]);
        } else {
            ffmpeg.args(["-c:a", "aac", "-b:a", "192k", "-shortest"]);
        }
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
        .map_err(|e| format!("Не удалось запустить ffmpeg: {e}"))?;

    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Не удалось открыть stdin ffmpeg".to_string())?;

    // Dedicated piped writer thread so Rayon renders continuously without I/O stalls!
    let (tx, rx) = sync_channel::<Vec<Vec<u8>>>(2);
    let writer_handle = std::thread::spawn(move || -> Result<(), String> {
        let mut writer = BufWriter::with_capacity(8 * 1024 * 1024, stdin);
        while let Ok(batch) = rx.recv() {
            for frame_buf in batch {
                writer
                    .write_all(&frame_buf)
                    .map_err(|e| format!("Ошибка записи кадра в ffmpeg: {e}"))?;
            }
        }
        writer
            .flush()
            .map_err(|e| format!("Ошибка flush stdin ffmpeg: {e}"))?;
        Ok(())
    });

    let started = Instant::now();
    let bpp = if effective_transparent { 4 } else { 3 };
    let frame_bytes = (w * h * bpp).max(1);
    let batch_size: u32 = ((128 * 1024 * 1024) / frame_bytes).clamp(4, 32) as u32;
    let mut rendered: u32 = 0;

    while rendered < total_frames {
        if cancel_flag.load(Ordering::Relaxed) {
            drop(tx);
            let _ = writer_handle.join();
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
        let batch_len = (end_batch - rendered) as usize;
        let video_batch: Vec<Option<Vec<u8>>> = if let Some(reader) = video_bg_reader.as_mut() {
            (0..batch_len).map(|_| reader.read_frame()).collect()
        } else {
            Vec::new()
        };

        let frames: Vec<Vec<u8>> = (0..batch_len)
            .into_par_iter()
            .map(|idx| {
                let f = rendered + idx as u32;
                let t_s = start_sec + (f as f64) / (fps as f64);
                let frame_bg: Option<&[u8]> = video_batch
                    .get(idx)
                    .and_then(|o| o.as_deref())
                    .or(static_custom_bg.as_deref());
                render_frame(
                    t_s,
                    last_end_sec,
                    first_lyric_t,
                    last_lyric_end_t,
                    config,
                    &cues,
                    &baked,
                    &bold_font,
                    &med_font,
                    &clock_glyphs,
                    clock_px,
                    clock_ascent,
                    bg_w,
                    bg_h,
                    &base_bg_small,
                    &shade_small,
                    frame_bg,
                    cover.as_ref(),
                    static_overlay.as_ref(),
                    scale_factor,
                    px_size,
                    ascent,
                    left_col_x,
                    left_col_w,
                    lyrics_x,
                    lyrics_w,
                    resolved_align,
                    is_portrait,
                    portrait_top_clip,
                    active_rgb,
                    inactive_rgb,
                    glow_rgb,
                    effective_transparent,
                )
            })
            .collect();

        if tx.send(frames).is_err() {
            let _ = child.kill();
            break;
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

    drop(tx);
    let write_res = writer_handle
        .join()
        .map_err(|_| "Паника потока записи ffmpeg".to_string())?;
    write_res?;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::types::LyricWord;

    #[test]
    fn test_split_parenthesized_inline_and_overlapping() {
        let lines = vec![
            LyricLine {
                time_ms: 1000,
                end_ms: Some(4000),
                text: "Я иду домой (иду домой)".to_string(),
                words: vec![
                    LyricWord { start_ms: 1000, end_ms: 1400, text: "Я".into(), syllables: None },
                    LyricWord { start_ms: 1400, end_ms: 2000, text: "иду".into(), syllables: None },
                    LyricWord { start_ms: 2000, end_ms: 2700, text: "домой".into(), syllables: None },
                    LyricWord { start_ms: 2200, end_ms: 2900, text: "(иду".into(), syllables: None },
                    LyricWord { start_ms: 2900, end_ms: 3800, text: "домой)".into(), syllables: None },
                ],
                background: None,
                alignment: None,
                romanization: None,
                translation: None,
            },
            LyricLine {
                time_ms: 5000,
                end_ms: Some(8000),
                text: "Свет погас".to_string(),
                words: vec![],
                background: None,
                alignment: Some("end".to_string()),
                romanization: None,
                translation: None,
            },
            // Separate all-parenthesized line overlapping line 2 (5000..8000)
            LyricLine {
                time_ms: 6200,
                end_ms: Some(8500),
                text: "(оу, да)".to_string(),
                words: vec![],
                background: None,
                alignment: None,
                romanization: None,
                translation: None,
            },
        ];

        let cues = build_lyric_cues(&lines, 0.0, true, true, true, false, false);
        assert_eq!(cues.len(), 2, "Overlapping parenthesized line should merge into previous cue");

        match &cues[0].kind {
            CueKind::Lyrics { words, bg_words, romanization, is_duet_right, .. } => {
                let m: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
                let b: Vec<&str> = bg_words.iter().map(|w| w.text.as_str()).collect();
                assert_eq!(m, vec!["Я", "иду", "домой"]);
                assert_eq!(b, vec!["иду", "домой"]);
                assert!(!is_duet_right);
                assert_eq!(romanization.as_deref(), Some("Ya idu domoy"));
                assert!((bg_words[0].start_s - 2.2).abs() < 1e-6);
            }
            _ => panic!("expected lyrics cue"),
        }

        match &cues[1].kind {
            CueKind::Lyrics { words, bg_words, is_duet_right, .. } => {
                let m: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
                let b: Vec<&str> = bg_words.iter().map(|w| w.text.as_str()).collect();
                assert_eq!(m, vec!["Свет", "погас"]);
                assert_eq!(b, vec!["оу,", "да"]);
                assert!(*is_duet_right, "v2 duet line should align right");
                assert!((cues[1].end_s - 8.5).abs() < 1e-6);
            }
            _ => panic!("expected lyrics cue"),
        }
    }

    #[tokio::test]
    #[ignore]
    async fn live_verify_duet_and_alpha_916_render() {
        use crate::lyrics::repository::search_all_lyrics;

        for q in [
            "Lady Gaga, Bruno Mars - Die With A Smile",
            "Shawn Mendes, Camila Cabello - Senorita",
            "Billie Eilish, Khalid - lovely",
        ] {
            let res = search_all_lyrics(q, None, None, None).await;
            let best = res.sources.iter().find(|s| s.status == "found");
            if let Some(src) = best {
                let right_cnt = src.lines.iter().filter(|l| l.alignment.as_deref() == Some("end")).count();
                let total_cnt = src.lines.len();
                println!("DUET CHECK [{}] via {}: {}/{} right-aligned lines", q, src.name, right_cnt, total_cnt);
            }
        }

        // Verify 9:16 transparent ProRes 4444 render with duets + romanization
        let lines = vec![
            LyricLine {
                time_ms: 0,
                end_ms: Some(1500),
                text: "If the world was ending".into(),
                words: vec![],
                background: None,
                alignment: Some("start".into()),
                romanization: None,
                translation: None,
            },
            LyricLine {
                time_ms: 1500,
                end_ms: Some(3000),
                text: "I wanna be next to you".into(),
                words: vec![],
                background: None,
                alignment: Some("end".into()),
                romanization: None,
                translation: None,
            },
        ];
        let cfg = AnimationConfig {
            width: 1080,
            height: 1920,
            fps: 60,
            animation_mode: "letter".into(),
            font_family: "Manrope".into(),
            text_scale: 100.0,
            cover_scale: 100.0,
            title_scale: 100.0,
            artist_scale: 100.0,
            row_gap_px: 13.0,
            line_height_mult: 1.4,
            bg_vocal_gap_px: -2.0,
            bg_vocal_scale: 68.0,
            roman_gap_px: 1.0,
            cover_meta_gap_px: 26.0,
            title_artist_gap_px: 8.0,
            columns_gap_scale: 100.0,
            text_align: "left".into(),
            meta_align: "left".into(),
            show_cover: true,
            show_title: true,
            show_artist: true,
            animated_background: false,
            split_bg_vocals: true,
            duet_alignment: true,
            show_romanization: true,
            show_translation: false,
            translation_lang: "ru".into(),
            translation_gap_px: 1.0,
            transparent_background: true,
            text_color: "#ffffff".into(),
            inactive_text_color: "#ffffff".into(),
            glow_color: "#ffffff".into(),
            glow_intensity: 100.0,
            bg_type: "transparent".into(),
            bg_solid_color: "#121212".into(),
            bg_gradient_start: "#1e293b".into(),
            bg_gradient_end: "#0f172a".into(),
            bg_gradient_angle: 135.0,
            bg_media_path: None,
            bg_media_url: None,
            bg_blur_px: 0.0,
            bg_dim_opacity: 0.35,
            intro_outro_split: true,
            row_transition_ms: 640.0,
            row_stagger_ms: 45.0,
            max_line_blur_px: 2.5,
            past_min_opacity: 0.16,
            upcoming_base_opacity: 0.60,
            offset_ms: 0,
            start_sec: Some(0.0),
            end_sec: Some(1.0),
            include_audio: false,
        };
        let out = std::env::temp_dir().join("lyrics_alpha_916_test.mov");
        let out_str = out.to_string_lossy().into_owned();
        render_video_blocking(
            |_| {},
            &lines,
            &cfg,
            None,
            None,
            "Die With A Smile",
            "Lady Gaga, Bruno Mars",
            &out_str,
            Arc::new(AtomicBool::new(false)),
        )
        .expect("Alpha 9:16 render failed");

        let probe = Command::new("ffprobe")
            .args([
                "-v", "error",
                "-select_streams", "v:0",
                "-show_entries", "stream=codec_name,pix_fmt,width,height",
                "-of", "csv=p=0",
                &out_str,
            ])
            .output()
            .expect("ffprobe failed");
        let info = String::from_utf8_lossy(&probe.stdout).trim().to_string();
        println!("ALPHA 9:16 PROBE => {}", info);
        assert!(info.contains("prores") && info.contains("yuva444p") && info.contains("1080,1920"));
        let _ = std::fs::remove_file(&out);
    }
}
