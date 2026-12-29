use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSessionState {
    pub active: bool,
    pub source_app_id: String,
    pub is_spotify: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub is_playing: bool,
    pub position_ms: i64,
    pub raw_position_ms: i64,
    pub duration_ms: i64,
    pub sampled_at_unix_ms: i64,
    pub can_seek: bool,
    pub thumbnail_data_url: Option<String>,
}

impl Default for MediaSessionState {
    fn default() -> Self {
        Self {
            active: false,
            source_app_id: String::new(),
            is_spotify: false,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            is_playing: false,
            position_ms: 0,
            raw_position_ms: 0,
            duration_ms: 0,
            sampled_at_unix_ms: now_unix_ms(),
            can_seek: false,
            thumbnail_data_url: None,
        }
    }
}

fn now_unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(target_os = "windows")]
mod win_impl {
    use super::{now_unix_ms, MediaSessionState};
    use base64::Engine;
    use once_cell::sync::Lazy;
    use std::sync::Mutex;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession,
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    const WINRT_UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;

    static THUMB_CACHE: Lazy<Mutex<(String, Option<String>)>> =
        Lazy::new(|| Mutex::new((String::new(), None)));

    fn ensure_com() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
    }

    fn pick_best_session(
        mgr: &GlobalSystemMediaTransportControlsSessionManager,
    ) -> Option<GlobalSystemMediaTransportControlsSession> {
        if let Ok(sessions) = mgr.GetSessions() {
            let count = sessions.Size().unwrap_or(0);
            let mut spotify_any: Option<GlobalSystemMediaTransportControlsSession> = None;
            let mut playing_any: Option<GlobalSystemMediaTransportControlsSession> = None;

            for i in 0..count {
                let Ok(sess) = sessions.GetAt(i) else { continue };
                let app_id = sess
                    .SourceAppUserModelId()
                    .map(|s| s.to_string().to_ascii_lowercase())
                    .unwrap_or_default();
                let is_spotify = app_id.contains("spotify");
                let is_playing = sess
                    .GetPlaybackInfo()
                    .and_then(|p| p.PlaybackStatus())
                    .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                    .unwrap_or(false);

                if is_spotify && is_playing {
                    return Some(sess);
                }
                if is_spotify && spotify_any.is_none() {
                    spotify_any = Some(sess);
                } else if is_playing && playing_any.is_none() {
                    playing_any = Some(sess);
                }
            }

            if let Some(sp) = spotify_any {
                return Some(sp);
            }
            if let Some(pl) = playing_any {
                return Some(pl);
            }
        }
        mgr.GetCurrentSession().ok()
    }

    fn read_thumbnail_data_url(thumb_ref: &IRandomAccessStreamReference) -> Option<String> {
        let stream = thumb_ref.OpenReadAsync().ok()?.join().ok()?;
        let size = stream.Size().ok()? as usize;
        if size == 0 || size > 4 * 1024 * 1024 {
            return None;
        }
        let reader = DataReader::CreateDataReader(&stream).ok()?;
        let loaded = reader.LoadAsync(size as u32).ok()?.join().ok()? as usize;
        if loaded == 0 {
            return None;
        }
        let mut buf = vec![0u8; loaded];
        reader.ReadBytes(&mut buf).ok()?;
        let mime = if buf.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
            "image/png"
        } else if buf.starts_with(b"RIFF") {
            "image/webp"
        } else {
            "image/jpeg"
        };
        let b64 = base64::engine::general_purpose::STANDARD.encode(&buf);
        Some(format!("data:{mime};base64,{b64}"))
    }

    pub fn get_state_blocking() -> Result<MediaSessionState, String> {
        ensure_com();
        let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .map_err(|e| format!("SMTC RequestAsync error: {e}"))?
            .join()
            .map_err(|e| format!("SMTC manager join error: {e}"))?;

        let Some(sess) = pick_best_session(&mgr) else {
            return Ok(MediaSessionState::default());
        };

        let source_app_id = sess
            .SourceAppUserModelId()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let is_spotify = source_app_id.to_ascii_lowercase().contains("spotify");

        let playback = sess.GetPlaybackInfo().ok();
        let is_playing = playback
            .as_ref()
            .and_then(|p| p.PlaybackStatus().ok())
            .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
            .unwrap_or(false);
        let can_seek = playback
            .as_ref()
            .and_then(|p| p.Controls().ok())
            .and_then(|c| c.IsPlaybackPositionEnabled().ok())
            .unwrap_or(is_spotify);

        let props = sess
            .TryGetMediaPropertiesAsync()
            .ok()
            .and_then(|op| op.join().ok());
        let title = props
            .as_ref()
            .and_then(|p| p.Title().ok())
            .map(|s| s.to_string())
            .unwrap_or_default()
            .trim()
            .to_string();
        let artist = props
            .as_ref()
            .and_then(|p| p.Artist().ok())
            .map(|s| s.to_string())
            .unwrap_or_default()
            .trim()
            .to_string();
        let album = props
            .as_ref()
            .and_then(|p| p.AlbumTitle().ok())
            .map(|s| s.to_string())
            .unwrap_or_default()
            .trim()
            .to_string();

        if title.is_empty() && artist.is_empty() {
            return Ok(MediaSessionState::default());
        }

        let now_ms = now_unix_ms();
        let mut raw_position_ms = 0i64;
        let mut duration_ms = 0i64;
        let mut position_ms = 0i64;

        if let Ok(tl) = sess.GetTimelineProperties() {
            let start_ticks = tl.StartTime().map(|t| t.Duration).unwrap_or(0);
            let end_ticks = tl.EndTime().map(|t| t.Duration).unwrap_or(0);
            let pos_ticks = tl.Position().map(|t| t.Duration).unwrap_or(0);
            let last_upd_ticks = tl.LastUpdatedTime().map(|t| t.UniversalTime).unwrap_or(0);

            duration_ms = ((end_ticks - start_ticks).max(0)) / 10_000;
            raw_position_ms = ((pos_ticks - start_ticks).max(0)) / 10_000;

            let last_upd_unix_ms = if last_upd_ticks > WINRT_UNIX_EPOCH_TICKS {
                (last_upd_ticks - WINRT_UNIX_EPOCH_TICKS) / 10_000
            } else {
                0
            };

            if is_playing && last_upd_unix_ms > 0 && now_ms >= last_upd_unix_ms {
                let max_extrap = duration_ms.max(600_000);
                let elapsed = (now_ms - last_upd_unix_ms).clamp(0, max_extrap);
                position_ms = raw_position_ms + elapsed;
                if duration_ms > 0 {
                    position_ms = position_ms.min(duration_ms);
                }
            } else {
                position_ms = raw_position_ms;
            }
        }

        // Cache thumbnail per (app, title, artist) so 3Hz polling stays <1ms CPU!
        let thumb_key = format!("{source_app_id}|{title}|{artist}");
        let thumbnail_data_url = {
            let cached = THUMB_CACHE.lock().ok().and_then(|g| {
                if g.0 == thumb_key {
                    Some(g.1.clone())
                } else {
                    None
                }
            });
            if let Some(hit) = cached {
                hit
            } else {
                let fresh = props
                    .as_ref()
                    .and_then(|p| p.Thumbnail().ok())
                    .and_then(|t| read_thumbnail_data_url(&t));
                if let Ok(mut g) = THUMB_CACHE.lock() {
                    *g = (thumb_key, fresh.clone());
                }
                fresh
            }
        };

        Ok(MediaSessionState {
            active: true,
            source_app_id,
            is_spotify,
            title,
            artist,
            album,
            is_playing,
            position_ms,
            raw_position_ms,
            duration_ms,
            sampled_at_unix_ms: now_ms,
            can_seek,
            thumbnail_data_url,
        })
    }

    pub fn seek_blocking(position_ms: i64) -> Result<bool, String> {
        ensure_com();
        let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .map_err(|e| format!("SMTC RequestAsync error: {e}"))?
            .join()
            .map_err(|e| format!("SMTC manager join error: {e}"))?;
        let Some(sess) = pick_best_session(&mgr) else {
            return Err("Активный медиаплеер не найден".to_string());
        };
        let start_ticks = sess
            .GetTimelineProperties()
            .ok()
            .and_then(|tl| tl.StartTime().ok())
            .map(|t| t.Duration)
            .unwrap_or(0);
        let target_ticks = start_ticks + position_ms.max(0) * 10_000;
        let ok = sess
            .TryChangePlaybackPositionAsync(target_ticks)
            .map_err(|e| format!("SMTC seek error: {e}"))?
            .join()
            .map_err(|e| format!("SMTC seek join error: {e}"))?;
        Ok(ok)
    }

    pub fn toggle_play_pause_blocking() -> Result<bool, String> {
        ensure_com();
        let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .map_err(|e| format!("SMTC RequestAsync error: {e}"))?
            .join()
            .map_err(|e| format!("SMTC manager join error: {e}"))?;
        let Some(sess) = pick_best_session(&mgr) else {
            return Err("Активный медиаплеер не найден".to_string());
        };
        let ok = sess
            .TryTogglePlayPauseAsync()
            .map_err(|e| format!("SMTC play/pause error: {e}"))?
            .join()
            .map_err(|e| format!("SMTC play/pause join error: {e}"))?;
        Ok(ok)
    }

    pub fn skip_next_blocking() -> Result<bool, String> {
        ensure_com();
        let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .map_err(|e| format!("SMTC RequestAsync error: {e}"))?
            .join()
            .map_err(|e| format!("SMTC manager join error: {e}"))?;
        let Some(sess) = pick_best_session(&mgr) else {
            return Err("Активный медиаплеер не найден".to_string());
        };
        let ok = sess
            .TrySkipNextAsync()
            .map_err(|e| format!("SMTC next error: {e}"))?
            .join()
            .map_err(|e| format!("SMTC next join error: {e}"))?;
        Ok(ok)
    }

    pub fn skip_prev_blocking() -> Result<bool, String> {
        ensure_com();
        let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .map_err(|e| format!("SMTC RequestAsync error: {e}"))?
            .join()
            .map_err(|e| format!("SMTC manager join error: {e}"))?;
        let Some(sess) = pick_best_session(&mgr) else {
            return Err("Активный медиаплеер не найден".to_string());
        };
        let ok = sess
            .TrySkipPreviousAsync()
            .map_err(|e| format!("SMTC prev error: {e}"))?
            .join()
            .map_err(|e| format!("SMTC prev join error: {e}"))?;
        Ok(ok)
    }
}

