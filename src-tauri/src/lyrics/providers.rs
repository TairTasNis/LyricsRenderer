use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use once_cell::sync::Lazy;
use regex::Regex;
use reqwest::Client;
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::Mutex;
use url::Url;

use super::parsers::{
    is_instrumental_notice, parse_enhanced_lrc, parse_lrc, parse_plain_lyrics,
    parse_provider_lyrics, parse_ttml, strip_kugou_credits, words_from_runs, TimedRun,
};
use super::query::normalize_text;
use super::types::{LyricLine, LyricWord};

const USER_AGENT: &str = "BitChord/1.0 (LyricsViewer; +https://github.com/kushagrasinghx/BitChord)";

static HTTP_CLIENT: Lazy<Client> = Lazy::new(|| {
    Client::builder()
        .timeout(Duration::from_millis(6500))
        .connect_timeout(Duration::from_millis(3500))
        .user_agent(USER_AGENT)
        .build()
        .expect("Failed to create reqwest client")
});

static ISRC_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Z]{2}[A-Z0-9]{3}\d{7}$").unwrap());
static BRACKETED_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"[(\[][^)\]]*[)\]]").unwrap());
static ARTIST_SEP_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\s*(?:,|&|;|/|\s+and\s+|\s+x\s+|\s+with\s+|\s+feat\.?\s+|\s+ft\.?\s+)\s*")
        .unwrap()
});

static VERSION_WORDS: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    [
        "live",
        "remix",
        "remixed",
        "mix",
        "acoustic",
        "unplugged",
        "instrumental",
        "karaoke",
        "cappella",
        "acapella",
        "demo",
        "edit",
        "version",
        "cover",
        "sped",
        "slowed",
        "reverb",
        "nightcore",
        "lofi",
        "orchestral",
        "extended",
    ]
    .into_iter()
    .collect()
});

#[derive(Clone)]
pub struct SharedDocCache {
    map: Arc<Mutex<HashMap<String, Option<String>>>>,
}

impl SharedDocCache {
    pub fn new() -> Self {
        Self {
            map: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn get(&self, url: &str) -> Option<String> {
        {
            let guard = self.map.lock().await;
            if let Some(cached) = guard.get(url) {
                return cached.clone();
            }
        }
        let fetched = http_get(url, None, 6500).await;
        let mut guard = self.map.lock().await;
        guard.insert(url.to_string(), fetched.clone());
        fetched
    }
}

pub async fn http_get(url: &str, custom_ua: Option<&str>, timeout_ms: u64) -> Option<String> {
    let mut req = HTTP_CLIENT
        .get(url)
        .timeout(Duration::from_millis(timeout_ms))
        .header("Accept", "application/json, text/plain, application/xml, */*");
    if let Some(ua) = custom_ua {
        req = req.header("User-Agent", ua);
    }
    let resp = req.send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let text = resp.text().await.ok()?;
    (!text.trim().is_empty()).then_some(text)
}

#[derive(Clone)]
pub struct FetchContext {
    pub title: String,
    pub artist: String,
    pub duration_sec: Option<i64>,
    pub isrc: Option<String>,
    pub bini_hit: Option<BiniHit>,
    pub cache: SharedDocCache,
}

pub struct ProviderSuccess {
    pub lines: Vec<LyricLine>,
    pub format: String,
    pub raw: Option<String>,
    pub matched_title: Option<String>,
    pub matched_artist: Option<String>,
    pub matched_duration_sec: Option<i64>,
}

fn core_of(title: &str) -> String {
    let without = BRACKETED_RE.replace_all(title, " ");
    let before = without.split(" - ").next().unwrap_or(&without);
    let n = normalize_text(before);
    if n.is_empty() {
        normalize_text(title)
    } else {
        n
    }
}

fn version_of(title: &str) -> HashSet<String> {
    let mut extras = String::new();
    for m in BRACKETED_RE.find_iter(title) {
        extras.push_str(m.as_str());
        extras.push(' ');
    }
    if let Some(idx) = title.find(" - ") {
        extras.push_str(&title[idx + 3..]);
    }
    normalize_text(&extras)
        .split(' ')
        .filter(|w| VERSION_WORDS.contains(*w))
        .map(|s| s.to_string())
        .collect()
}

fn artists_of(artist: &str) -> HashSet<String> {
    ARTIST_SEP_RE
        .split(artist)
        .map(normalize_text)
        .filter(|s| !s.is_empty())
        .collect()
}

#[derive(Debug, Clone, Deserialize)]
pub struct LrcRedHit {
    pub isrc: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub duration: Option<f64>,
}

pub fn lrc_red_doc_url(isrc: &str) -> Option<String> {
    let clean = isrc.trim().to_uppercase();
    ISRC_RE
        .is_match(&clean)
        .then(|| format!("https://lrc.red/s/{}.ttml", clean))
}

fn pick_best_lrc_red<'a>(
    hits: &'a [LrcRedHit],
    title: &str,
    artist: &str,
    duration_sec: Option<i64>,
) -> Option<&'a LrcRedHit> {
    let wanted_title = core_of(title);
    let wanted_ver = version_of(title);
    let wanted_artists = artists_of(artist);

