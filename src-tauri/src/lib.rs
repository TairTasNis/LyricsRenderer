mod ilve;
pub mod fonts;
pub mod link_resolver;
pub mod lyrics;
pub mod media_io;
pub mod renderer;
pub mod smtc;
pub mod storage;
pub mod translate;
pub mod translit;
pub mod ytmusic;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

use fonts::{
    delete_custom_font as delete_custom_font_impl,
    import_custom_font as import_custom_font_impl,
    list_custom_fonts as list_custom_fonts_impl,
    CustomFontInfo,
};

use link_resolver::{resolve_track_link as resolve_track_link_impl, ResolvedTrackLink};
use lyrics::repository::search_all_lyrics;
use lyrics::types::{LyricLine, ProviderResult, SearchLyricsResponse};
use media_io::{
    export_subtitles as export_subtitles_impl, import_lyrics_file as import_lyrics_file_impl,
    load_local_audio as load_local_audio_impl, load_local_background as load_local_background_impl,
    load_local_cover as load_local_cover_impl, LocalMediaInfo,
};
use renderer::{render_video_blocking, AnimationConfig};
use smtc::{
    get_media_session_state, seek_media_session, skip_media_next, skip_media_prev,
    toggle_media_play_pause, MediaSessionState,
};
use storage::{
    delete_history_entry as delete_history_entry_impl, delete_preset as delete_preset_impl,
    list_history as list_history_impl, list_presets as list_presets_impl,
    save_preset as save_preset_impl, upsert_history_entry as upsert_history_entry_impl,
    StylePreset, TrackHistoryEntry,
};
use translate::translate_lyrics_lines;
use ytmusic::{
    load_youtube_music_audio_with_hints, search_audio_candidates, AudioSearchCandidate,
    AudioTrackInfo, LocalMediaServer,
};

pub struct AppState {
    pub media_server: LocalMediaServer,
    pub cancel_render: Arc<AtomicBool>,
}

#[tauri::command]
async fn search_lyrics(
    query: String,
    title: Option<String>,
    artist: Option<String>,
    duration: Option<String>,
) -> Result<SearchLyricsResponse, String> {
    if query.trim().is_empty()
        && title.as_deref().unwrap_or("").trim().is_empty()
        && artist.as_deref().unwrap_or("").trim().is_empty()
    {
        return Err("Введите название песни, автора или длительность".to_string());
    }
    Ok(search_all_lyrics(
        &query,
        title.as_deref(),
        artist.as_deref(),
        duration.as_deref(),
    )
    .await)
}

#[tauri::command]
async fn list_custom_fonts(state: State<'_, AppState>) -> Result<Vec<CustomFontInfo>, String> {
    Ok(list_custom_fonts_impl(&state.media_server).await)
}

#[tauri::command]
async fn import_custom_font(
    state: State<'_, AppState>,
    source_path: String,
) -> Result<CustomFontInfo, String> {
    import_custom_font_impl(&state.media_server, &source_path).await
}

#[tauri::command]
async fn delete_custom_font(file_name: String) -> Result<(), String> {
    delete_custom_font_impl(&file_name).await
}

#[tauri::command]
async fn resolve_track_link(url: String) -> Result<ResolvedTrackLink, String> {
    resolve_track_link_impl(&url).await
}

#[tauri::command]
async fn search_yt_tracks(
    query: String,
    source: Option<String>,
) -> Result<Vec<AudioSearchCandidate>, String> {
    let src = source.as_deref().unwrap_or("youtube_music");
    Ok(search_audio_candidates(&query, src).await)
}

#[tauri::command]
async fn load_yt_audio(
    state: State<'_, AppState>,
    title: String,
    artist: String,
    duration_sec: Option<i64>,
    preferred_video_id: Option<String>,
    preferred_cover_url: Option<String>,
) -> Result<AudioTrackInfo, String> {
    load_youtube_music_audio_with_hints(
        &state.media_server,
        &title,
        &artist,
        duration_sec,
        preferred_video_id.as_deref(),
        preferred_cover_url.as_deref(),
    )
    .await
}

