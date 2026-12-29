use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StylePreset {
    pub id: String,
    pub name: String,
    pub config: Value,
    pub created_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackHistoryEntry {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub duration_sec: Option<i64>,
    pub cover_url: Option<String>,
    pub preferred_video_id: Option<String>,
    pub source_name: String,
    pub sync_type: String,
    pub updated_at_ms: u64,
    pub source_snapshot: Value,
    pub config_snapshot: Option<Value>,
}

fn app_data_dir() -> PathBuf {
    let base = dirs::data_local_dir()
        .or_else(dirs::cache_dir)
        .unwrap_or_else(std::env::temp_dir);
    base.join("LyricsViewer")
}

fn presets_path() -> PathBuf {
    app_data_dir().join("presets.json")
}

fn history_path() -> PathBuf {
    app_data_dir().join("history.json")
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub async fn list_presets() -> Vec<StylePreset> {
    let Ok(bytes) = tokio::fs::read(presets_path()).await else {
        return Vec::new();
    };
    serde_json::from_slice::<Vec<StylePreset>>(&bytes).unwrap_or_default()
}

pub async fn save_preset(name: String, config: Value, id: Option<String>) -> Result<StylePreset, String> {
    let trimmed = name.trim().to_string();
    if trimmed.is_empty() {
        return Err("Введите название пресета".to_string());
    }
    let mut presets = list_presets().await;
    let ts = now_ms();
    let entry_id = id.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| format!("user_{ts}"));

    let item = StylePreset {
        id: entry_id.clone(),
        name: trimmed,
        config,
        created_at_ms: ts,
    };

    if let Some(existing) = presets.iter_mut().find(|p| p.id == entry_id || p.name.eq_ignore_ascii_case(&item.name)) {
        *existing = item.clone();
    } else {
        presets.push(item.clone());
    }

    let dir = app_data_dir();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("Не удалось создать папку данных: {e}"))?;
    let json = serde_json::to_vec_pretty(&presets).map_err(|e| format!("Ошибка JSON: {e}"))?;
    tokio::fs::write(presets_path(), json)
        .await
        .map_err(|e| format!("Не удалось сохранить пресеты: {e}"))?;

    Ok(item)
}

pub async fn delete_preset(id: &str) -> Result<(), String> {
    let mut presets = list_presets().await;
    presets.retain(|p| p.id != id);
    let dir = app_data_dir();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("Не удалось создать папку данных: {e}"))?;
    let json = serde_json::to_vec_pretty(&presets).map_err(|e| format!("Ошибка JSON: {e}"))?;
    tokio::fs::write(presets_path(), json)
        .await
        .map_err(|e| format!("Не удалось обновить пресеты: {e}"))?;
    Ok(())
}

pub async fn list_history() -> Vec<TrackHistoryEntry> {
    let Ok(bytes) = tokio::fs::read(history_path()).await else {
        return Vec::new();
    };
    let mut items = serde_json::from_slice::<Vec<TrackHistoryEntry>>(&bytes).unwrap_or_default();
    items.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms));
    items
}

pub async fn upsert_history_entry(mut entry: TrackHistoryEntry) -> Result<Vec<TrackHistoryEntry>, String> {
    let mut items = list_history().await;
    entry.updated_at_ms = now_ms();
    if entry.id.trim().is_empty() {
        entry.id = format!(
            "{}|{}",
            entry.title.trim().to_lowercase(),
            entry.artist.trim().to_lowercase()
        );
    }

    items.retain(|it| {
        it.id != entry.id
            && !(it.title.eq_ignore_ascii_case(&entry.title)
                && it.artist.eq_ignore_ascii_case(&entry.artist))
    });
    items.insert(0, entry);
    items.truncate(16);

    let dir = app_data_dir();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("Не удалось создать папку данных: {e}"))?;
    let json = serde_json::to_vec_pretty(&items).map_err(|e| format!("Ошибка JSON: {e}"))?;
    tokio::fs::write(history_path(), json)
        .await
        .map_err(|e| format!("Не удалось сохранить историю: {e}"))?;
    Ok(items)
}

pub async fn delete_history_entry(id: &str) -> Result<Vec<TrackHistoryEntry>, String> {
    let mut items = list_history().await;
    items.retain(|it| it.id != id);
    let dir = app_data_dir();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("Не удалось создать папку данных: {e}"))?;
    let json = serde_json::to_vec_pretty(&items).map_err(|e| format!("Ошибка JSON: {e}"))?;
    tokio::fs::write(history_path(), json)
        .await
        .map_err(|e| format!("Не удалось обновить историю: {e}"))?;
    Ok(items)
}