    let dist = |h: &LrcRedHit| -> f64 {
        match (duration_sec, h.duration) {
            (Some(d), Some(hd)) => (hd - d as f64).abs(),
            _ => 0.0,
        }
    };

    let mut matching: Vec<&LrcRedHit> = hits
        .iter()
        .filter(|hit| {
            let Some(ref name) = hit.title else { return false };
            let Some(ref isrc) = hit.isrc else { return false };
            if lrc_red_doc_url(isrc).is_none() {
                return false;
            }
            let hc = core_of(name);
            let title_ok = hc == wanted_title
                || (artist.is_empty() && (hc.contains(&wanted_title) || wanted_title.contains(&hc)));
            if !title_ok {
                return false;
            }
            if version_of(name) != wanted_ver {
                return false;
            }
            if !wanted_artists.is_empty() {
                let ha = artists_of(hit.artist.as_deref().unwrap_or(""));
                if !ha.iter().any(|a| wanted_artists.contains(a)) {
                    return false;
                }
            }
            if let (Some(d), Some(hd)) = (duration_sec, hit.duration) {
                if (hd - d as f64).abs() > 4.0 {
                    return false;
                }
            }
            true
        })
        .collect();

    matching.sort_by(|a, b| dist(a).partial_cmp(&dist(b)).unwrap_or(std::cmp::Ordering::Equal));
    matching.into_iter().next()
}

// ============================================================================
// 1. lrc.red (BitChord)
// ============================================================================
pub async fn fetch_lrc_red(ctx: &FetchContext) -> Option<ProviderSuccess> {
    if let Some(ref isrc) = ctx.isrc {
        if let Some(url) = lrc_red_doc_url(isrc) {
            if let Some(ttml) = ctx.cache.get(&url).await {
                let lines = parse_ttml(&ttml);
                if !lines.is_empty() && !is_instrumental_notice(&lines) {
                    return Some(ProviderSuccess {
                        lines,
                        format: "TTML".to_string(),
                        raw: Some(ttml),
                        matched_title: ctx
                            .bini_hit
                            .as_ref()
                            .and_then(|h| h.track_name.clone())
                            .or_else(|| Some(ctx.title.clone())),
                        matched_artist: ctx
                            .bini_hit
                            .as_ref()
                            .and_then(|h| h.artist_name.clone())
                            .or_else(|| (!ctx.artist.is_empty()).then(|| ctx.artist.clone())),
                        matched_duration_sec: ctx.bini_hit.as_ref().and_then(|h| h.duration),
                    });
                }
            }
        }
    }

    let q = format!("{} {}", ctx.title, ctx.artist).trim().to_string();
    if q.is_empty() {
        return None;
    }
    let mut url = Url::parse("https://lrc.red/search.json").ok()?;
    url.query_pairs_mut().append_pair("q", &q);
    let body = http_get(url.as_str(), None, 6000).await?;

    #[derive(Deserialize)]
    struct Resp {
        hits: Option<Vec<LrcRedHit>>,
    }
    let hits = serde_json::from_str::<Resp>(&body).ok()?.hits?;
    let best = pick_best_lrc_red(&hits, &ctx.title, &ctx.artist, ctx.duration_sec)?;
    let doc_url = lrc_red_doc_url(best.isrc.as_deref()?)?;
    let ttml = ctx.cache.get(&doc_url).await?;
    let lines = parse_ttml(&ttml);
    if lines.is_empty() || is_instrumental_notice(&lines) {
        return None;
    }

    Some(ProviderSuccess {
        lines,
        format: "TTML".to_string(),
        raw: Some(ttml),
        matched_title: best.title.clone(),
        matched_artist: best.artist.clone(),
        matched_duration_sec: best.duration.map(|d| d.round() as i64),
    })
}

// ============================================================================
// 2. BiniLyrics (BitChord — also ISRC pre-identifier)
// ============================================================================
#[derive(Debug, Clone, Deserialize)]
pub struct BiniHit {
    pub track_name: Option<String>,
    pub artist_name: Option<String>,
    pub duration: Option<i64>,
    pub isrc: Option<String>,
    #[serde(rename = "lyricsUrl")]
    pub lyrics_url: Option<String>,
}

