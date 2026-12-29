use std::time::Duration;

use once_cell::sync::Lazy;
use regex::Regex;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::process::Command;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

static LINK_CLIENT: Lazy<Client> = Lazy::new(|| {
    Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::limited(6))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build()
        .expect("Failed to create link resolver HTTP client")
});

static NEXT_DATA_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?s)<script\s+id="__NEXT_DATA__"[^>]*>(.*?)</script>"#).unwrap());
static THUMB_SIZE_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"=w\d+-h\d+[^&]*$").unwrap());
static YT_SUFFIX_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\s*(?:[\(\[](?:official\s*(?:music\s*)?(?:video|audio|lyric(?:s)?\s*video|visualizer|mv)|lyric(?:s)?(?:\s*video)?|audio|hd|4k|hq|mv|prod\.?[^)\]]*|премьера\s*(?:клипа|трека)|клип|лирик\s*видео)[\)\]]|\|\s*official\s*(?:music\s*)?video.*$)").unwrap()
});
static TOPIC_SUFFIX_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)\s*-\s*topic$").unwrap());
static DASH_SPLIT_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+[-–—]\s+").unwrap());

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedTrackLink {
    pub provider: String, // "spotify" | "youtube_music" | "youtube"
    pub title: String,
    pub artist: String,
    pub duration_sec: Option<i64>,
    pub cover_url: Option<String>,
    pub youtube_video_id: Option<String>,
    pub source_url: String,
}

