use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use once_cell::sync::Lazy;
use regex::Regex;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::process::Command;
use tokio::sync::RwLock;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

static YTM_CLIENT: Lazy<Client> = Lazy::new(|| {
    Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build()
        .expect("Failed to create YTM HTTP client")
});

static DUR_TEXT_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(\d{1,2}):(\d{2})(?::(\d{2}))?$").unwrap());
static THUMB_SIZE_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"=w\d+-h\d+[^&]*$").unwrap());

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioTrackInfo {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub duration_sec: f64,
    pub file_path: String,
    pub stream_url: String,
    pub cover_path: Option<String>,
    pub cover_url: Option<String>,
    pub source_kind: String, // "youtube_music" | "youtube"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioSearchCandidate {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub duration_sec: Option<f64>,
    pub thumbnail_url: Option<String>,
    pub source_kind: String,
}

type Candidate = AudioSearchCandidate;

#[derive(Clone)]
pub struct LocalMediaServer {
    pub port: u16,
    files: Arc<RwLock<HashMap<String, PathBuf>>>,
}

impl LocalMediaServer {
    pub async fn start() -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("Failed to bind local media server: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Failed to read media server port: {e}"))?
            .port();
        let files: Arc<RwLock<HashMap<String, PathBuf>>> = Arc::new(RwLock::new(HashMap::new()));
        let files_bg = files.clone();

        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let files_ref = files_bg.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = match socket.read(&mut buf).await {
                        Ok(n) if n > 0 => n,
                        _ => return,
                    };
                    let req_str = String::from_utf8_lossy(&buf[..n]);
                    let mut lines = req_str.lines();
                    let first = lines.next().unwrap_or("");
                    let mut parts = first.split_whitespace();
                    let method = parts.next().unwrap_or("GET");
                    let raw_path = parts.next().unwrap_or("/");
                    let path_only = raw_path.split('?').next().unwrap_or(raw_path);

                    if method == "OPTIONS" {
                        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Range\r\n\r\n";
                        let _ = socket.write_all(resp.as_bytes()).await;
                        return;
                    }

                    let key = if let Some(id) = path_only.strip_prefix("/audio/") {
                        format!("audio:{id}")
                    } else if let Some(id) = path_only.strip_prefix("/cover/") {
                        format!("cover:{id}")
                    } else {
                        let _ = socket
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                            .await;
                        return;
                    };

                    let file_path = {
                        let map = files_ref.read().await;
                        map.get(&key).cloned()
                    };
                    let Some(path) = file_path else {
                        let _ = socket
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                            .await;
                        return;
                    };

                    let mut range_header: Option<String> = None;
                    for line in lines {
                        if let Some((k, v)) = line.split_once(':') {
                            if k.eq_ignore_ascii_case("range") {
                                range_header = Some(v.trim().to_string());
                            }
                        }
                    }

                    let Ok(mut file) = File::open(&path).await else {
                        let _ = socket
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                            .await;
                        return;
                    };
                    let Ok(meta) = file.metadata().await else {
                        return;
                    };
                    let total_len = meta.len();
                    let content_type = match path.extension().and_then(|e| e.to_str()) {
                        Some("mp3") => "audio/mpeg",
                        Some("opus") | Some("webm") => "audio/webm",
                        Some("ogg") => "audio/ogg",
                        Some("jpg") | Some("jpeg") => "image/jpeg",
                        Some("png") => "image/png",
                        Some("webp") => "image/webp",
                        _ => "audio/mp4",
                    };

                    let (start, end, is_partial) = if let Some(rh) = range_header {
                        if let Some(spec) = rh.strip_prefix("bytes=") {
                            let mut sp = spec.split('-');
                            let s = sp.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
                            let e = sp
                                .next()
                                .and_then(|v| v.parse::<u64>().ok())
                                .unwrap_or(total_len.saturating_sub(1))
                                .min(total_len.saturating_sub(1));
                            (s.min(e), e, true)
                        } else {
                            (0, total_len.saturating_sub(1), false)
                        }
                    } else {
                        (0, total_len.saturating_sub(1), false)
                    };

                    let chunk_len = if total_len == 0 {
                        0
                    } else {
                        end.saturating_sub(start) + 1
                    };

                    let header = if is_partial {
                        format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Type: {content_type}\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {start}-{end}/{total_len}\r\nContent-Length: {chunk_len}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n"
                        )
                    } else {
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nAccept-Ranges: bytes\r\nContent-Length: {chunk_len}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n"
                        )
                    };

                    if socket.write_all(header.as_bytes()).await.is_err() {
                        return;
                    }
                    if method == "HEAD" || chunk_len == 0 {
                        return;
                    }

                    if file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
                        return;
                    }
                    let mut remaining = chunk_len;
                    let mut io_buf = vec![0u8; 64 * 1024];
                    while remaining > 0 {
                        let to_read = (remaining as usize).min(io_buf.len());
                        match file.read(&mut io_buf[..to_read]).await {
                            Ok(0) => break,
                            Ok(read_n) => {
                                if socket.write_all(&io_buf[..read_n]).await.is_err() {
                                    break;
                                }
                                remaining -= read_n as u64;
                            }
                            Err(_) => break,
                        }
                    }
                });
            }
        });

        Ok(Self { port, files })
    }

    pub async fn register_audio(&self, id: &str, path: PathBuf) -> String {
        let mut guard = self.files.write().await;
        guard.insert(format!("audio:{id}"), path);
        format!("http://127.0.0.1:{}/audio/{}", self.port, id)
    }

    pub async fn register_cover(&self, id: &str, path: PathBuf) -> String {
        let mut guard = self.files.write().await;
        guard.insert(format!("cover:{id}"), path);
        format!("http://127.0.0.1:{}/cover/{}", self.port, id)
    }
}

