use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use regex::Regex;
use once_cell::sync::Lazy;
use serde::Serialize;

use crate::lyrics::parsers::{classify_sync_type, parse_provider_lyrics};
use crate::lyrics::types::{LyricLine, ProviderResult, SyncType};
use crate::ytmusic::{probe_audio_duration, AudioTrackInfo, LocalMediaServer};

static SRT_TIME_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(\d{1,2}):(\d{2}):(\d{2})[,.](\d{1,3})\s*-->\s*(\d{1,2}):(\d{2}):(\d{2})[,.](\d{1,3})")
        .unwrap()
});
static HTML_TAG_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"<[^>]+>").unwrap());

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalMediaInfo {
    pub file_path: String,
    pub url: String,
    pub kind: String, // "image" | "video"
    pub file_name: String,
}

fn unique_key(prefix: &str, path: &Path) -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("file")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(24)
        .collect::<String>();
    format!("{prefix}_{stem}_{ts}")
}

pub async fn load_local_audio(
    media_server: &LocalMediaServer,
    source_path: &str,
) -> Result<AudioTrackInfo, String> {
    let path = PathBuf::from(source_path.trim());
    if !path.is_file() {
        return Err("Аудиофайл не найден".to_string());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(
        ext.as_str(),
        "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "opus" | "webm"
    ) {
        return Err("Поддерживаются аудиоформаты: mp3, wav, flac, m4a, aac, ogg, opus".to_string());
    }

    let duration_sec = probe_audio_duration(&path).await.unwrap_or(180.0);
    let key = unique_key("local_audio", &path);
    let stream_url = media_server.register_audio(&key, path.clone()).await;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Локальный трек")
        .to_string();

    Ok(AudioTrackInfo {
        video_id: key,
        title: stem,
        artist: String::new(),
        duration_sec,
        file_path: path.to_string_lossy().into_owned(),
        stream_url,
        cover_path: None,
        cover_url: None,
        source_kind: "local".to_string(),
    })
}

pub async fn load_local_cover(
    media_server: &LocalMediaServer,
    source_path: &str,
) -> Result<LocalMediaInfo, String> {
    let path = PathBuf::from(source_path.trim());
    if !path.is_file() {
        return Err("Файл обложки не найден".to_string());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") {
        return Err("Поддерживаются обложки: jpg, jpeg, png, webp".to_string());
    }
    let key = unique_key("local_cover", &path);
    let url = media_server.register_cover(&key, path.clone()).await;
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("cover")
        .to_string();

    Ok(LocalMediaInfo {
        file_path: path.to_string_lossy().into_owned(),
        url,
        kind: "image".to_string(),
        file_name,
    })
}

pub async fn load_local_background(
    media_server: &LocalMediaServer,
    source_path: &str,
) -> Result<LocalMediaInfo, String> {
    let path = PathBuf::from(source_path.trim());
    if !path.is_file() {
        return Err("Файл фона не найден".to_string());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let kind = if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") {
        "image"
    } else if matches!(ext.as_str(), "mp4" | "mov" | "webm" | "mkv" | "m4v") {
        "video"
    } else {
        return Err("Поддерживаются фоны: jpg, png, webp, mp4, mov, webm, mkv".to_string());
    };

    let key = unique_key("local_bg", &path);
    let url = media_server.register_bg(&key, path.clone()).await;
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("background")
        .to_string();

    Ok(LocalMediaInfo {
        file_path: path.to_string_lossy().into_owned(),
        url,
        kind: kind.to_string(),
        file_name,
    })
}

fn parse_hms_ms(h: &str, m: &str, s: &str, ms: &str) -> i64 {
    let hh = h.parse::<i64>().unwrap_or(0);
    let mm = m.parse::<i64>().unwrap_or(0);
    let ss = s.parse::<i64>().unwrap_or(0);
    let frac = match ms.len() {
        1 => ms.parse::<i64>().unwrap_or(0) * 100,
        2 => ms.parse::<i64>().unwrap_or(0) * 10,
        _ => ms.parse::<i64>().unwrap_or(0),
    };
    ((hh * 3600 + mm * 60 + ss) * 1000) + frac
}

fn parse_srt(raw: &str) -> Vec<LyricLine> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = Vec::new();
    for block in normalized.split("\n\n") {
        let mut bl = block.lines().map(str::trim).filter(|l| !l.is_empty());
        let mut time_match = None;
        let mut text_parts = Vec::new();
        for l in bl.by_ref() {
            if time_match.is_none() {
                if let Some(caps) = SRT_TIME_RE.captures(l) {
                    let start_ms = parse_hms_ms(&caps[1], &caps[2], &caps[3], &caps[4]);
                    let end_ms = parse_hms_ms(&caps[5], &caps[6], &caps[7], &caps[8]);
                    time_match = Some((start_ms, end_ms));
                }
            } else {
                let clean = HTML_TAG_RE.replace_all(l, "").trim().to_string();
                if !clean.is_empty() {
                    text_parts.push(clean);
                }
            }
        }
        if let Some((start_ms, end_ms)) = time_match {
            let text = text_parts.join(" ");
            if !text.is_empty() {
                lines.push(LyricLine {
                    time_ms: start_ms,
                    end_ms: Some(end_ms.max(start_ms + 200)),
                    text,
                    words: Vec::new(),
                    background: None,
                    alignment: None,
                    romanization: None,
                    translation: None,
                });
            }
        }
    }
    lines.sort_by_key(|l| l.time_ms);
    lines
}