fn valid_spotify_id(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn valid_youtube_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn extract_spotify_track_id(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if let Some(rest) = trimmed.strip_prefix("spotify:track:") {
        let id = rest.split(['?', '&', '/']).next().unwrap_or("");
        if valid_spotify_id(id) {
            return Some(id.to_string());
        }
    }
    let url = Url::parse(trimmed).ok()?;
    let host = url.host_str()?.to_lowercase();
    if host != "open.spotify.com" && host != "play.spotify.com" {
        return None;
    }
    let mut parts: Vec<&str> = url
        .path_segments()?
        .filter(|s| !s.is_empty())
        .collect();
    if parts.first().is_some_and(|p| p.starts_with("intl-")) {
        parts.remove(0);
    }
    if parts.first().copied() == Some("embed") {
        parts.remove(0);
    }
    if parts.len() >= 2 && parts[0] == "track" && valid_spotify_id(parts[1]) {
        return Some(parts[1].to_string());
    }
    None
}

fn is_spotify_short_link(input: &str) -> bool {
    let Ok(url) = Url::parse(input.trim()) else { return false };
    let Some(host) = url.host_str() else { return false };
    let h = host.to_lowercase();
    h == "spotify.link" || h == "spoti.fi" || h == "spotify.app.link"
}

pub fn extract_youtube_video_id(input: &str) -> Option<(String, bool)> {
    let url = Url::parse(input.trim()).ok()?;
    let host = url.host_str()?.to_lowercase();
    let is_music = host == "music.youtube.com";
    let is_yt = is_music
        || host == "youtube.com"
        || host == "www.youtube.com"
        || host == "m.youtube.com"
        || host == "youtu.be"
        || host == "www.youtu.be";
    if !is_yt {
        return None;
    }

    if host.ends_with("youtu.be") {
        let id = url.path_segments()?.find(|s| !s.is_empty())?;
        return valid_youtube_id(id).then(|| (id.to_string(), false));
    }

    // Standard watch?v=<id>
    for (k, v) in url.query_pairs() {
        if k == "v" && valid_youtube_id(&v) {
            return Some((v.into_owned(), is_music));
        }
    }

    // /shorts/<id>, /embed/<id>, /live/<id>
    let segs: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    if segs.len() >= 2 && matches!(segs[0], "shorts" | "embed" | "live" | "v") && valid_youtube_id(segs[1]) {
        return Some((segs[1].to_string(), is_music));
    }
    None
}

fn best_spotify_image(val: &Value) -> Option<String> {
    val.as_array()?
        .iter()
        .filter_map(|item| {
            let url = item.get("url")?.as_str()?;
            let width = item
                .get("maxWidth")
                .or_else(|| item.get("width"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            Some((width, url.to_string()))
        })
        .max_by_key(|(w, _)| *w)
        .map(|(_, u)| u)
}

fn as_i64(val: &Value) -> Option<i64> {
    val.as_i64()
        .or_else(|| val.as_u64().and_then(|v| i64::try_from(v).ok()))
        .or_else(|| val.as_f64().map(|v| v.round() as i64))
        .or_else(|| val.as_str().and_then(|s| s.parse::<i64>().ok()))
}

async fn resolve_spotify_track_by_id(id: &str) -> Result<ResolvedTrackLink, String> {
    let embed_url = format!("https://open.spotify.com/embed/track/{id}");
    let html = LINK_CLIENT
        .get(&embed_url)
        .send()
        .await
        .map_err(|_| "Не удалось подключиться к Spotify".to_string())?
        .error_for_status()
        .map_err(|_| "Трек Spotify недоступен. Проверьте ссылку.".to_string())?
        .text()
        .await
        .map_err(|_| "Не удалось прочитать страницу Spotify".to_string())?;

    let json_raw = NEXT_DATA_RE
        .captures(&html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str())
        .ok_or_else(|| "Не удалось извлечь данные трека из Spotify".to_string())?;

    let data: Value = serde_json::from_str(json_raw)
        .map_err(|_| "Spotify вернул некорректные данные".to_string())?;

    let entity = data
        .pointer("/props/pageProps/state/data/entity")
        .ok_or_else(|| "Трек не найден в ответе Spotify".to_string())?;

    let title = entity
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Не удалось определить название трека Spotify".to_string())?
        .to_string();

    let artist = entity
        .get("artists")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|a| a.get("name").and_then(Value::as_str).map(str::trim))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();

    let duration_sec = entity
        .get("duration")
        .and_then(as_i64)
        .filter(|&ms| ms > 0)
        .map(|ms| (ms + 500) / 1000);

    let cover_url = entity
        .pointer("/visualIdentity/image")
        .and_then(best_spotify_image)
        .or_else(|| entity.pointer("/coverArt/sources").and_then(best_spotify_image));

    Ok(ResolvedTrackLink {
        provider: "spotify".to_string(),
        title,
        artist,
        duration_sec,
        cover_url,
        youtube_video_id: None,
        source_url: format!("https://open.spotify.com/track/{id}"),
    })
}

fn clean_youtube_title_and_artist(raw_title: &str, raw_author: &str, is_official_atv: bool) -> (String, String) {
    let clean_author = TOPIC_SUFFIX_RE.replace(raw_author.trim(), "").trim().to_string();
    let mut cleaned = raw_title.trim().to_string();
    for _ in 0..3 {
        let next = YT_SUFFIX_RE.replace_all(&cleaned, "").trim().to_string();
        if next == cleaned {
            break;
        }
        cleaned = next;
    }

    if is_official_atv || raw_author.to_lowercase().ends_with("- topic") {
        return (cleaned, clean_author);
    }

    if let Some(m) = DASH_SPLIT_RE.find(&cleaned) {
        let left = cleaned[..m.start()].trim();
        let right = cleaned[m.end()..].trim();
        if !left.is_empty() && !right.is_empty() {
            return (right.to_string(), left.to_string());
        }
    }

    (cleaned, clean_author)
}

async fn resolve_youtube_innertube(video_id: &str, is_music: bool) -> Option<ResolvedTrackLink> {
    let payload = json!({
        "videoId": video_id,
        "context": {
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": "1.20241201.01.00",
                "hl": "en",
                "gl": "US"
            }
        }
    });

    let resp = LINK_CLIENT
        .post("https://music.youtube.com/youtubei/v1/player?prettyPrint=false")
        .header("Origin", "https://music.youtube.com")
        .header("Referer", "https://music.youtube.com/")
        .json(&payload)
        .send()
        .await
        .ok()?;

    if !resp.status().is_success() {
        return None;
    }

    let val: Value = resp.json().await.ok()?;
    let details = val.get("videoDetails")?;
    let raw_title = details.get("title")?.as_str()?.trim();
    if raw_title.is_empty() {
        return None;
    }
    let raw_author = details.get("author").and_then(Value::as_str).unwrap_or("");
    let duration_sec = details
        .get("lengthSeconds")
        .and_then(as_i64)
        .filter(|&d| d > 0);
    let is_atv = details
        .get("musicVideoType")
        .and_then(Value::as_str)
        .is_some_and(|t| t == "MUSIC_VIDEO_TYPE_ATV");

    let (title, artist) = clean_youtube_title_and_artist(raw_title, raw_author, is_atv);

    let cover_url = details
        .pointer("/thumbnail/thumbnails")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .filter_map(|t| {
                    let u = t.get("url")?.as_str()?;
                    let w = t.get("width").and_then(Value::as_u64).unwrap_or(0);
                    Some((w, u.to_string()))
                })
                .max_by_key(|(w, _)| *w)
        })
        .map(|(_, u)| {
            if u.contains("lh3.googleusercontent.com") {
                THUMB_SIZE_RE.replace(&u, "=w1000-h1000-l90-rj").into_owned()
            } else {
                u
            }
        });

    let provider = if is_music || is_atv {
        "youtube_music"
    } else {
        "youtube"
    };

    let source_url = if provider == "youtube_music" {
        format!("https://music.youtube.com/watch?v={video_id}")
    } else {
        format!("https://www.youtube.com/watch?v={video_id}")
    };

    Some(ResolvedTrackLink {
        provider: provider.to_string(),
        title,
        artist,
        duration_sec,
        cover_url,
        youtube_video_id: Some(video_id.to_string()),
        source_url,
    })
}