pub async fn identify_bini_lyrics(
    title: &str,
    artist: &str,
    duration_sec: Option<i64>,
    timeout_ms: u64,
) -> Option<BiniHit> {
    if title.is_empty() {
        return None;
    }
    let mut url = Url::parse("https://lyrics-api.binimum.org/").ok()?;
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("track", title);
        if !artist.is_empty() {
            qp.append_pair("artist", artist);
        }
        if let Some(d) = duration_sec {
            if d > 0 {
                qp.append_pair("duration", &d.to_string());
            }
        }
    }
    let body = http_get(url.as_str(), None, timeout_ms).await?;

    #[derive(Deserialize)]
    struct Resp {
        results: Option<Vec<BiniHit>>,
    }
    let results = serde_json::from_str::<Resp>(&body).ok()?.results?;
    if results.is_empty() {
        return None;
    }
    let as_lrc: Vec<LrcRedHit> = results
        .iter()
        .map(|r| LrcRedHit {
            isrc: r.isrc.clone(),
            title: r.track_name.clone(),
            artist: r.artist_name.clone(),
            duration: r.duration.map(|d| d as f64),
        })
        .collect();
    if let Some(matched) = pick_best_lrc_red(&as_lrc, title, artist, duration_sec) {
        if let Some(found) = results.iter().find(|r| r.isrc == matched.isrc) {
            return Some(found.clone());
        }
    }
    results.into_iter().next()
}

pub async fn fetch_bini_lyrics(ctx: &FetchContext) -> Option<ProviderSuccess> {
    let hit = match &ctx.bini_hit {
        Some(h) => h.clone(),
        None => identify_bini_lyrics(&ctx.title, &ctx.artist, ctx.duration_sec, 6000).await?,
    };
    let doc_url = hit.lyrics_url.as_deref()?;
    if doc_url.is_empty() {
        return None;
    }
    let ttml = ctx.cache.get(doc_url).await?;
    let lines = parse_ttml(&ttml);
    if lines.is_empty() || is_instrumental_notice(&lines) {
        return None;
    }
    Some(ProviderSuccess {
        lines,
        format: "TTML".to_string(),
        raw: Some(ttml),
        matched_title: hit.track_name,
        matched_artist: hit.artist_name,
        matched_duration_sec: hit.duration,
    })
}

// ============================================================================
// 3 & 4. BetterLyrics & BetterLyrics Portato
// ============================================================================
async fn fetch_better_endpoint(endpoint: &str, ctx: &FetchContext) -> Option<ProviderSuccess> {
    if ctx.title.is_empty() {
        return None;
    }
    let mut url = Url::parse(endpoint).ok()?;
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("s", &ctx.title);
        if !ctx.artist.is_empty() {
            qp.append_pair("a", &ctx.artist);
        }
        if let Some(d) = ctx.duration_sec {
            if d > 0 {
                qp.append_pair("d", &d.to_string());
            }
        }
    }
    let body = http_get(url.as_str(), None, 6000).await?;
    let (lines, format, unwrapped) = parse_provider_lyrics(&body)?;
    if is_instrumental_notice(&lines) {
        return None;
    }
    Some(ProviderSuccess {
        lines,
        format,
        raw: Some(unwrapped),
        matched_title: Some(ctx.title.clone()),
        matched_artist: (!ctx.artist.is_empty()).then(|| ctx.artist.clone()),
        matched_duration_sec: ctx.duration_sec,
    })
}

pub async fn fetch_better_lyrics(ctx: &FetchContext) -> Option<ProviderSuccess> {
    fetch_better_endpoint("https://lyrics-api.boidu.dev/getLyrics", ctx).await
}

pub async fn fetch_better_lyrics_portato(ctx: &FetchContext) -> Option<ProviderSuccess> {
    fetch_better_endpoint("https://lyrics-api.boidu.dev/qq/getLyrics", ctx).await
}

// ============================================================================
// 5. LyricsPlus / YouLy+ (6-mirror race)
// ============================================================================
const LYRICS_PLUS_MIRRORS: &[&str] = &[
    "https://lyricsplus.prjktla.my.id",
    "https://lyricsplus.atomix.one",
    "https://lyricsplus.binimum.org",
    "https://lyricsplus.prjktla.workers.dev",
    "https://lyricsplus-seven.vercel.app",
    "https://lyrics-plus-backend.vercel.app",
];