pub async fn get_media_session_state() -> Result<MediaSessionState, String> {
    #[cfg(target_os = "windows")]
    {
        tokio::task::spawn_blocking(win_impl::get_state_blocking)
            .await
            .map_err(|e| format!("SMTC thread error: {e}"))?
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(MediaSessionState::default())
    }
}

pub async fn seek_media_session(position_ms: i64) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        tokio::task::spawn_blocking(move || win_impl::seek_blocking(position_ms))
            .await
            .map_err(|e| format!("SMTC thread error: {e}"))?
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = position_ms;
        Ok(false)
    }
}

pub async fn toggle_media_play_pause() -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        tokio::task::spawn_blocking(win_impl::toggle_play_pause_blocking)
            .await
            .map_err(|e| format!("SMTC thread error: {e}"))?
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(false)
    }
}

pub async fn skip_media_next() -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        tokio::task::spawn_blocking(win_impl::skip_next_blocking)
            .await
            .map_err(|e| format!("SMTC thread error: {e}"))?
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(false)
    }
}

pub async fn skip_media_prev() -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        tokio::task::spawn_blocking(win_impl::skip_prev_blocking)
            .await
            .map_err(|e| format!("SMTC thread error: {e}"))?
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore]
    async fn live_inspect_smtc_session() {
        let st = get_media_session_state().await.expect("SMTC query failed");
        println!(
            "SMTC => active={} app={} spotify={} playing={} title={:?} artist={:?} pos={}ms dur={}ms can_seek={} has_thumb={}",
            st.active,
            st.source_app_id,
            st.is_spotify,
            st.is_playing,
            st.title,
            st.artist,
            st.position_ms,
            st.duration_ms,
            st.can_seek,
            st.thumbnail_data_url.is_some()
        );
    }
}
