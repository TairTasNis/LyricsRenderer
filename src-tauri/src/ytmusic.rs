use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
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
use tokio::sync::{Mutex as AsyncMutex, RwLock};

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

fn tool_exe_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn app_tools_dir() -> PathBuf {
    let base = dirs::data_local_dir()
        .or_else(dirs::cache_dir)
        .unwrap_or_else(std::env::temp_dir);
    base.join("LyricsViewer").join("tools")
}

fn find_in_path(exe_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(exe_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn find_existing_tool_bin(name: &str) -> Option<PathBuf> {
    let exe_name = tool_exe_name(name);

    // 1. Bundled alongside the executable (Tauri NSIS/MSI resources, Ilve Studio helper, portable dir)
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for candidate in [
                dir.join("tools").join(&exe_name),
                dir.join(&exe_name),
                dir.join("resources").join("tools").join(&exe_name),
                dir.join("resources").join(&exe_name),
            ] {
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    // 2. App-managed tools directory (auto-downloaded fallback)
    let managed = app_tools_dir().join(&exe_name);
    if managed.is_file() {
        return Some(managed);
    }

    // 3. Development / cargo test bundled tools directory
    let dev_bundled = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tools")
        .join(&exe_name);
    if dev_bundled.is_file() {
        return Some(dev_bundled);
    }

    // 4. System PATH
    find_in_path(&exe_name)
}

pub fn resolve_tool_bin(name: &str) -> PathBuf {
    find_existing_tool_bin(name).unwrap_or_else(|| PathBuf::from(name))
}

static YTDLP_BOOTSTRAP_LOCK: Lazy<AsyncMutex<()>> = Lazy::new(|| AsyncMutex::new(()));
static FFMPEG_BOOTSTRAP_LOCK: Lazy<AsyncMutex<()>> = Lazy::new(|| AsyncMutex::new(()));
static FFMPEG_DURATION_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"Duration:\s*(\d{2}):(\d{2}):(\d{2})(?:\.(\d+))?").unwrap());

async fn download_ytdlp_fallback() -> Option<PathBuf> {
    let _guard = YTDLP_BOOTSTRAP_LOCK.lock().await;
    if let Some(existing) = find_existing_tool_bin("yt-dlp") {
        return Some(existing);
    }

    let tools_dir = app_tools_dir();
    if tokio::fs::create_dir_all(&tools_dir).await.is_err() {
        return None;
    }

    let exe_name = tool_exe_name("yt-dlp");
    let target = tools_dir.join(&exe_name);
    let tmp = tools_dir.join(format!("{exe_name}.part"));

    let url = if cfg!(target_os = "windows") {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe"
    } else if cfg!(target_os = "macos") {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos"
    } else {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp"
    };

    let client = Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent("LyricsViewer/2.0")
        .build()
        .ok()?;
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    if bytes.len() < 1_000_000 {
        return None;
    }
    #[cfg(target_os = "windows")]
    if !bytes.starts_with(b"MZ") {
        return None;
    }

    if tokio::fs::write(&tmp, &bytes).await.is_err() {
        let _ = tokio::fs::remove_file(&tmp).await;
        return None;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    }

    if tokio::fs::rename(&tmp, &target).await.is_err() {
        let _ = tokio::fs::remove_file(&tmp).await;
        return None;
    }

    Some(target)
}

pub async fn ensure_ytdlp_bin() -> PathBuf {
    if let Some(existing) = find_existing_tool_bin("yt-dlp") {
        return existing;
    }
    if let Some(downloaded) = download_ytdlp_fallback().await {
        return downloaded;
    }
    PathBuf::from("yt-dlp")
}

async fn download_ffmpeg_fallback() -> Option<PathBuf> {
    let _guard = FFMPEG_BOOTSTRAP_LOCK.lock().await;
    if let Some(existing) = find_existing_tool_bin("ffmpeg") {
        return Some(existing);
    }

    let tools_dir = app_tools_dir();
    if tokio::fs::create_dir_all(&tools_dir).await.is_err() {
        return None;
    }

    let exe_name = tool_exe_name("ffmpeg");
    let target = tools_dir.join(&exe_name);
    let tmp = tools_dir.join(format!("{exe_name}.part"));

    let url = if cfg!(target_os = "windows") {
        "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1/ffmpeg-win32-x64.gz"
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1/ffmpeg-darwin-arm64.gz"
        } else {
            "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1/ffmpeg-darwin-x64.gz"
        }
    } else {
        "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1/ffmpeg-linux-x64.gz"
    };

    let client = Client::builder()
        .timeout(Duration::from_secs(240))
        .user_agent("LyricsViewer/2.0")
        .build()
        .ok()?;
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let gz_bytes = resp.bytes().await.ok()?;
    if gz_bytes.len() < 5_000_000 {
        return None;
    }

    let tmp_clone = tmp.clone();
    let ok = tokio::task::spawn_blocking(move || -> bool {
        use std::io::Read;
        let mut decoder = flate2::read::GzDecoder::new(&gz_bytes[..]);
        let mut raw = Vec::with_capacity(85 * 1024 * 1024);
        if decoder.read_to_end(&mut raw).is_err() {
            return false;
        }
        if raw.len() < 10_000_000 {
            return false;
        }
        #[cfg(target_os = "windows")]
        if !raw.starts_with(b"MZ") {
            return false;
        }
        if std::fs::write(&tmp_clone, &raw).is_err() {
            let _ = std::fs::remove_file(&tmp_clone);
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp_clone, std::fs::Permissions::from_mode(0o755));
        }
        true
    })
    .await
    .unwrap_or(false);

    if !ok {
        let _ = tokio::fs::remove_file(&tmp).await;
        return None;
    }

    if tokio::fs::rename(&tmp, &target).await.is_err() {
        let _ = tokio::fs::remove_file(&tmp).await;
        return None;
    }

    Some(target)
}