async fn resolve_youtube_ytdlp(video_id: &str, is_music: bool) -> Result<ResolvedTrackLink, String> {
    let url = if is_music {
        format!("https://music.youtube.com/watch?v={video_id}")
    } else {
        format!("https://www.youtube.com/watch?v={video_id}")
    };

    let mut cmd = Command::new("yt-dlp");
    cmd.stdin(std::process::Stdio::null());
    cmd.kill_on_drop(true);
    cmd.env("PYTHONUTF8", "1");
    cmd.args([
        "--ignore-config",
        "--no-plugin-dirs",
        "--dump-single-json",
        "--skip-download",
        "--no-playlist",
        "--no-warnings",
        "--no-update",
        "--socket-timeout",
        "12",
        &url,
    ]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = tokio::time::timeout(Duration::from_secs(20), cmd.output())
        .await
        .map_err(|_| "Таймаут yt-dlp при разборе ссылки".to_string())?
        .map_err(|e| format!("Не удалось запустить yt-dlp: {e}"))?;
    if !out.status.success() {
        return Err("Не удалось получить данные трека из YouTube".to_string());
    }

    let val: Value = serde_json::from_slice(&out.stdout)
        .map_err(|_| "Некорректный ответ yt-dlp".to_string())?;

    let explicit_track = val.get("track").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let explicit_artist = val.get("artist").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());

    let (title, artist) = if let (Some(t), Some(a)) = (explicit_track, explicit_artist) {
        (t.to_string(), a.to_string())
    } else {
        let raw_title = val.get("title").and_then(Value::as_str).unwrap_or("").trim();
        let raw_author = val
            .get("channel")
            .or_else(|| val.get("uploader"))
            .and_then(Value::as_str)
            .unwrap_or("");
        clean_youtube_title_and_artist(raw_title, raw_author, false)
    };

    if title.is_empty() {
        return Err("Не удалось определить название видео YouTube".to_string());
    }

    let duration_sec = val.get("duration").and_then(as_i64).filter(|&d| d > 0);
    let cover_url = val
        .get("thumbnail")
        .and_then(Value::as_str)
        .map(str::to_string);

    Ok(ResolvedTrackLink {
        provider: if is_music { "youtube_music" } else { "youtube" }.to_string(),
        title,
        artist,
        duration_sec,
        cover_url,
        youtube_video_id: Some(video_id.to_string()),
        source_url: url,
    })
}