fn parse_lyrics_plus_json(body: &str) -> Option<Vec<LyricLine>> {
    let val: Value = serde_json::from_str(body).ok()?;
    let arr = val.get("lyrics")?.as_array()?;
    let mut lines = Vec::new();

    for item in arr {
        let Some(time) = item.get("time").and_then(|v| v.as_i64()) else {
            continue;
        };
        let duration = item.get("duration").and_then(|v| v.as_i64());
        let mut main_runs: Vec<TimedRun> = Vec::new();
        let mut bg_runs: Vec<TimedRun> = Vec::new();
        if let Some(syls) = item.get("syllabus").and_then(|v| v.as_array()) {
            for s in syls {
                let Some(t) = s.get("time").and_then(|v| v.as_i64()) else { continue };
                let Some(text) = s.get("text").and_then(|v| v.as_str()) else { continue };
                let d = s.get("duration").and_then(|v| v.as_i64()).unwrap_or(0);
                let is_bg = s
                    .get("isBackground")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let run = TimedRun {
                    start_ms: t,
                    end_ms: t + d,
                    text: text.to_string(),
                };
                if is_bg {
                    bg_runs.push(run);
                } else {
                    main_runs.push(run);
                }
            }
        }

        let words = words_from_runs(&main_runs);
        let bg_words = words_from_runs(&bg_runs);
        let background = if !bg_words.is_empty() {
            Some(Box::new(LyricLine {
                time_ms: bg_words[0].start_ms,
                end_ms: bg_words.last().map(|w| w.end_ms),
                text: bg_words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
                words: bg_words,
                background: None,
                alignment: None,
                romanization: None,
                translation: None,
            }))
        } else {
            None
        };
        let romanization = item
            .get("romanized")
            .or_else(|| item.get("transliteration"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let is_end = item
            .get("element")
            .map(|el| {
                if let Some(a) = el.as_array() {
                    a.iter()
                        .any(|x| matches!(x.as_str(), Some("opposite") | Some("right")))
                } else {
                    el.get("singer").and_then(|s| s.as_str()) == Some("v2")
                }
            })
            .unwrap_or(false);
        let alignment = if is_end { "end" } else { "start" }.to_string();

        if !words.is_empty() {
            lines.push(LyricLine {
                time_ms: time.min(words[0].start_ms),
                end_ms: words.last().map(|w| w.end_ms),
                text: words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
                words,
                background,
                alignment: Some(alignment),
                romanization,
                translation: None,
            });
        } else if let Some(bg_line) = background {
            lines.push(LyricLine {
                time_ms: time.min(bg_line.time_ms),
                end_ms: bg_line.end_ms,
                text: format!("({})", bg_line.text),
                words: Vec::new(),
                background: Some(bg_line),
                alignment: Some(alignment),
                romanization,
                translation: None,
            });
        } else if let Some(txt) = item.get("text").and_then(|v| v.as_str()) {
            let trimmed = txt.trim();
            if !trimmed.is_empty() {
                lines.push(LyricLine {
                    time_ms: time,
                    end_ms: duration.filter(|&d| d > 0).map(|d| time + d),
                    text: trimmed.to_string(),
                    words: Vec::new(),
                    background: None,
                    alignment: Some(alignment),
                    romanization,
                    translation: None,
                });
            }
        }
    }

    lines.sort_by_key(|l| l.time_ms);
    (!lines.is_empty()).then_some(lines)
}

pub async fn fetch_lyrics_plus(ctx: &FetchContext) -> Option<ProviderSuccess> {
    if ctx.title.is_empty() {
        return None;
    }
    let futs = LYRICS_PLUS_MIRRORS.iter().map(|host| {
        let title = ctx.title.clone();
        let artist = ctx.artist.clone();
        let duration = ctx.duration_sec;
        let isrc = ctx.isrc.clone();
        async move {
            let mut url = Url::parse(&format!("{}/v2/lyrics/get", host)).ok()?;
            {
                let mut qp = url.query_pairs_mut();
                qp.append_pair("title", &title);
                if !artist.is_empty() {
                    qp.append_pair("artist", &artist);
                }
                if let Some(d) = duration {
                    if d > 0 {
                        qp.append_pair("duration", &d.to_string());
                    }
                }
                if let Some(ref i) = isrc {
                    if !i.is_empty() {
                        qp.append_pair("isrc", i);
                    }
                }
            }
            let body = http_get(url.as_str(), None, 5000).await?;
            let lines = parse_lyrics_plus_json(&body)?;
            if is_instrumental_notice(&lines) {
                return None;
            }
            Some(ProviderSuccess {
                lines,
                format: "KPoe JSON".to_string(),
                raw: Some(body),
                matched_title: Some(title),
                matched_artist: (!artist.is_empty()).then_some(artist),
                matched_duration_sec: duration,
            })
        }
    });

    let results = futures::future::join_all(futs).await;
    results.into_iter().flatten().next()
}

// ============================================================================
// 6. Paxsenix (EchoMusic)
// ============================================================================
pub async fn fetch_paxsenix(ctx: &FetchContext) -> Option<ProviderSuccess> {
    if ctx.title.is_empty() {
        return None;
    }
    let queries = if !ctx.artist.is_empty() {
        vec![format!("{} {}", ctx.title, ctx.artist), ctx.title.clone()]
    } else {
        vec![ctx.title.clone()]
    };

    let mut tracks: Vec<Value> = Vec::new();
    for q in queries {
        let mut url = Url::parse("https://lyrics.paxsenix.org/apple-music/search").ok()?;
        url.query_pairs_mut().append_pair("q", &q);
        if let Some(body) = http_get(url.as_str(), Some("echomusic/1.0"), 4500).await {
            if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&body) {
                if !arr.is_empty() {
                    tracks = arr;
                    break;
                }
            }
        }
    }
    if tracks.is_empty() {
        return None;
    }

    let dur_ms = ctx.duration_sec.map(|d| d * 1000);
    let clean_title = normalize_text(&BRACKETED_RE.replace_all(&ctx.title, " "));
    let clean_artist = normalize_text(&ctx.artist);
    let target_mixed = ctx.title.to_lowercase().contains("mixed");
    let target_remix = ctx.title.to_lowercase().contains("remix");

    let mut scored: Vec<(String, String, String, Option<i64>, i32)> = tracks
        .iter()
        .filter_map(|t| {
            let id = t.get("id").and_then(|v| {
                v.as_str()
                    .map(|s| s.to_string())
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            })?;
            let name = t
                .get("songName")
                .or_else(|| t.get("trackName"))
                .or_else(|| t.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let artist = t
                .get("artistName")
                .or_else(|| t.get("artist"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let tdur = t.get("duration").and_then(|v| v.as_i64());

            let mut score = 0;
            if let (Some(want), Some(got)) = (dur_ms, tdur) {
                let diff = (got - want).abs();
                if diff <= 2000 {
                    score += 100;
                } else if diff <= 5000 {
                    score += 50;
                } else if diff <= 10000 {
                    score += 10;
                } else {
                    score -= 50;
                }
            }
            let rt = normalize_text(&BRACKETED_RE.replace_all(&name, " "));
            if rt == clean_title {
                score += 80;
            } else if rt.contains(&clean_title) || clean_title.contains(&rt) {
                score += 40;
            }
            if name.to_lowercase().contains("mixed") && !target_mixed {
                score -= 60;
            }
            if name.to_lowercase().contains("remix") && !target_remix {
                score -= 40;
            }
            if !clean_artist.is_empty() {
                let ra = normalize_text(&artist);
                if ra.contains(&clean_artist) || clean_artist.contains(&ra) {
                    score += 50;
                } else if clean_artist
                    .split(' ')
                    .filter(|w| w.len() > 2)
                    .any(|w| ra.contains(w))
                {
                    score += 25;
                }
            }
            Some((id, name, artist, tdur.map(|d| (d as f64 / 1000.0).round() as i64), score))
        })
        .collect();

    scored.sort_by(|a, b| b.4.cmp(&a.4));
    let candidates: Vec<_> = scored.into_iter().take(3).collect();

    let futs = candidates.into_iter().map(|(id, name, artist, dur, _)| async move {
        let mut url = Url::parse("https://lyrics.paxsenix.org/apple-music/lyrics").ok()?;
        url.query_pairs_mut().append_pair("id", &id);
        let body = http_get(url.as_str(), Some("echomusic/1.0"), 5000).await?;
        let data: Value = serde_json::from_str(&body).ok()?;

        if let Some(ttml) = data.get("ttmlContent").and_then(|v| v.as_str()) {
            let lines = parse_ttml(ttml);
            if !lines.is_empty() && !is_instrumental_notice(&lines) {
                return Some(ProviderSuccess {
                    lines,
                    format: "TTML".to_string(),
                    raw: Some(ttml.to_string()),
                    matched_title: Some(name),
                    matched_artist: Some(artist),
                    matched_duration_sec: dur,
                });
            }
        }
        let elrc = data
            .get("elrcMultiPerson")
            .or_else(|| data.get("elrc"))
            .and_then(|v| v.as_str());
        if let Some(e) = elrc {
            let enh = parse_enhanced_lrc(e);
            let lines = if !enh.is_empty() { enh } else { parse_lrc(e) };
            if !lines.is_empty() && !is_instrumental_notice(&lines) {
                let is_word = lines.iter().any(|l| !l.words.is_empty());
                return Some(ProviderSuccess {
                    lines,
                    format: if is_word { "Enhanced LRC" } else { "LRC" }.to_string(),
                    raw: Some(e.to_string()),
                    matched_title: Some(name),
                    matched_artist: Some(artist),
                    matched_duration_sec: dur,
                });
            }
        }
        if let Some(arr) = data.get("content").and_then(|v| v.as_array()) {
            let is_syl = data.get("type").and_then(|v| v.as_str()) == Some("Syllable");
            let mut lines = Vec::new();
            for row in arr {
                let row_ts = row.get("timestamp").and_then(|v| v.as_i64()).unwrap_or(0);
                let words: Vec<LyricWord> = row
                    .get("text")
                    .and_then(|v| v.as_array())
                    .map(|ws| {
                        ws.iter()
                            .filter_map(|w| {
                                let txt = w.get("text")?.as_str()?.trim();
                                if txt.is_empty() {
                                    return None;
                                }
                                let s = w.get("timestamp").and_then(|v| v.as_i64()).unwrap_or(row_ts);
                                let e = w.get("endtime").and_then(|v| v.as_i64()).unwrap_or(s);
                                Some(LyricWord {
                                    start_ms: s,
                                    end_ms: e.max(s),
                                    text: txt.to_string(),
                                    syllables: None,
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if !words.is_empty() {
                    let text = words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
                    let end = words.last().map(|w| w.end_ms);
                    lines.push(LyricLine {
                        time_ms: row_ts,
                        end_ms: end,
                        text,
                        words: if is_syl { words } else { Vec::new() },
                        background: None,
                        alignment: Some("start".to_string()),
                        romanization: None,
                translation: None,
                    });
                }
            }
            if !lines.is_empty() && !is_instrumental_notice(&lines) {
                return Some(ProviderSuccess {
                    lines,
                    format: "Paxsenix JSON".to_string(),
                    raw: Some(body),
                    matched_title: Some(name),
                    matched_artist: Some(artist),
                    matched_duration_sec: dur,
                });
            }
        }
        if let Some(plain) = data.get("plain").and_then(|v| v.as_str()) {
            let lines = parse_plain_lyrics(plain);
            if !lines.is_empty() {
                return Some(ProviderSuccess {
                    lines,
                    format: "Plain".to_string(),
                    raw: Some(plain.to_string()),
                    matched_title: Some(name),
                    matched_artist: Some(artist),
                    matched_duration_sec: dur,
                });
            }
        }
        None
    });

    let results: Vec<ProviderSuccess> = futures::future::join_all(futs)
        .await
        .into_iter()
        .flatten()
        .collect();
    if let Some(word) = results.iter().position(|r| r.lines.iter().any(|l| !l.words.is_empty())) {
        Some(results.into_iter().nth(word).unwrap())
    } else {
        results.into_iter().next()
    }
}

// ============================================================================
// 7. Unison (BitChord + EchoMusic)
// ============================================================================
pub async fn fetch_unison(ctx: &FetchContext) -> Option<ProviderSuccess> {
    if ctx.title.is_empty() {
        return None;
    }
    let mut url = Url::parse("https://unison.boidu.dev/lyrics").ok()?;
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("song", &ctx.title);
        if !ctx.artist.is_empty() {
            qp.append_pair("artist", &ctx.artist);
        }
        if let Some(d) = ctx.duration_sec {
            if d > 0 {
                qp.append_pair("duration", &d.to_string());
            }
        }
    }
    let body = http_get(url.as_str(), None, 6000).await?;
    let val: Value = serde_json::from_str(&body).ok()?;
    if val.get("success").and_then(|v| v.as_bool()) != Some(true) {
        return None;
    }
    let data = val.get("data")?;
    let lyrics_text = data.get("lyrics")?.as_str()?;
    let fmt = data.get("format").and_then(|v| v.as_str()).unwrap_or("");
    let sync = data.get("syncType").and_then(|v| v.as_str()).unwrap_or("");

    let (lines, format) = if fmt.eq_ignore_ascii_case("ttml") {
        (parse_ttml(lyrics_text), "TTML".to_string())
    } else if sync.eq_ignore_ascii_case("plain") {
        (parse_plain_lyrics(lyrics_text), "Plain".to_string())
    } else {
        let enh = parse_enhanced_lrc(lyrics_text);
        if !enh.is_empty() {
            (enh, "Enhanced LRC".to_string())
        } else {
            (parse_lrc(lyrics_text), "LRC".to_string())
        }
    };

    if lines.is_empty() || is_instrumental_notice(&lines) {
        return None;
    }
    Some(ProviderSuccess {
        lines,
        format,
        raw: Some(lyrics_text.to_string()),
        matched_title: data.get("song").and_then(|v| v.as_str()).map(|s| s.to_string()),
        matched_artist: data.get("artist").and_then(|v| v.as_str()).map(|s| s.to_string()),
        matched_duration_sec: ctx.duration_sec,
    })
}

// ============================================================================
// 8. LRCLIB (BitChord + EchoMusic)
// ============================================================================
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcLibItem {
    pub track_name: Option<String>,
    pub artist_name: Option<String>,
    pub duration: Option<f64>,
    pub synced_lyrics: Option<String>,
    pub plain_lyrics: Option<String>,
}

pub async fn search_lrclib_top(
    title: &str,
    artist: &str,
    duration_sec: Option<i64>,
) -> Option<LrcLibItem> {
    let mut url = Url::parse("https://lrclib.net/api/search").ok()?;
    {
        let mut qp = url.query_pairs_mut();
        if !title.is_empty() && !artist.is_empty() {
            qp.append_pair("track_name", title);
            qp.append_pair("artist_name", artist);
        } else {
            let q = format!("{} {}", title, artist).trim().to_string();
            qp.append_pair("q", &q);
        }
    }
    let body = http_get(url.as_str(), None, 4500).await?;
    let arr: Vec<LrcLibItem> = serde_json::from_str(&body).ok()?;
    let with_synced: Vec<LrcLibItem> = arr
        .iter()
        .filter(|x| {
            x.synced_lyrics
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
        })
        .cloned()
        .collect();
    let mut pool = if !with_synced.is_empty() {
        with_synced
    } else {
        arr.into_iter()
            .filter(|x| {
                x.plain_lyrics
                    .as_deref()
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
            })
            .collect()
    };
    if pool.is_empty() {
        return None;
    }
    if let Some(d) = duration_sec {
        pool.sort_by(|a, b| {
            let da = (a.duration.unwrap_or(0.0) - d as f64).abs();
            let db = (b.duration.unwrap_or(0.0) - d as f64).abs();
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        });
    }
    pool.into_iter().next()
}

pub async fn fetch_lrclib(ctx: &FetchContext) -> Option<ProviderSuccess> {
    if ctx.title.is_empty() && ctx.artist.is_empty() {
        return None;
    }
    let mut matched: Option<LrcLibItem> = None;

    if !ctx.title.is_empty() && !ctx.artist.is_empty() {
        if let Some(d) = ctx.duration_sec {
            let mut url = Url::parse("https://lrclib.net/api/get").ok()?;
            url.query_pairs_mut()
                .append_pair("track_name", &ctx.title)
                .append_pair("artist_name", &ctx.artist)
                .append_pair("duration", &d.to_string());
            if let Some(body) = http_get(url.as_str(), None, 5000).await {
                if let Ok(item) = serde_json::from_str::<LrcLibItem>(&body) {
                    if item.synced_lyrics.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false)
                        || item.plain_lyrics.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false)
                    {
                        matched = Some(item);
                    }
                }
            }
        }
    }

    if matched.is_none() {
        matched = search_lrclib_top(&ctx.title, &ctx.artist, ctx.duration_sec).await;
    }
    let item = matched?;

    if let Some(ref synced) = item.synced_lyrics {
        if !synced.trim().is_empty() {
            let lines = parse_lrc(synced);
            if !lines.is_empty() && !is_instrumental_notice(&lines) {
                return Some(ProviderSuccess {
                    lines,
                    format: "LRC".to_string(),
                    raw: Some(synced.clone()),
                    matched_title: item.track_name,
                    matched_artist: item.artist_name,
                    matched_duration_sec: item.duration.map(|d| d.round() as i64),
                });
            }
        }
    }
    if let Some(ref plain) = item.plain_lyrics {
        if !plain.trim().is_empty() {
            let lines = parse_plain_lyrics(plain);
            if !lines.is_empty() && !is_instrumental_notice(&lines) {
                return Some(ProviderSuccess {
                    lines,
                    format: "Plain".to_string(),
                    raw: Some(plain.clone()),
                    matched_title: item.track_name,
                    matched_artist: item.artist_name,
                    matched_duration_sec: item.duration.map(|d| d.round() as i64),
                });
            }
        }
    }
    None
}

// ============================================================================
// 9. KuGou (BitChord + EchoMusic)
// ============================================================================
pub async fn fetch_kugou(ctx: &FetchContext) -> Option<ProviderSuccess> {
    if ctx.title.is_empty() {
        return None;
    }
    let clean_part = |s: &str| {
        let r = BRACKETED_RE.replace_all(s, "").trim().to_string();
        if r.is_empty() { s.to_string() } else { r }
    };
    let keyword = if !ctx.artist.is_empty() {
        format!("{} - {}", clean_part(&ctx.title), clean_part(&ctx.artist))
    } else {
        clean_part(&ctx.title)
    };
    let seconds = ctx.duration_sec.unwrap_or(-1);

    let mut candidate: Option<(String, String)> = None;

    if let Ok(mut song_url) = Url::parse("https://mobileservice.kugou.com/api/v3/search/song") {
        song_url
            .query_pairs_mut()
            .append_pair("version", "9108")
            .append_pair("plat", "0")
            .append_pair("pagesize", "8")
            .append_pair("showtype", "0")
            .append_pair("keyword", &keyword);
        if let Some(song_body) = http_get(song_url.as_str(), None, 4500).await {
            if let Ok(val) = serde_json::from_str::<Value>(&song_body) {
                if let Some(info) = val.pointer("/data/info").and_then(|v| v.as_array()) {
                    let mut items: Vec<(String, i64)> = info
                        .iter()
                        .filter_map(|x| {
                            let h = x.get("hash")?.as_str()?.to_string();
                            let d = x.get("duration").and_then(|v| v.as_i64()).unwrap_or(-1);
                            if seconds <= 0 || (d - seconds).abs() <= 8 {
                                Some((h, d))
                            } else {
                                None
                            }
                        })
                        .collect();
                    items.sort_by_key(|(_, d)| (d - seconds).abs());
                    for (hash, _) in items.into_iter().take(3) {
                        let mut lrc_url = Url::parse("https://lyrics.kugou.com/search").ok()?;
                        lrc_url
                            .query_pairs_mut()
                            .append_pair("ver", "1")
                            .append_pair("man", "yes")
                            .append_pair("client", "pc")
                            .append_pair("hash", &hash);
                        if let Some(b) = http_get(lrc_url.as_str(), None, 4000).await {
                            if let Ok(v) = serde_json::from_str::<Value>(&b) {
                                if let Some(first) =
                                    v.get("candidates").and_then(|c| c.as_array()).and_then(|a| a.first())
                                {
                                    if let (Some(id), Some(key)) = (
                                        first.get("id").and_then(|x| x.as_str()),
                                        first.get("accesskey").and_then(|x| x.as_str()),
                                    ) {
                                        candidate = Some((id.to_string(), key.to_string()));
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if candidate.is_none() {
        let mut lrc_url = Url::parse("https://lyrics.kugou.com/search").ok()?;
        {
            let mut qp = lrc_url.query_pairs_mut();
            qp.append_pair("ver", "1")
                .append_pair("man", "yes")
                .append_pair("client", "pc")
                .append_pair("keyword", &keyword);
            if seconds > 0 {
                qp.append_pair("duration", &(seconds * 1000).to_string());
            }
        }
        if let Some(b) = http_get(lrc_url.as_str(), None, 4000).await {
            if let Ok(v) = serde_json::from_str::<Value>(&b) {
                if let Some(first) =
                    v.get("candidates").and_then(|c| c.as_array()).and_then(|a| a.first())
                {
                    if let (Some(id), Some(key)) = (
                        first.get("id").and_then(|x| x.as_str()),
                        first.get("accesskey").and_then(|x| x.as_str()),
                    ) {
                        candidate = Some((id.to_string(), key.to_string()));
                    }
                }
            }
        }
    }

    let (id, accesskey) = candidate?;
    let mut dl_url = Url::parse("https://lyrics.kugou.com/download").ok()?;
    dl_url
        .query_pairs_mut()
        .append_pair("fmt", "lrc")
        .append_pair("charset", "utf8")
        .append_pair("client", "pc")
        .append_pair("ver", "1")
        .append_pair("id", &id)
        .append_pair("accesskey", &accesskey);

    let dl_body = http_get(dl_url.as_str(), None, 4500).await?;
    let val: Value = serde_json::from_str(&dl_body).ok()?;
    let b64 = val.get("content")?.as_str()?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let decoded = String::from_utf8(bytes).ok()?;
    let stripped = strip_kugou_credits(&decoded);
    let lines = parse_lrc(&stripped);
    if lines.is_empty() || is_instrumental_notice(&lines) {
        return None;
    }

    Some(ProviderSuccess {
        lines,
        format: "LRC".to_string(),
        raw: Some(stripped),
        matched_title: Some(ctx.title.clone()),
        matched_artist: (!ctx.artist.is_empty()).then(|| ctx.artist.clone()),
        matched_duration_sec: ctx.duration_sec,
    })
}