fn parse_dur_str(s: &str) -> Option<f64> {
    let caps = DUR_TEXT_RE.captures(s.trim())?;
    let a: f64 = caps[1].parse().ok()?;
    let b: f64 = caps[2].parse().ok()?;
    let c: Option<f64> = caps.get(3).and_then(|m| m.as_str().parse().ok());
    Some(match c {
        Some(sec) => a * 3600.0 + b * 60.0 + sec,
        None => a * 60.0 + b,
    })
}

fn collect_ytm_items(val: &Value, out: &mut Vec<Candidate>) {
    match val {
        Value::Object(map) => {
            if let Some(renderer) = map.get("musicResponsiveListItemRenderer") {
                if let Some(cand) = parse_ytm_renderer(renderer) {
                    if !out.iter().any(|c| c.video_id == cand.video_id) {
                        out.push(cand);
                    }
                }
            }
            for v in map.values() {
                collect_ytm_items(v, out);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                collect_ytm_items(v, out);
            }
        }
        _ => {}
    }
}

fn parse_ytm_renderer(renderer: &Value) -> Option<Candidate> {
    let video_id = renderer
        .pointer("/playlistItemData/videoId")
        .or_else(|| renderer.pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId"))
        .and_then(|v| v.as_str())?
        .to_string();

    if video_id.len() != 11 {
        return None;
    }

    let thumbnail_url = renderer
        .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.last())
        .and_then(|t| t.get("url"))
        .and_then(|u| u.as_str())
        .map(|u| {
            // Upscale lh3.googleusercontent.com square cover art to 544x544!
            if u.contains("googleusercontent.com") && THUMB_SIZE_RE.is_match(u) {
                THUMB_SIZE_RE.replace(u, "=w544-h544-l90-rj").into_owned()
            } else {
                u.to_string()
            }
        });

    let flex_cols = renderer.get("flexColumns")?.as_array()?;
    let mut title = String::new();
    let mut artist = String::new();
    let mut duration_sec: Option<f64> = None;

    if let Some(first_runs) = flex_cols
        .first()
        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs"))
        .and_then(|r| r.as_array())
    {
        title = first_runs
            .iter()
            .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
            .collect::<String>()
            .trim()
            .to_string();
    }

    if let Some(second_runs) = flex_cols
        .get(1)
        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs"))
        .and_then(|r| r.as_array())
    {
        let texts: Vec<&str> = second_runs
            .iter()
            .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
            .map(|t| t.trim())
            .filter(|t| !t.is_empty() && *t != "•" && *t != "Song" && *t != "Video")
            .collect();
        for t in &texts {
            if let Some(d) = parse_dur_str(t) {
                duration_sec = Some(d);
            } else if artist.is_empty() {
                artist = (*t).to_string();
            }
        }
    }

    Some(Candidate {
        video_id,
        title,
        artist,
        duration_sec,
        thumbnail_url,
        source_kind: "youtube_music".to_string(),
    })
}

