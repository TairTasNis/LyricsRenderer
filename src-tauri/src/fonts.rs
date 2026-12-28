use std::path::{Path, PathBuf};

use ab_glyph::FontArc;
use serde::{Deserialize, Serialize};

use crate::ytmusic::LocalMediaServer;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomFontInfo {
    pub name: String,
    pub file_name: String,
    pub file_path: String,
    pub font_url: String,
}

pub fn custom_fonts_dir() -> PathBuf {
    let base = dirs::data_local_dir()
        .or_else(dirs::cache_dir)
        .unwrap_or_else(std::env::temp_dir);
    base.join("LyricsViewer").join("fonts")
}

pub fn display_name_from_filename(file_name: &str) -> String {
    let stem = Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(file_name);
    let cleaned = stem
        .replace(['_', '-'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if cleaned.is_empty() {
        stem.to_string()
    } else {
        cleaned
    }
}

fn is_supported_font_ext(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()).as_deref(),
        Some("ttf" | "otf")
    )
}

pub fn find_custom_font_path(family: &str) -> Option<PathBuf> {
    let target = family.trim();
    if target.is_empty() {
        return None;
    }
    let dir = custom_fonts_dir();
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || !is_supported_font_ext(&path) {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let disp = display_name_from_filename(fname);
        if disp.eq_ignore_ascii_case(target) || fname.eq_ignore_ascii_case(target) {
            return Some(path);
        }
    }
    None
}

pub async fn list_custom_fonts(media_server: &LocalMediaServer) -> Vec<CustomFontInfo> {
    let dir = custom_fonts_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || !is_supported_font_ext(&path) {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|s| s.to_str()).map(str::to_string) else {
            continue;
        };
        let name = display_name_from_filename(&file_name);
        let font_url = media_server.register_font(&file_name, path.clone()).await;
        items.push(CustomFontInfo {
            name,
            file_name,
            file_path: path.to_string_lossy().into_owned(),
            font_url,
        });
    }
    items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    items
}

pub async fn import_custom_font(
    media_server: &LocalMediaServer,
    source_path: &str,
) -> Result<CustomFontInfo, String> {
    let src = PathBuf::from(source_path.trim());
    if !src.is_file() {
        return Err("Файл шрифта не найден".to_string());
    }
    if !is_supported_font_ext(&src) {
        return Err("Поддерживаются только шрифты .ttf и .otf".to_string());
    }
    let bytes = tokio::fs::read(&src)
        .await
        .map_err(|e| format!("Не удалось прочитать файл шрифта: {e}"))?;
    if bytes.len() > 40 * 1024 * 1024 {
        return Err("Файл шрифта слишком большой (> 40 МБ)".to_string());
    }
    // Validate font binary with ab_glyph so Rust renderer is guaranteed to render it!
    FontArc::try_from_vec(bytes.clone())
        .map_err(|_| "Файл не является корректным шрифтом TTF/OTF".to_string())?;

    let raw_name = src
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "Некорректное имя файла шрифта".to_string())?;
    let safe_name: String = raw_name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();

    let dir = custom_fonts_dir();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("Не удалось создать папку шрифтов: {e}"))?;

    let dest = dir.join(&safe_name);
    tokio::fs::write(&dest, &bytes)
        .await
        .map_err(|e| format!("Не удалось сохранить шрифт: {e}"))?;

    let font_url = media_server.register_font(&safe_name, dest.clone()).await;
    Ok(CustomFontInfo {
        name: display_name_from_filename(&safe_name),
        file_name: safe_name,
        file_path: dest.to_string_lossy().into_owned(),
        font_url,
    })
}

pub async fn delete_custom_font(file_name: &str) -> Result<(), String> {
    if file_name.contains(['/', '\\']) || file_name.contains("..") {
        return Err("Некорректное имя файла шрифта".to_string());
    }
    let path = custom_fonts_dir().join(file_name);
    if path.exists() {
        tokio::fs::remove_file(&path)
            .await
            .map_err(|e| format!("Не удалось удалить шрифт: {e}"))?;
    }
    Ok(())
}