pub async fn ensure_ffmpeg_bin() -> PathBuf {
    if let Some(existing) = find_existing_tool_bin("ffmpeg") {
        return existing;
    }
    if let Some(downloaded) = download_ffmpeg_fallback().await {
        return downloaded;
    }
    PathBuf::from("ffmpeg")
}

fn new_bg_cmd_from_path(bin: PathBuf) -> Command {
    let mut cmd = Command::new(bin);
    cmd.stdin(Stdio::null());
    cmd.kill_on_drop(true);
    cmd.env("PYTHONUTF8", "1");
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

fn new_bg_cmd(tool: &str) -> Command {
    new_bg_cmd_from_path(resolve_tool_bin(tool))
}

pub async fn new_ytdlp_cmd() -> Command {
    new_bg_cmd_from_path(ensure_ytdlp_bin().await)
}

async fn run_cmd_output_timeout(mut cmd: Command, timeout_sec: u64) -> Result<std::process::Output, String> {
    match tokio::time::timeout(Duration::from_secs(timeout_sec), cmd.output()).await {
        Ok(Ok(out)) => Ok(out),
        Ok(Err(e)) => Err(format!("Не удалось запустить процесс: {e}")),
        Err(_) => Err(format!("Превышено время ожидания ({timeout_sec}с)")),
    }
}

static YTM_CLIENT: Lazy<Client> = Lazy::new(|| {
    Client::builder()
        .timeout(Duration::from_secs(15))
        .pool_max_idle_per_host(8)
        .tcp_nodelay(true)
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build()
        .expect("Failed to create YTM HTTP client")
});

static DOWNLOAD_CLIENT: Lazy<Client> = Lazy::new(|| {
    Client::builder()
        .timeout(Duration::from_secs(30))
        .pool_max_idle_per_host(12)
        .tcp_nodelay(true)
        .build()
        .expect("Failed to create download HTTP client")
});

static QUERY_CACHE: Lazy<RwLock<HashMap<String, AudioSearchCandidate>>> =
    Lazy::new(|| RwLock::new(HashMap::new()));
static DURATION_CACHE: Lazy<RwLock<HashMap<String, f64>>> =
    Lazy::new(|| RwLock::new(HashMap::new()));
static DOWNLOAD_LOCKS: Lazy<RwLock<HashMap<String, Arc<AsyncMutex<()>>>>> =
    Lazy::new(|| RwLock::new(HashMap::new()));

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
                    } else if let Some(id) = path_only.strip_prefix("/bg/") {
                        format!("bg:{id}")
                    } else if let Some(id) = path_only.strip_prefix("/font/") {
                        let decoded = url::form_urlencoded::parse(format!("k={id}").as_bytes())
                            .next()
                            .map(|(_, v)| v.into_owned())
                            .unwrap_or_else(|| id.to_string());
                        format!("font:{decoded}")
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
                    let ext_lower = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|s| s.to_ascii_lowercase());
                    let content_type = match ext_lower.as_deref() {
                        Some("mp3") => "audio/mpeg",
                        Some("wav") => "audio/wav",
                        Some("flac") => "audio/flac",
                        Some("aac") => "audio/aac",
                        Some("opus") => "audio/webm",
                        Some("webm") => {
                            if key.starts_with("bg:") { "video/webm" } else { "audio/webm" }
                        }
                        Some("mp4") | Some("m4v") => "video/mp4",
                        Some("mov") => "video/quicktime",
                        Some("mkv") => "video/x-matroska",
                        Some("ogg") => "audio/ogg",
                        Some("jpg") | Some("jpeg") => "image/jpeg",
                        Some("png") => "image/png",
                        Some("webp") => "image/webp",
                        Some("ttf") => "font/ttf",
                        Some("otf") => "font/otf",
                        Some("woff2") => "font/woff2",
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

    pub async fn register_bg(&self, id: &str, path: PathBuf) -> String {
        let mut guard = self.files.write().await;
        guard.insert(format!("bg:{id}"), path);
        format!("http://127.0.0.1:{}/bg/{}", self.port, id)
    }

    pub async fn register_font(&self, id: &str, path: PathBuf) -> String {
        let mut guard = self.files.write().await;
        guard.insert(format!("font:{id}"), path);
        let encoded: String = url::form_urlencoded::byte_serialize(id.as_bytes()).collect();
        format!("http://127.0.0.1:{}/font/{}", self.port, encoded)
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
        .timeout(Duration::from_secs(4))
        .header("Origin", "https://music.youtube.com")
        .header("Referer", "https://music.youtube.com/")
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
    let mut cmd = new_ytdlp_cmd().await;
    cmd.args([
        "--ignore-config",
        "--no-plugin-dirs",
        "--flat-playlist",
        "--no-playlist",
        "--skip-download",
        "--no-warnings",
        "--no-update",
        "--socket-timeout",
        "8",
        "--print",
        "%(id)s\t%(title)s\t%(channel,uploader)s\t%(duration)s",
        &format!("ytsearch8:{query}"),
    ]);

    let Ok(output) = run_cmd_output_timeout(cmd, 12).await else {
        return Vec::new();
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut out = Vec::new();
    for line in stdout.lines() {
        let mut parts = line.splitn(4, '\t');
        let Some(id) = parts.next().map(str::trim).filter(|s| s.len() == 11) else {
            continue;
        };
        if out.iter().any(|c: &Candidate| c.video_id == id) {
            continue;
        }
        let title = parts.next().unwrap_or("").trim().to_string();
        if title.is_empty() {
            continue;
        }
        let artist_raw = parts.next().unwrap_or("").trim();
        let artist = if artist_raw.eq_ignore_ascii_case("NA") {
            String::new()
        } else {
            artist_raw.to_string()
        };
        let dur = parts
            .next()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|&d| d > 0.0);
        out.push(Candidate {
            video_id: id.to_string(),
            title,
            artist,
            duration_sec: dur,
            thumbnail_url: Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")),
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
        .timeout(Duration::from_secs(4))
        .header("Origin", "https://www.youtube.com")
        .header("Referer", "https://www.youtube.com/")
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
    // Race fast Innertube (4s cap) in parallel with yt-dlp --flat-playlist --print (~3s):
    // If Google rate-limits/throttles Innertube, yt-dlp results are ready immediately!
    let mut results = if source == "youtube" {
        let (yt, dlp) = tokio::join!(search_youtube_innertube(q), search_ytdlp_fallback(q));
        if !yt.is_empty() { yt } else { dlp }
    } else {
        let (ytm, dlp) = tokio::join!(search_ytm_innertube(q), search_ytdlp_fallback(q));
        if !ytm.is_empty() {
            ytm
        } else if !dlp.is_empty() {
            dlp
        } else {
            search_youtube_innertube(q).await
        }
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
    if let Some(ffprobe_bin) = find_existing_tool_bin("ffprobe") {
        let mut cmd = new_bg_cmd_from_path(ffprobe_bin);
        cmd.args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ]);
        cmd.arg(path);

        if let Ok(output) = run_cmd_output_timeout(cmd, 10).await {
            if output.status.success() {
                let s = String::from_utf8_lossy(&output.stdout);
                if let Some(d) = s.trim().parse::<f64>().ok().filter(|d| d.is_finite() && *d > 0.0) {
                    return Some(d);
                }
            }
        }
    }

    // Fallback: parse `Duration: HH:MM:SS.xx` from bundled `ffmpeg -i` (no ffprobe binary required)
    let ffmpeg_bin = find_existing_tool_bin("ffmpeg")?;
    let mut cmd = new_bg_cmd_from_path(ffmpeg_bin);
    cmd.args(["-hide_banner", "-i"]);
    cmd.arg(path);

    let output = run_cmd_output_timeout(cmd, 10).await.ok()?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    let caps = FFMPEG_DURATION_RE.captures(&stderr)?;
    let h: f64 = caps[1].parse().ok()?;
    let m: f64 = caps[2].parse().ok()?;
    let s: f64 = caps[3].parse().ok()?;
    let frac: f64 = caps
        .get(4)
        .and_then(|m| format!("0.{}", m.as_str()).parse::<f64>().ok())
        .unwrap_or(0.0);
    let total = h * 3600.0 + m * 60.0 + s + frac;
    if total.is_finite() && total > 0.0 {
        Some(total)
    } else {
        None
    }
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

async fn get_download_lock(video_id: &str) -> Arc<AsyncMutex<()>> {
    {
        let r = DOWNLOAD_LOCKS.read().await;
        if let Some(l) = r.get(video_id) {
            return l.clone();
        }
    }
    let mut w = DOWNLOAD_LOCKS.write().await;
    w.entry(video_id.to_string())
        .or_insert_with(|| Arc::new(AsyncMutex::new(())))
        .clone()
}

struct ResolvedStream {
    url: String,
    headers: Vec<(String, String)>,
    content_len: Option<u64>,
    duration_sec: Option<f64>,
    available_at: Option<u64>,
}

fn ytdlp_cache_dir() -> PathBuf {
    let base = dirs::cache_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(std::env::temp_dir);
    base.join("LyricsViewer").join("ytdlp_cache")
}

/// Fast direct M4A stream resolver via `yt-dlp --print`:
/// - Uses `Stdio::null()` stdin + `kill_on_drop(true)` + strict 24s timeout so it NEVER hangs under launchers
/// - Prints only ~1.4 KB instead of ~200 KB full JSON
/// - Uses persistent `--cache-dir` + `--remote-components ejs:github` so YouTube `n`-challenge always succeeds
async fn resolve_direct_m4a_via_ytdlp(video_id: &str, client: Option<&str>) -> Option<ResolvedStream> {
    let watch_url = format!("https://www.youtube.com/watch?v={video_id}");
    let ytdlp_cache = ytdlp_cache_dir();
    let _ = tokio::fs::create_dir_all(&ytdlp_cache).await;

    let mut cmd = new_ytdlp_cmd().await;
    cmd.args([
        "--ignore-config",
        "--no-plugin-dirs",
        "--no-playlist",
        "--no-warnings",
        "--no-update",
        "--socket-timeout",
        "12",
        "--retries",
        "1",
        "--extractor-retries",
        "1",
        "--js-runtimes",
        "node",
        "--remote-components",
        "ejs:github",
        "--print",
        "%(duration)s|%(filesize,filesize_approx)s|%(available_at)s|%(http_headers)j|%(url)s",
        "--skip-download",
        "-f",
        "140/bestaudio[ext=m4a][protocol=https]",
    ]);
    cmd.arg("--cache-dir").arg(&ytdlp_cache);
    if let Some(c) = client {
        cmd.args([
            "--extractor-args",
            &format!("youtube:player_client={c};skip=hls,dash,translated_subs"),
        ]);
    } else {
        cmd.args([
            "--extractor-args",
            "youtube:skip=hls,dash,translated_subs",
        ]);
    }
    cmd.arg(&watch_url);

    let output = run_cmd_output_timeout(cmd, 24).await.ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout.lines().find(|l| l.contains("https://"))?.trim();
    let mut parts = line.splitn(5, '|');
    let duration_sec = parts
        .next()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|&d| d > 0.0);
    let content_len = parts
        .next()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .filter(|&n| n > 0);
    let available_at = parts.next().and_then(|s| s.trim().parse::<u64>().ok());
    let headers_json = parts.next().unwrap_or("{}");
    let url = parts.next()?.trim().to_string();
    if !url.starts_with("https://") {
        return None;
    }

    let mut headers = Vec::new();
    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(headers_json) {
        for (k, v) in map {
            if let Some(vs) = v.as_str() {
                if matches!(
                    k.to_ascii_lowercase().as_str(),
                    "user-agent" | "referer" | "origin" | "accept" | "accept-language"
                ) {
                    headers.push((k, vs.to_string()));
                }
            }
        }
    }

    Some(ResolvedStream {
        url,
        headers,
        content_len,
        duration_sec,
        available_at,
    })
}

/// Ultra-fast (~30ms) lossless container fixup (`m4a_dash` -> standard faststart `.m4a`)
/// so WebView2 `<audio>` plays and seeks cleanly with zero re-encoding.
async fn finalize_m4a_file(raw_tmp: &Path, target_m4a: &Path) -> Result<(), String> {
    if find_existing_tool_bin("ffmpeg").is_some() {
        let fixed_tmp = target_m4a.with_extension("fixed.m4a");
        let mut cmd = new_bg_cmd("ffmpeg");
        cmd.args(["-y", "-v", "error", "-i"]);
        cmd.arg(raw_tmp);
        cmd.args(["-c", "copy", "-movflags", "+faststart"]);
        cmd.arg(&fixed_tmp);

        if let Ok(out) = run_cmd_output_timeout(cmd, 15).await {
            if out.status.success() && fixed_tmp.exists() {
                let _ = tokio::fs::remove_file(raw_tmp).await;
                tokio::fs::rename(&fixed_tmp, target_m4a)
                    .await
                    .map_err(|e| format!("Rename fixed M4A error: {e}"))?;
                return Ok(());
            }
        }
        let _ = tokio::fs::remove_file(&fixed_tmp).await;
    }
    tokio::fs::rename(raw_tmp, target_m4a)
        .await
        .map_err(|e| format!("Rename M4A error: {e}"))?;
    Ok(())
}

/// Download a direct audio stream in parallel 512KB HTTP Range chunks (up to 6 concurrent connections).
/// - Respects YouTube's `available_at` activation timestamp (e.g. 3–5s when a skippable ad is present)
/// - Downloads at 25+ MB/s (~115ms for a full song!) and runs lossless ~30ms M4A faststart fixup.
async fn download_stream_parallel(
    stream: &ResolvedStream,
    target_m4a: &Path,
) -> Result<(), String> {
    // If YouTube specifies `available_at` in the near future (e.g. 1-10s ad wait), wait cleanly once
    // instead of firing premature 403s that could get rate-limited.
    if let Some(avail) = stream.available_at {
        if let Ok(now_dur) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            let now_ms = now_dur.as_millis() as u64;
            let avail_ms = avail.saturating_mul(1000).saturating_add(150);
            if avail_ms > now_ms {
                let wait_ms = (avail_ms - now_ms).min(12_000);
                tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            }
        }
    }

    let tmp = target_m4a.with_extension("m4a.part");

    if let Some(total) = stream.content_len.filter(|&n| n >= 64 * 1024 && n <= 120 * 1024 * 1024) {
        let chunk_size: u64 = 512 * 1024;
        let num_chunks = (total + chunk_size - 1) / chunk_size;
        let sem = Arc::new(tokio::sync::Semaphore::new(6));

        let futs = (0..num_chunks).map(|i| {
            let start = i * chunk_size;
            let end = ((i + 1) * chunk_size - 1).min(total - 1);
            let req_url = stream.url.clone();
            let hdrs = stream.headers.clone();
            let sem_ref = sem.clone();
            async move {
                let _permit = sem_ref.acquire().await.map_err(|e| format!("Sem error: {e}"))?;
                let mut last_err = String::new();
                let backoffs_ms = [400u64, 800, 1400, 2000, 2500];
                for attempt in 0..=backoffs_ms.len() {
                    let mut req = DOWNLOAD_CLIENT
                        .get(&req_url)
                        .header("Range", format!("bytes={start}-{end}"));
                    for (k, v) in &hdrs {
                        req = req.header(k.as_str(), v.as_str());
                    }
                    match req.send().await {
                        Ok(resp) if resp.status().is_success() => {
                            let bytes = resp.bytes().await.map_err(|e| format!("Read error: {e}"))?;
                            let expected = (end - start + 1) as usize;
                            if bytes.len() == expected {
                                return Ok::<Vec<u8>, String>(bytes.to_vec());
                            }
                            last_err = format!("Short chunk {start}-{end}: got {} of {expected}", bytes.len());
                        }
                        Ok(resp) => {
                            let code = resp.status();
                            last_err = format!("HTTP {code} on chunk {start}-{end}");
                            if code.as_u16() == 403 && attempt < backoffs_ms.len() {
                                tokio::time::sleep(Duration::from_millis(backoffs_ms[attempt])).await;
                                continue;
                            }
                        }
                        Err(e) => {
                            last_err = format!("HTTP chunk error: {e}");
                        }
                    }
                    if attempt < backoffs_ms.len() {
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                }
                Err(last_err)
            }
        });

        let parts = futures::future::try_join_all(futs).await?;
        let total_got: usize = parts.iter().map(|p| p.len()).sum();
        if total_got as u64 == total {
            let mut combined = Vec::with_capacity(total_got);
            for p in parts {
                combined.extend_from_slice(&p);
            }
            tokio::fs::write(&tmp, &combined)
                .await
                .map_err(|e| format!("Write error: {e}"))?;
            return finalize_m4a_file(&tmp, target_m4a).await;
        }
        return Err(format!("Size mismatch: got {total_got} expected {total}"));
    }

    // Fallback: chunked Range fetch when content_len is unknown
    let mut combined = Vec::new();
    let step: u64 = 512 * 1024;
    let mut offset: u64 = 0;
    loop {
        let end = offset + step - 1;
        let mut req = DOWNLOAD_CLIENT
            .get(&stream.url)
            .header("Range", format!("bytes={offset}-{end}"));
        for (k, v) in &stream.headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("Direct GET error: {e}"))?;
        if resp.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
            break;
        }
        if !resp.status().is_success() {
            return Err(format!("Direct HTTP {}", resp.status()));
        }
        let bytes = resp.bytes().await.map_err(|e| format!("Read error: {e}"))?;
        if bytes.is_empty() {
            break;
        }
        let got = bytes.len() as u64;
        combined.extend_from_slice(&bytes);
        offset += got;
        if got < step || combined.len() > 80 * 1024 * 1024 {
            break;
        }
    }
    if combined.len() < 4096 {
        return Err("Empty audio response".to_string());
    }
    tokio::fs::write(&tmp, &combined)
        .await
        .map_err(|e| format!("Write error: {e}"))?;
    finalize_m4a_file(&tmp, target_m4a).await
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
        let cache_key = format!("{}|{}", query.to_lowercase(), target_duration_sec.unwrap_or(0));
        let cached_pick = {
            let guard = QUERY_CACHE.read().await;
            guard.get(&cache_key).cloned()
        };
        if let Some(cached) = cached_pick {
            cached
        } else {
            let dlp_query = format!("{query} audio");
            let (ytm, dlp) = tokio::join!(
                search_ytm_innertube(&query),
                search_ytdlp_fallback(&dlp_query)
            );
            let mut candidates = if !ytm.is_empty() { ytm } else { dlp };
            if candidates.is_empty() {
                candidates = search_youtube_innertube(&query).await;
            }
            if candidates.is_empty() {
                return Err("Не удалось найти трек в YouTube Music".to_string());
            }

            let best = pick_best_candidate(&candidates, target_duration_sec)
                .ok_or_else(|| "Подходящий трек не найден".to_string())?;
            QUERY_CACHE.write().await.insert(cache_key, best.clone());
            best
        }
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
    let vid_for_dl = picked.video_id.clone();
    let dir_for_dl = dir.clone();

    let find_cached_audio = |cache_root: &Path, vid: &str| -> Option<PathBuf> {
        for ext in ["m4a", "webm", "opus", "mp3", "ogg"] {
            let p = cache_root.join(format!("{vid}.{ext}"));
            if p.is_file() {
                return Some(p);
            }
        }
        None
    };

    let audio_fut = async {
        let lock = get_download_lock(&vid_for_dl).await;
        let _guard = lock.lock().await;

        if let Some(existing) = find_cached_audio(&dir_for_dl, &vid_for_dl) {
            return Ok::<(PathBuf, Option<f64>), String>((existing, None));
        }

        // FAST PATH (~4.5s cold / ~0ms prefetched):
        // Single yt-dlp resolve with persistent player JS cache + 6x parallel 512KB Range download!
        // Works without ffmpeg or Node.js installed.
        if let Some(stream) = resolve_direct_m4a_via_ytdlp(&vid_for_dl, None).await {
            if download_stream_parallel(&stream, &target_m4a).await.is_ok() && target_m4a.exists() {
                return Ok((target_m4a.clone(), stream.duration_sec));
            }
        }

        // FALLBACK PATH: bundled yt-dlp direct download (no ffmpeg or Node.js required;
        // yt-dlp 2026+ uses visionos/default clients natively and handles CDN retries cleanly).
        let watch_url = format!("https://www.youtube.com/watch?v={}", vid_for_dl);
        let template = dir_for_dl.join(format!("{}.%(ext)s", vid_for_dl));
        let ffmpeg_bin = find_existing_tool_bin("ffmpeg");
        let has_ffmpeg = ffmpeg_bin.is_some();

        let mut strategies: Vec<&[&str]> = vec![
            &["--js-runtimes", "node", "--remote-components", "ejs:github", "-f", "140/bestaudio[ext=m4a]", "--retries", "3", "-N", "4"],
            &["--extractor-args", "youtube:player_client=visionos,web_safari", "-f", "140/bestaudio[ext=m4a]/bestaudio[ext=webm]/bestaudio", "--retries", "3"],
        ];
        if has_ffmpeg {
            strategies.push(&["--js-runtimes", "node", "--remote-components", "ejs:github", "-f", "140/bestaudio[ext=m4a]/bestaudio/best", "--extract-audio", "--audio-format", "m4a", "--audio-quality", "0", "-N", "4"]);
        } else {
            strategies.push(&["--js-runtimes", "node", "--remote-components", "ejs:github", "-f", "140/bestaudio[ext=m4a]/bestaudio[ext=webm]/bestaudio", "--retries", "3"]);
        }

        let ytdlp_cache = ytdlp_cache_dir();
        let _ = tokio::fs::create_dir_all(&ytdlp_cache).await;
        let mut last_err = String::new();
        for extra_args in strategies {
            let mut cmd = new_ytdlp_cmd().await;
            cmd.args(extra_args);
            if let Some(ref ff) = ffmpeg_bin {
                cmd.arg("--ffmpeg-location").arg(ff);
            }
            cmd.args(["--ignore-config", "--no-plugin-dirs", "--no-playlist", "--no-warnings", "--no-update", "--socket-timeout", "12"]);
            cmd.arg("--cache-dir").arg(&ytdlp_cache);
            cmd.arg("-o").arg(&template);
            cmd.arg(&watch_url);

            match run_cmd_output_timeout(cmd, 40).await {
                Ok(output) if output.status.success() => {
                    if let Some(found) = find_cached_audio(&dir_for_dl, &vid_for_dl) {
                        return Ok((found, None));
                    }
                    last_err = "yt-dlp завершился без аудиофайла".to_string();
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
                    last_err = e;
                }
            }
        }

        if let Some(found) = find_cached_audio(&dir_for_dl, &vid_for_dl) {
            return Ok((found, None));
        }
        Err(format!("Ошибка загрузки аудио: {last_err}"))
    };

    let (cover_opt, audio_res) = tokio::join!(cover_fut, audio_fut);
    let (audio_file, direct_dur) = audio_res?;

    let cached_dur = DURATION_CACHE.read().await.get(&picked.video_id).copied();
    let real_duration = if let Some(d) = cached_dur.or(direct_dur) {
        d
    } else {
        let probed = probe_audio_duration(&audio_file)
            .await
            .or(picked.duration_sec)
            .or_else(|| target_duration_sec.map(|d| d as f64))
            .unwrap_or(180.0);
        DURATION_CACHE.write().await.insert(picked.video_id.clone(), probed);
        probed
    };

    let stream_url = media_server
        .register_audio(&picked.video_id, audio_file.clone())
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
        file_path: audio_file.to_string_lossy().into_owned(),
        stream_url,
        cover_path,
        cover_url,
        source_kind: picked.source_kind,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn resolves_bundled_ytdlp() {
        let found = find_existing_tool_bin("yt-dlp").expect("Bundled yt-dlp binary should be found");
        assert!(found.is_file(), "Expected file at {found:?}");
        assert!(
            found.to_string_lossy().to_ascii_lowercase().contains("tools"),
            "Expected bundled tools/yt-dlp, got {found:?}"
        );
    }

    #[test]
    fn resolves_bundled_ffmpeg() {
        let found = find_existing_tool_bin("ffmpeg").expect("Bundled ffmpeg binary should be found");
        assert!(found.is_file(), "Expected file at {found:?}");
        assert!(
            found.to_string_lossy().to_ascii_lowercase().contains("tools"),
            "Expected bundled tools/ffmpeg, got {found:?}"
        );
    }

    #[tokio::test]
    #[ignore]
    async fn bench_search_audio_candidates() {
        let t0 = Instant::now();
        let res = search_audio_candidates("Michi Mochievee Kill V. Maim", "youtube_music").await;
        println!(
            "SEARCH CANDIDATES in {:?}: {} items -> {:?}",
            t0.elapsed(),
            res.len(),
            res.iter().take(3).map(|c| (&c.video_id, &c.title, c.duration_sec)).collect::<Vec<_>>()
        );
        assert!(!res.is_empty(), "Expected search candidates for Michi Mochievee Kill V. Maim");
    }

    #[tokio::test]
    #[ignore]
    async fn bench_direct_ytm_download() {
        for (label, vid) in [
            ("Grimes - Kill V. Maim", "Xi-V06al_h4"),
            ("zhanulka - ток (with 5s ad)", "in8yMqycOqI"),
        ] {
            let tmp_m4a = std::env::temp_dir().join(format!("lyrics_bench_{vid}.m4a"));
            let _ = std::fs::remove_file(&tmp_m4a);

            let t0 = Instant::now();
            let stream = resolve_direct_m4a_via_ytdlp(vid, None)
                .await
                .unwrap_or_else(|| panic!("yt-dlp fast M4A resolve failed for {label}"));
            let t_resolve = t0.elapsed();
            let t1 = Instant::now();
            download_stream_parallel(&stream, &tmp_m4a)
                .await
                .unwrap_or_else(|e| panic!("Parallel download failed for {label}: {e}"));
            let t_dl = t1.elapsed();
            let meta = std::fs::metadata(&tmp_m4a).unwrap();
            let probed = probe_audio_duration(&tmp_m4a).await;
            println!(
                "[{label}] Resolve={:?} | Download+Fixup={:?} | TOTAL={:?} | size={} bytes | dur={:?} | ffprobe={:?}",
                t_resolve,
                t_dl,
                t0.elapsed(),
                meta.len(),
                stream.duration_sec,
                probed
            );
            assert!(meta.len() > 1_000_000);
            assert!(probed.unwrap_or(0.0) > 100.0);
            let _ = std::fs::remove_file(&tmp_m4a);
        }
    }
}