pub async fn import_lyrics_file(source_path: &str) -> Result<ProviderResult, String> {
    let path = PathBuf::from(source_path.trim());
    if !path.is_file() {
        return Err("Файл текста не найден".to_string());
    }
    let raw = tokio::fs::read_to_string(&path)
        .await
        .map_err(|e| format!("Не удалось прочитать файл текста: {e}"))?;
    let trimmed = raw.trim_start_matches('\u{FEFF}').trim();
    if trimmed.is_empty() {
        return Err("Файл текста пуст".to_string());
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let (lines, format, cleaned_raw) = if ext == "srt" || SRT_TIME_RE.is_match(trimmed) {
        let srt_lines = parse_srt(trimmed);
        if srt_lines.is_empty() {
            return Err("Не удалось распознать строки в SRT файле".to_string());
        }
        (srt_lines, "SRT".to_string(), trimmed.to_string())
    } else if let Some(parsed) = parse_provider_lyrics(trimmed) {
        parsed
    } else {
        return Err("Не удалось распознать формат файла текста (.lrc / .ttml / .srt / .txt)".to_string());
    };

    let sync_type = classify_sync_type(&lines);
    let word_count: usize = lines.iter().map(|l| l.words.len()).sum();
    let line_count = lines.len();
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Импортированный текст")
        .to_string();

    Ok(ProviderResult {
        id: "local_file".to_string(),
        name: format!("Локальный файл ({format})"),
        origin: "Local".to_string(),
        supports_word_sync: matches!(sync_type, SyncType::Word),
        status: "found".to_string(),
        sync_type,
        latency_ms: 0,
        line_count,
        word_count,
        matched_title: Some(stem),
        matched_artist: None,
        matched_duration_sec: None,
        format: Some(format),
        raw: Some(cleaned_raw),
        lines,
        error: None,
    })
}

fn fmt_ass_time(ms: i64) -> String {
    let clamped = ms.max(0);
    let h = clamped / 3_600_000;
    let m = (clamped % 3_600_000) / 60_000;
    let s = (clamped % 60_000) / 1000;
    let cs = (clamped % 1000) / 10;
    format!("{h}:{m:02}:{s:02}.{cs:02}")
}

fn fmt_srt_time(ms: i64) -> String {
    let clamped = ms.max(0);
    let h = clamped / 3_600_000;
    let m = (clamped % 3_600_000) / 60_000;
    let s = (clamped % 60_000) / 1000;
    let rem = clamped % 1000;
    format!("{h:02}:{m:02}:{s:02},{rem:03}")
}

fn fmt_lrc_time(ms: i64) -> String {
    let clamped = ms.max(0);
    let m = clamped / 60_000;
    let s = (clamped % 60_000) / 1000;
    let cs = (clamped % 1000) / 10;
    format!("{m:02}:{s:02}.{cs:02}")
}

fn escape_ass(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('{', "\\{")
        .replace('}', "\\}")
        .replace('\n', "\\N")
}

fn resolve_line_end(lines: &[LyricLine], idx: usize) -> i64 {
    let line = &lines[idx];
    if let Some(e) = line.end_ms {
        if e > line.time_ms {
            return e;
        }
    }
    if let Some(last_w) = line.words.last() {
        if last_w.end_ms > line.time_ms {
            return last_w.end_ms;
        }
    }
    if let Some(next) = lines.get(idx + 1) {
        if next.time_ms > line.time_ms {
            return next.time_ms;
        }
    }
    line.time_ms + 3500
}

pub async fn export_subtitles(
    lines: &[LyricLine],
    format: &str,
    output_path: &str,
    offset_ms: i64,
    width: u32,
    height: u32,
    title: &str,
    font_family: &str,
) -> Result<String, String> {
    if lines.is_empty() {
        return Err("Нет строк для экспорта".to_string());
    }
    let fmt = format.trim().to_ascii_lowercase();
    let content = match fmt.as_str() {
        "ass" => {
            let play_x = width.max(320);
            let play_y = height.max(320);
            let font_size = ((play_x.min(play_y) as f32) * 0.056).round() as u32;
            let sub_size = ((font_size as f32) * 0.64).round() as u32;
            let mut out = String::new();
            out.push_str("[Script Info]\n");
            out.push_str(&format!("Title: {}\n", if title.trim().is_empty() { "LyricsRenderer Export" } else { title.trim() }));
            out.push_str("ScriptType: v4.00+\n");
            out.push_str("WrapStyle: 0\n");
            out.push_str("ScaledBorderAndShadow: yes\n");
            out.push_str(&format!("PlayResX: {play_x}\n"));
            out.push_str(&format!("PlayResY: {play_y}\n\n"));
            out.push_str("[V4+ Styles]\n");
            out.push_str("Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n");
            out.push_str(&format!(
                "Style: Default,{font_family},{font_size},&H00FFFFFF,&H88FFFFFF,&H00000000,&H64000000,-1,0,0,0,100,100,0,0,1,2,0,2,60,60,90,1\n"
            ));
            out.push_str(&format!(
                "Style: DuetRight,{font_family},{font_size},&H00FFFFFF,&H88FFFFFF,&H00000000,&H64000000,-1,0,0,0,100,100,0,0,1,2,0,3,60,60,90,1\n"
            ));
            out.push_str(&format!(
                "Style: Background,{font_family},{sub_size},&H00E8E8E8,&H99FFFFFF,&H00000000,&H64000000,-1,0,0,0,100,100,0,0,1,1.5,0,2,60,60,42,1\n"
            ));
            out.push_str(&format!(
                "Style: Translation,{font_family},{sub_size},&H00E0E0E0,&H99E0E0E0,&H00000000,&H64000000,0,0,0,0,100,100,0,0,1,1.5,0,2,60,60,42,1\n\n"
            ));
            out.push_str("[Events]\n");
            out.push_str("Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");

            for (idx, line) in lines.iter().enumerate() {
                let start_ms = (line.time_ms + offset_ms).max(0);
                let end_ms = (resolve_line_end(lines, idx) + offset_ms).max(start_ms + 100);
                let style = if line.alignment.as_deref() == Some("end") {
                    "DuetRight"
                } else {
                    "Default"
                };

                let karaoke_text = if !line.words.is_empty() {
                    let mut kt = String::new();
                    let mut cursor = start_ms;
                    for (wi, w) in line.words.iter().enumerate() {
                        let ws = (w.start_ms + offset_ms).max(cursor);
                        let we = (w.end_ms + offset_ms).max(ws + 40);
                        if ws > cursor + 20 {
                            let gap_cs = ((ws - cursor) / 10).max(1);
                            kt.push_str(&format!("{{\\k{gap_cs}}}"));
                        }
                        let dur_cs = ((we - ws) / 10).max(1);
                        let space = if wi + 1 < line.words.len() { " " } else { "" };
                        kt.push_str(&format!("{{\\kf{dur_cs}}}{}{space}", escape_ass(&w.text)));
                        cursor = we;
                    }
                    kt
                } else {
                    let dur_cs = ((end_ms - start_ms) / 10).max(1);
                    format!("{{\\kf{dur_cs}}}{}", escape_ass(&line.text))
                };

                out.push_str(&format!(
                    "Dialogue: 0,{},{},{style},,0,0,0,,{karaoke_text}\n",
                    fmt_ass_time(start_ms),
                    fmt_ass_time(end_ms)
                ));

                if let Some(bg) = &line.background {
                    let bs = (bg.time_ms + offset_ms).max(0);
                    let be = (bg.end_ms.unwrap_or(end_ms - offset_ms) + offset_ms).max(bs + 100);
                    out.push_str(&format!(
                        "Dialogue: 0,{},{},Background,,0,0,0,,{}\n",
                        fmt_ass_time(bs),
                        fmt_ass_time(be),
                        escape_ass(&bg.text)
                    ));
                }
                if let Some(tr) = line.translation.as_deref().filter(|s| !s.trim().is_empty()) {
                    out.push_str(&format!(
                        "Dialogue: 0,{},{},Translation,,0,0,0,,{}\n",
                        fmt_ass_time(start_ms),
                        fmt_ass_time(end_ms),
                        escape_ass(tr.trim())
                    ));
                }
            }
            out
        }
        "srt" => {
            let mut out = String::new();
            for (idx, line) in lines.iter().enumerate() {
                let start_ms = (line.time_ms + offset_ms).max(0);
                let end_ms = (resolve_line_end(lines, idx) + offset_ms).max(start_ms + 100);
                out.push_str(&format!("{}\n", idx + 1));
                out.push_str(&format!(
                    "{} --> {}\n",
                    fmt_srt_time(start_ms),
                    fmt_srt_time(end_ms)
                ));
                out.push_str(line.text.trim());
                out.push('\n');
                if let Some(tr) = line.translation.as_deref().filter(|s| !s.trim().is_empty()) {
                    out.push_str(tr.trim());
                    out.push('\n');
                }
                out.push('\n');
            }
            out
        }
        "lrc" => {
            let mut out = String::new();
            if !title.trim().is_empty() {
                out.push_str(&format!("[ti:{}]\n", title.trim()));
            }
            for line in lines {
                let start_ms = (line.time_ms + offset_ms).max(0);
                if !line.words.is_empty() {
                    let mut row = format!("[{}]", fmt_lrc_time(start_ms));
                    for (wi, w) in line.words.iter().enumerate() {
                        let ws = (w.start_ms + offset_ms).max(0);
                        let sep = if wi == 0 { "" } else { " " };
                        row.push_str(&format!("{sep}<{}>{}", fmt_lrc_time(ws), w.text));
                    }
                    out.push_str(&row);
                    out.push('\n');
                } else {
                    out.push_str(&format!("[{}]{}\n", fmt_lrc_time(start_ms), line.text.trim()));
                }
            }
            out
        }
        _ => return Err(format!("Неподдерживаемый формат субтитров: {format}")),
    };

    let dest = PathBuf::from(output_path);
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Не удалось создать папку: {e}"))?;
    }
    tokio::fs::write(&dest, content.as_bytes())
        .await
        .map_err(|e| format!("Не удалось записать файл субтитров: {e}"))?;
    Ok(dest.to_string_lossy().into_owned())
}