async fn search_ytm_innertube(query: &str) -> Vec<Candidate> {
    let payload = json!({
        "context": {
            "client": {
                "clientName": "WEB_REMIX",
                "clientVersion": "1.20250310.01.00",
                "hl": "en",
                "gl": "US"
            }
        },
        "query": query,
        "params": "EgWKAQIIAWoMEAMQBBAJEAoQBRAV"
    });

    let Ok(resp) = YTM_CLIENT
        .post("https://music.youtube.com/youtubei/v1/search")
        .json(&payload)
        .send()
        .await
    else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(val) = resp.json::<Value>().await else {
        return Vec::new();
    };
    let mut out = Vec::new();
    collect_ytm_items(&val, &mut out);
    out
}

async fn search_ytdlp_fallback(query: &str) -> Vec<Candidate> {
    let mut cmd = Command::new("yt-dlp");
    cmd.args([
        "--dump-json",
        "--flat-playlist",
        "--no-playlist",
        "--skip-download",
        "--no-warnings",
        "--no-update",
        "--default-search",
        "ytsearch6",
        query,
    ]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let Ok(output) = cmd.output().await else {
        return Vec::new();
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut out = Vec::new();
    for line in stdout.lines() {
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(id) = val.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let title = val
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let artist = val
            .get("channel")
            .or_else(|| val.get("uploader"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let dur = val.get("duration").and_then(|v| v.as_f64());
        let thumb = val
            .get("thumbnails")
            .and_then(|v| v.as_array())
            .and_then(|a| a.last())
            .and_then(|t| t.get("url"))
            .and_then(|u| u.as_str())
            .map(|s| s.to_string());
        out.push(Candidate {
            video_id: id.to_string(),
            title,
            artist,
            duration_sec: dur,
            thumbnail_url: thumb,
            source_kind: "youtube".to_string(),
        });
    }
    out
}

fn collect_yt_videos(val: &Value, out: &mut Vec<Candidate>) {
    match val {
        Value::Object(map) => {
            if let Some(vr) = map.get("videoRenderer") {
                if let Some(id) = vr.get("videoId").and_then(|v| v.as_str()).filter(|s| s.len() == 11) {
                    if !out.iter().any(|c| c.video_id == id) {
                        let title = vr
                            .pointer("/title/runs/0/text")
                            .or_else(|| vr.pointer("/title/simpleText"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let artist = vr
                            .pointer("/ownerText/runs/0/text")
                            .or_else(|| vr.pointer("/longBylineText/runs/0/text"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let duration_sec = vr
                            .pointer("/lengthText/simpleText")
                            .and_then(|v| v.as_str())
                            .and_then(parse_dur_str);
                        let thumbnail_url = vr
                            .pointer("/thumbnail/thumbnails")
                            .and_then(|v| v.as_array())
                            .and_then(|a| a.last())
                            .and_then(|t| t.get("url"))
                            .and_then(|u| u.as_str())
                            .map(|s| s.to_string());
                        if !title.is_empty() {
                            out.push(Candidate {
                                video_id: id.to_string(),
                                title,
                                artist,
                                duration_sec,
                                thumbnail_url,
                                source_kind: "youtube".to_string(),
                            });
                        }
                    }
                }
            }
            for v in map.values() {
                if out.len() >= 12 {
                    return;
                }
                collect_yt_videos(v, out);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                if out.len() >= 12 {
                    return;
                }
                collect_yt_videos(v, out);
            }
        }
        _ => {}
    }
}

async fn search_youtube_innertube(query: &str) -> Vec<Candidate> {
    let payload = json!({
        "context": {
            "client": {
                "clientName": "WEB",
                "clientVersion": "2.20250310.01.00",
                "hl": "en",
                "gl": "US"
            }
        },
        "query": query
    });

    let Ok(resp) = YTM_CLIENT
        .post("https://www.youtube.com/youtubei/v1/search?prettyPrint=false")
        .json(&payload)
        .send()
        .await
    else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(val) = resp.json::<Value>().await else {
        return Vec::new();
    };
    let mut out = Vec::new();
    collect_yt_videos(&val, &mut out);
    out
}

pub async fn search_audio_candidates(query: &str, source: &str) -> Vec<AudioSearchCandidate> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let mut results = if source == "youtube" {
        let mut yt = search_youtube_innertube(q).await;
        if yt.is_empty() {
            yt = search_ytdlp_fallback(q).await;
        }
        yt
    } else {
        let mut ytm = search_ytm_innertube(q).await;
        if ytm.is_empty() {
            ytm = search_youtube_innertube(q).await;
        }
        if ytm.is_empty() {
            ytm = search_ytdlp_fallback(q).await;
        }
        ytm
    };
    results.truncate(10);
    results
}

fn pick_best_candidate(candidates: &[Candidate], target_duration_sec: Option<i64>) -> Option<Candidate> {
    if candidates.is_empty() {
        return None;
    }
    let Some(target) = target_duration_sec.filter(|&d| d > 0) else {
        return Some(candidates[0].clone());
    };
    let target_f = target as f64;
    let mut best_idx = 0usize;
    let mut best_score = f64::INFINITY;
    for (idx, c) in candidates.iter().enumerate() {
        let diff = match c.duration_sec {
            Some(d) => (d - target_f).abs(),
            None => 15.0,
        };
        let score = diff + (idx as f64) * 0.4;
        if score < best_score {
            best_score = score;
            best_idx = idx;
        }
    }
    Some(candidates[best_idx].clone())
}

pub async fn probe_audio_duration(path: &Path) -> Option<f64> {
    let mut cmd = Command::new("ffprobe");
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "format=duration",
        "-of",
        "default=noprint_wrappers=1:nokey=1",
    ]);
    cmd.arg(path);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd.output().await.ok()?;
    if !output.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&output.stdout);
    s.trim().parse::<f64>().ok().filter(|d| d.is_finite() && *d > 0.0)
}

fn cache_dir() -> PathBuf {
    let base = dirs::cache_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(std::env::temp_dir);
    base.join("LyricsViewer").join("audio_cache")
}

async fn download_cover_if_needed(
    dir: &Path,
    video_id: &str,
    preferred_cover_url: Option<&str>,
    fallback_thumb_url: Option<&str>,
) -> Option<PathBuf> {
    let target = if preferred_cover_url.is_some() {
        dir.join(format!("{video_id}_pref_cover.jpg"))
    } else {
        dir.join(format!("{video_id}_cover.jpg"))
    };
    if target.exists() {
        return Some(target);
    }
    let mut urls: Vec<String> = Vec::new();
    if let Some(pu) = preferred_cover_url {
        if !pu.trim().is_empty() {
            urls.push(pu.to_string());
        }
    }
    if let Some(u) = fallback_thumb_url {
        if !u.trim().is_empty() {
            urls.push(u.to_string());
        }
    }
    urls.push(format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"));

    for u in urls {
        if let Ok(resp) = YTM_CLIENT.get(&u).send().await {
            if resp.status().is_success() {
                if let Ok(bytes) = resp.bytes().await {
                    if bytes.len() > 1000 && tokio::fs::write(&target, &bytes).await.is_ok() {
                        return Some(target);
                    }
                }
            }
        }
    }
    None
}

pub async fn load_youtube_music_audio(
    media_server: &LocalMediaServer,
    title: &str,
    artist: &str,
    target_duration_sec: Option<i64>,
) -> Result<AudioTrackInfo, String> {
    load_youtube_music_audio_with_hints(media_server, title, artist, target_duration_sec, None, None).await
}

pub async fn load_youtube_music_audio_with_hints(
    media_server: &LocalMediaServer,
    title: &str,
    artist: &str,
    target_duration_sec: Option<i64>,
    preferred_video_id: Option<&str>,
    preferred_cover_url: Option<&str>,
) -> Result<AudioTrackInfo, String> {
    let picked = if let Some(vid) = preferred_video_id.map(str::trim).filter(|s| s.len() == 11) {
        Candidate {
            video_id: vid.to_string(),
            title: title.to_string(),
            artist: artist.to_string(),
            duration_sec: target_duration_sec.map(|d| d as f64),
            thumbnail_url: preferred_cover_url.map(str::to_string),
            source_kind: "youtube_direct".to_string(),
        }
    } else {
        let query = format!("{} {}", artist, title).trim().to_string();
        if query.is_empty() {
            return Err("Не указано название трека для загрузки аудио".to_string());
        }

        let mut candidates = search_ytm_innertube(&query).await;
        if candidates.is_empty() {
            candidates = search_ytdlp_fallback(&format!("{} audio", query)).await;
        }
        if candidates.is_empty() {
            return Err("Не удалось найти трек в YouTube Music".to_string());
        }

        pick_best_candidate(&candidates, target_duration_sec)
            .ok_or_else(|| "Подходящий трек не найден".to_string())?
    };

    let dir = cache_dir();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("Не удалось создать папку кэша: {e}"))?;

    // Download cover art in parallel with audio!
    let cover_fut = download_cover_if_needed(
        &dir,
        &picked.video_id,
        preferred_cover_url,
        picked.thumbnail_url.as_deref(),
    );

    let target_m4a = dir.join(format!("{}.m4a", picked.video_id));

    let audio_fut = async {
        if target_m4a.exists() {
            return Ok(());
        }
        let watch_url = format!("https://www.youtube.com/watch?v={}", picked.video_id);
        let template = dir.join(format!("{}.%(ext)s", picked.video_id));

        let client_strategies: &[Option<&str>] = &[
            None,
            Some("youtube:player_client=android_vr"),
            Some("youtube:player_client=ios"),
        ];

        let mut last_err = String::new();
        for strat in client_strategies {
            let mut cmd = Command::new("yt-dlp");
            cmd.args(["--js-runtimes", "node", "--remote-components", "ejs:github"]);
            if let Some(arg) = strat {
                cmd.args(["--extractor-args", arg]);
            }
            cmd.args([
                "-f",
                "140/bestaudio[ext=m4a]/bestaudio/best",
                "--extract-audio",
                "--audio-format",
                "m4a",
                "--audio-quality",
                "0",
                "--no-playlist",
                "--no-warnings",
                "--no-update",
                "-o",
            ]);
            cmd.arg(&template);
            cmd.arg(&watch_url);
            #[cfg(target_os = "windows")]
            cmd.creation_flags(CREATE_NO_WINDOW);

            match cmd.output().await {
                Ok(output) if output.status.success() && target_m4a.exists() => {
                    last_err.clear();
                    break;
                }
                Ok(output) => {
                    let err_text = String::from_utf8_lossy(&output.stderr);
                    last_err = err_text
                        .lines()
                        .last()
                        .unwrap_or("неизвестная ошибка")
                        .to_string();
                }
                Err(e) => {
                    return Err(format!(
                        "Не удалось запустить yt-dlp (проверьте PATH): {e}"
                    ));
                }
            }
        }

        if !target_m4a.exists() {
            return Err(format!("Ошибка yt-dlp при загрузке аудио: {last_err}"));
        }
        Ok(())
    };

    let (cover_opt, audio_res) = tokio::join!(cover_fut, audio_fut);
    audio_res?;

    let real_duration = probe_audio_duration(&target_m4a)
        .await
        .or(picked.duration_sec)
        .or_else(|| target_duration_sec.map(|d| d as f64))
        .unwrap_or(180.0);

    let stream_url = media_server
        .register_audio(&picked.video_id, target_m4a.clone())
        .await;

    let (cover_path, cover_url) = if let Some(cp) = cover_opt {
        let cover_key = if preferred_cover_url.is_some() {
            format!("{}_pref", picked.video_id)
        } else {
            picked.video_id.clone()
        };
        let cu = media_server.register_cover(&cover_key, cp.clone()).await;
        (Some(cp.to_string_lossy().into_owned()), Some(cu))
    } else {
        (None, None)
    };

    Ok(AudioTrackInfo {
        video_id: picked.video_id,
        title: if picked.title.is_empty() {
            title.to_string()
        } else {
            picked.title
        },
        artist: if picked.artist.is_empty() {
            artist.to_string()
        } else {
            picked.artist
        },
        duration_sec: real_duration,
        file_path: target_m4a.to_string_lossy().into_owned(),
        stream_url,
        cover_path,
        cover_url,
        source_kind: picked.source_kind,
    })
}