pub async fn resolve_track_link(input: &str) -> Result<ResolvedTrackLink, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Вставьте ссылку Spotify, YouTube или YouTube Music".to_string());
    }

    // 1. Direct Spotify track URL / URI
    if let Some(id) = extract_spotify_track_id(trimmed) {
        return resolve_spotify_track_by_id(&id).await;
    }

    // 2. Short Spotify redirect link (spotify.link / spoti.fi)
    if is_spotify_short_link(trimmed) {
        let resp = LINK_CLIENT
            .get(trimmed)
            .send()
            .await
            .map_err(|_| "Не удалось открыть короткую ссылку Spotify".to_string())?;
        let final_url = resp.url().as_str().to_string();
        if let Some(id) = extract_spotify_track_id(&final_url) {
            return resolve_spotify_track_by_id(&id).await;
        }
        return Err("Короткая ссылка не ведёт на трек Spotify".to_string());
    }

    // 3. YouTube / YouTube Music URL
    if let Some((video_id, is_music)) = extract_youtube_video_id(trimmed) {
        if let Some(resolved) = resolve_youtube_innertube(&video_id, is_music).await {
            return Ok(resolved);
        }
        return resolve_youtube_ytdlp(&video_id, is_music).await;
    }

    Err("Поддерживаются ссылки на треки Spotify, YouTube Music и YouTube".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_spotify_and_youtube_urls() {
        assert_eq!(
            extract_spotify_track_id("https://open.spotify.com/intl-ru/track/0VjIjW4GlUZAMYd2vXMi3b?si=abc123"),
            Some("0VjIjW4GlUZAMYd2vXMi3b".to_string())
        );
        assert_eq!(
            extract_spotify_track_id("spotify:track:0VjIjW4GlUZAMYd2vXMi3b"),
            Some("0VjIjW4GlUZAMYd2vXMi3b".to_string())
        );
        assert_eq!(
            extract_youtube_video_id("https://music.youtube.com/watch?v=4NRXx6U8ABQ&si=xyz"),
            Some(("4NRXx6U8ABQ".to_string(), true))
        );
        assert_eq!(
            extract_youtube_video_id("https://youtu.be/4NRXx6U8ABQ?t=12"),
            Some(("4NRXx6U8ABQ".to_string(), false))
        );
    }

    #[test]
    fn cleans_youtube_titles() {
        let (t, a) = clean_youtube_title_and_artist(
            "The Weeknd - Blinding Lights (Official Video)",
            "TheWeekndVEVO",
            false,
        );
        assert_eq!(t, "Blinding Lights");
        assert_eq!(a, "The Weeknd");

        let (t2, a2) = clean_youtube_title_and_artist(
            "Blinding Lights",
            "The Weeknd - Topic",
            true,
        );
        assert_eq!(t2, "Blinding Lights");
        assert_eq!(a2, "The Weeknd");
    }

    #[tokio::test]
    #[ignore]
    async fn live_resolve_spotify_ytm_youtube() {
        let sp = resolve_track_link("https://open.spotify.com/track/0VjIjW4GlUZAMYd2vXMi3b")
            .await
            .expect("Spotify resolve failed");
        println!("Spotify => {:?}", sp);
        assert_eq!(sp.provider, "spotify");
        assert!(sp.title.to_lowercase().contains("blinding"));
        assert!(sp.artist.to_lowercase().contains("weeknd"));
        assert!(sp.duration_sec.unwrap_or(0) >= 195);

        let ytm = resolve_track_link("https://music.youtube.com/watch?v=fHI8X4OXluQ")
            .await
            .expect("YouTube Music resolve failed");
        println!("YTM => {:?}", ytm);
        assert_eq!(ytm.provider, "youtube_music");
        assert!(ytm.title.to_lowercase().contains("blinding"));
        assert!(ytm.duration_sec.unwrap_or(0) >= 195);

        let yt = resolve_track_link("https://youtu.be/4NRXx6U8ABQ")
            .await
            .expect("YouTube resolve failed");
        println!("YT => {:?}", yt);
        assert!(yt.title.to_lowercase().contains("blinding"));
        assert!(yt.artist.to_lowercase().contains("weeknd"));
        assert!(yt.duration_sec.unwrap_or(0) >= 200);
    }
}