#[tauri::command]
async fn get_default_output_path(
    title: String,
    artist: String,
    transparent: Option<bool>,
) -> Result<String, String> {
    let dir = dirs::video_dir()
        .or_else(dirs::desktop_dir)
        .unwrap_or_else(std::env::temp_dir);
    let safe = |s: &str| -> String {
        s.chars()
            .map(|c| {
                if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect::<String>()
            .trim()
            .to_string()
    };
    let ext = if transparent.unwrap_or(false) { "mov" } else { "mp4" };
    let suffix = if transparent.unwrap_or(false) { "(lyrics alpha)" } else { "(lyrics)" };
    let name = match (safe(&artist).is_empty(), safe(&title).is_empty()) {
        (false, false) => format!("{} - {} {suffix}.{ext}", safe(&artist), safe(&title)),
        (true, false) => format!("{} {suffix}.{ext}", safe(&title)),
        _ => format!("lyrics_video.{ext}"),
    };
    let full: PathBuf = dir.join(name);
    Ok(full.to_string_lossy().into_owned())
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
async fn render_lyrics_video(
    app: AppHandle,
    state: State<'_, AppState>,
    lines: Vec<LyricLine>,
    config: AnimationConfig,
    audio_path: Option<String>,
    cover_path: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    duration_sec: Option<i64>,
    preferred_video_id: Option<String>,
    preferred_cover_url: Option<String>,
    output_path: String,
) -> Result<String, String> {
    state.cancel_render.store(false, Ordering::Relaxed);

    let t_str = title.unwrap_or_default();
    let a_str = artist.unwrap_or_default();

    let mut final_audio_path =
        audio_path.filter(|p| !p.trim().is_empty() && std::path::Path::new(p).exists());
    let mut final_cover_path =
        cover_path.filter(|p| !p.trim().is_empty() && std::path::Path::new(p).exists());

    if (config.include_audio && final_audio_path.is_none())
        || (config.show_cover && final_cover_path.is_none())
    {
        if !t_str.trim().is_empty()
            || !a_str.trim().is_empty()
            || preferred_video_id.as_deref().is_some_and(|v| !v.trim().is_empty())
        {
            let _ = app.emit(
                "render-progress",
                renderer::RenderProgressEvent {
                    frame: 0,
                    total_frames: 1,
                    percent: 0.0,
                    fps: 0.0,
                    status: "rendering".to_string(),
                    output_path: output_path.clone(),
                    message: Some("Загрузка аудио и обложки из YouTube Music...".to_string()),
                },
            );
            let track = load_youtube_music_audio_with_hints(
                &state.media_server,
                &t_str,
                &a_str,
                duration_sec,
                preferred_video_id.as_deref(),
                preferred_cover_url.as_deref(),
            )
            .await?;
            if final_audio_path.is_none() {
                final_audio_path = Some(track.file_path);
            }
            if final_cover_path.is_none() {
                final_cover_path = track.cover_path;
            }
        }
    }

    if ytmusic::find_existing_tool_bin("ffmpeg").is_none() {
        let _ = app.emit(
            "render-progress",
            renderer::RenderProgressEvent {
                frame: 0,
                total_frames: 1,
                percent: 0.0,
                fps: 0.0,
                status: "rendering".to_string(),
                output_path: output_path.clone(),
                message: Some("Первичная загрузка встроенного FFmpeg...".to_string()),
            },
        );
        let _ = ytmusic::ensure_ffmpeg_bin().await;
    }

    let cancel_flag = state.cancel_render.clone();
    tokio::task::spawn_blocking(move || {
        render_video_blocking(
            |ev| {
                let _ = app.emit("render-progress", ev);
            },
            &lines,
            &config,
            final_audio_path.as_deref(),
            final_cover_path.as_deref(),
            &t_str,
            &a_str,
            &output_path,
            cancel_flag,
        )
    })
    .await
    .map_err(|e| format!("Ошибка потока рендера: {e}"))?
}

#[tauri::command]
fn cancel_render(state: State<'_, AppState>) {
    state.cancel_render.store(true, Ordering::Relaxed);
}

#[tauri::command]
async fn load_local_audio(
    state: State<'_, AppState>,
    source_path: String,
) -> Result<AudioTrackInfo, String> {
    load_local_audio_impl(&state.media_server, &source_path).await
}

#[tauri::command]
async fn load_local_cover(
    state: State<'_, AppState>,
    source_path: String,
) -> Result<LocalMediaInfo, String> {
    load_local_cover_impl(&state.media_server, &source_path).await
}

#[tauri::command]
async fn load_local_background(
    state: State<'_, AppState>,
    source_path: String,
) -> Result<LocalMediaInfo, String> {
    load_local_background_impl(&state.media_server, &source_path).await
}

#[tauri::command]
async fn import_lyrics_file(source_path: String) -> Result<ProviderResult, String> {
    import_lyrics_file_impl(&source_path).await
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
async fn export_subtitles(
    lines: Vec<LyricLine>,
    format: String,
    output_path: String,
    offset_ms: Option<i64>,
    width: Option<u32>,
    height: Option<u32>,
    title: Option<String>,
    font_family: Option<String>,
) -> Result<String, String> {
    export_subtitles_impl(
        &lines,
        &format,
        &output_path,
        offset_ms.unwrap_or(0),
        width.unwrap_or(1920),
        height.unwrap_or(1080),
        title.as_deref().unwrap_or(""),
        font_family.as_deref().unwrap_or("Manrope"),
    )
    .await
}

#[tauri::command]
async fn translate_lyrics(lines: Vec<String>, target_lang: String) -> Result<Vec<String>, String> {
    translate_lyrics_lines(lines, &target_lang).await
}

#[tauri::command]
async fn list_presets() -> Result<Vec<StylePreset>, String> {
    Ok(list_presets_impl().await)
}

#[tauri::command]
async fn save_preset(
    name: String,
    config: serde_json::Value,
    id: Option<String>,
) -> Result<StylePreset, String> {
    save_preset_impl(name, config, id).await
}

#[tauri::command]
async fn delete_preset(id: String) -> Result<(), String> {
    delete_preset_impl(&id).await
}

#[tauri::command]
async fn list_history() -> Result<Vec<TrackHistoryEntry>, String> {
    Ok(list_history_impl().await)
}

#[tauri::command]
async fn upsert_history_entry(entry: TrackHistoryEntry) -> Result<Vec<TrackHistoryEntry>, String> {
    upsert_history_entry_impl(entry).await
}

#[tauri::command]
async fn delete_history_entry(id: String) -> Result<Vec<TrackHistoryEntry>, String> {
    delete_history_entry_impl(&id).await
}

#[tauri::command]
async fn smtc_get_state() -> Result<MediaSessionState, String> {
    get_media_session_state().await
}

#[tauri::command]
async fn smtc_seek(position_ms: i64) -> Result<bool, String> {
    seek_media_session(position_ms).await
}

#[tauri::command]
async fn smtc_toggle_play_pause() -> Result<bool, String> {
    toggle_media_play_pause().await
}

#[tauri::command]
async fn smtc_next() -> Result<bool, String> {
    skip_media_next().await
}

#[tauri::command]
async fn smtc_prev() -> Result<bool, String> {
    skip_media_prev().await
}

#[tauri::command]
async fn open_live_lyrics_window(app: AppHandle) -> Result<(), String> {
    if let Some(existing) = app.get_webview_window("live-lyrics") {
        let _ = existing.unminimize();
        let _ = existing.show();
        let _ = existing.set_focus();
        return Ok(());
    }

    WebviewWindowBuilder::new(
        &app,
        "live-lyrics",
        WebviewUrl::App("index.html?window=live".into()),
    )
    .title("Lyrics Live")
    .inner_size(940.0, 580.0)
    .min_inner_size(380.0, 280.0)
    .resizable(true)
    .decorations(true)
    .center()
    .build()
    .map_err(|e| format!("Не удалось открыть Live-окно: {e}"))?;

    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(all(windows, ilve_locked))]
    ilve::authorize("lyrics");
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let media_server = tauri::async_runtime::block_on(LocalMediaServer::start())
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
            app.manage(AppState {
                media_server,
                cancel_render: Arc::new(AtomicBool::new(false)),
            });
            tauri::async_runtime::spawn(async {
                if ytmusic::find_existing_tool_bin("yt-dlp").is_none() {
                    let _ = ytmusic::ensure_ytdlp_bin().await;
                }
                if ytmusic::find_existing_tool_bin("ffmpeg").is_none() {
                    let _ = ytmusic::ensure_ffmpeg_bin().await;
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ilve::ilve_update,
            ilve::ilve_show,
            search_lyrics,
            resolve_track_link,
            search_yt_tracks,
            load_yt_audio,
            list_custom_fonts,
            import_custom_font,
            delete_custom_font,
            get_default_output_path,
            render_lyrics_video,
            cancel_render,
            load_local_audio,
            load_local_cover,
            load_local_background,
            import_lyrics_file,
            export_subtitles,
            translate_lyrics,
            list_presets,
            save_preset,
            delete_preset,
            list_history,
            upsert_history_entry,
            delete_history_entry,
            smtc_get_state,
            smtc_seek,
            smtc_toggle_play_pause,
            smtc_next,
            smtc_prev,
            open_live_lyrics_window,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
