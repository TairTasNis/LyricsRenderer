use std::time::Instant;

use super::parsers::classify_sync_type;
use super::providers::{
    fetch_better_lyrics, fetch_better_lyrics_portato, fetch_bini_lyrics, fetch_kugou,
    fetch_lrc_red, fetch_lrclib, fetch_lyrics_plus, fetch_paxsenix, fetch_unison,
    identify_bini_lyrics, search_lrclib_top, BiniHit, FetchContext, ProviderSuccess,
    SharedDocCache,
};
use super::query::parse_search_input;
use super::types::{ProviderResult, ResolvedMeta, SearchLyricsResponse, SyncType};

struct ProviderDef {
    id: &'static str,
    name: &'static str,
    origin: &'static str,
    supports_word_sync: bool,
    order: usize,
}

const DEFS: &[ProviderDef] = &[
    ProviderDef { id: "lrc_red", name: "lrc.red", origin: "BitChord", supports_word_sync: true, order: 0 },
    ProviderDef { id: "bini_lyrics", name: "BiniLyrics", origin: "BitChord", supports_word_sync: true, order: 1 },
    ProviderDef { id: "better_lyrics", name: "BetterLyrics", origin: "Both", supports_word_sync: true, order: 2 },
    ProviderDef { id: "better_lyrics_portato", name: "BetterLyrics Portato", origin: "BitChord", supports_word_sync: true, order: 3 },
    ProviderDef { id: "lyrics_plus", name: "LyricsPlus / YouLy+", origin: "Both", supports_word_sync: true, order: 4 },
    ProviderDef { id: "paxsenix", name: "Paxsenix", origin: "EchoMusic", supports_word_sync: true, order: 5 },
    ProviderDef { id: "unison", name: "Unison", origin: "Both", supports_word_sync: true, order: 6 },
    ProviderDef { id: "lrclib", name: "LRCLIB", origin: "Both", supports_word_sync: false, order: 7 },
    ProviderDef { id: "kugou", name: "KuGou", origin: "Both", supports_word_sync: false, order: 8 },
];

fn wrap_result(def: &ProviderDef, latency_ms: u64, res: Option<ProviderSuccess>) -> (usize, ProviderResult) {
    match res {
        Some(ok) if !ok.lines.is_empty() => {
            let sync_type = classify_sync_type(&ok.lines);
            let line_count = ok.lines.len();
            let word_count = ok.lines.iter().map(|l| l.words.len()).sum();
            (
                def.order,
                ProviderResult {
                    id: def.id.to_string(),
                    name: def.name.to_string(),
                    origin: def.origin.to_string(),
                    supports_word_sync: def.supports_word_sync,
                    status: "found".to_string(),
                    sync_type,
                    latency_ms,
                    line_count,
                    word_count,
                    matched_title: ok.matched_title,
                    matched_artist: ok.matched_artist,
                    matched_duration_sec: ok.matched_duration_sec,
                    format: Some(ok.format),
                    raw: ok.raw,
                    lines: ok.lines,
                    error: None,
                },
            )
        }
        _ => (
            def.order,
            ProviderResult {
                id: def.id.to_string(),
                name: def.name.to_string(),
                origin: def.origin.to_string(),
                supports_word_sync: def.supports_word_sync,
                status: "not_found".to_string(),
                sync_type: SyncType::None,
                latency_ms,
                line_count: 0,
                word_count: 0,
                matched_title: None,
                matched_artist: None,
                matched_duration_sec: None,
                format: None,
                raw: None,
                lines: Vec::new(),
                error: None,
            },
        ),
    }
}

pub async fn search_all_lyrics(
    raw_query: &str,
    explicit_title: Option<&str>,
    explicit_artist: Option<&str>,
    explicit_duration: Option<&str>,
) -> SearchLyricsResponse {
    let started = Instant::now();
    let parsed = parse_search_input(raw_query, explicit_title, explicit_artist, explicit_duration);

    let mut resolved_title = parsed.title.clone();
    let mut resolved_artist = parsed.artist.clone();
    let mut resolved_duration = parsed.duration_sec;
    let mut resolved_isrc: Option<String> = None;
    let mut bini_hit: Option<BiniHit> = None;

    if !resolved_title.is_empty() {
        if resolved_artist.is_empty() {
            let (lrc_hit, bini_initial) = tokio::join!(
                search_lrclib_top(&resolved_title, "", resolved_duration),
                identify_bini_lyrics(&resolved_title, "", resolved_duration, 2500),
            );
            if let Some(bh) = bini_initial.filter(|h| {
                h.track_name.is_some() && h.artist_name.is_some()
            }) {
                resolved_title = bh.track_name.clone().unwrap_or(resolved_title);
                resolved_artist = bh.artist_name.clone().unwrap_or(resolved_artist);
                if resolved_duration.is_none() {
                    resolved_duration = bh.duration;
                }
                resolved_isrc = bh.isrc.clone();
                bini_hit = Some(bh);
            } else if let Some(lh) = lrc_hit {
                if let Some(t) = lh.track_name {
                    resolved_title = t;
                }
                if let Some(a) = lh.artist_name {
                    resolved_artist = a;
                }
                if resolved_duration.is_none() {
                    resolved_duration = lh.duration.map(|d| d.round() as i64);
                }
                if !resolved_artist.is_empty() {
                    if let Some(bh) =
                        identify_bini_lyrics(&resolved_title, &resolved_artist, resolved_duration, 2000).await
                    {
                        resolved_isrc = bh.isrc.clone();
                        bini_hit = Some(bh);
                    }
                }
            }
        } else if let Some(bh) =
            identify_bini_lyrics(&resolved_title, &resolved_artist, resolved_duration, 2500).await
        {
            resolved_isrc = bh.isrc.clone();
            if resolved_duration.is_none() {
                resolved_duration = bh.duration;
            }
            bini_hit = Some(bh);
        }
    }

    let ctx = FetchContext {
        title: resolved_title.clone(),
        artist: resolved_artist.clone(),
        duration_sec: resolved_duration,
        isrc: resolved_isrc.clone(),
        bini_hit,
        cache: SharedDocCache::new(),
    };

    let (r0, r1, r2, r3, r4, r5, r6, r7, r8) = tokio::join!(
        async {
            let t = Instant::now();
            wrap_result(&DEFS[0], t.elapsed().as_millis() as u64, fetch_lrc_red(&ctx).await)
        },
        async {
            let t = Instant::now();
            wrap_result(&DEFS[1], t.elapsed().as_millis() as u64, fetch_bini_lyrics(&ctx).await)
        },
        async {
            let t = Instant::now();
            wrap_result(&DEFS[2], t.elapsed().as_millis() as u64, fetch_better_lyrics(&ctx).await)
        },
        async {
            let t = Instant::now();
            wrap_result(&DEFS[3], t.elapsed().as_millis() as u64, fetch_better_lyrics_portato(&ctx).await)
        },
        async {
            let t = Instant::now();
            wrap_result(&DEFS[4], t.elapsed().as_millis() as u64, fetch_lyrics_plus(&ctx).await)
        },
        async {
            let t = Instant::now();
            wrap_result(&DEFS[5], t.elapsed().as_millis() as u64, fetch_paxsenix(&ctx).await)
        },
        async {
            let t = Instant::now();
            wrap_result(&DEFS[6], t.elapsed().as_millis() as u64, fetch_unison(&ctx).await)
        },
        async {
            let t = Instant::now();
            wrap_result(&DEFS[7], t.elapsed().as_millis() as u64, fetch_lrclib(&ctx).await)
        },
        async {
            let t = Instant::now();
            wrap_result(&DEFS[8], t.elapsed().as_millis() as u64, fetch_kugou(&ctx).await)
        },
    );

    let mut ranked = vec![r0, r1, r2, r3, r4, r5, r6, r7, r8];
    ranked.sort_by_key(|(ord, res)| (res.sync_type.priority(), *ord));
    let sources: Vec<ProviderResult> = ranked.into_iter().map(|(_, r)| r).collect();

    let best = sources.iter().find(|s| s.status == "found");
    let best_source_id = best.map(|s| s.id.clone());
    let found_count = sources.iter().filter(|s| s.status == "found").count();
    let word_synced_count = sources.iter().filter(|s| s.sync_type == SyncType::Word).count();
    let line_synced_count = sources.iter().filter(|s| s.sync_type == SyncType::Line).count();

    let resolved = ResolvedMeta {
        title: best
            .and_then(|b| b.matched_title.clone())
            .unwrap_or(resolved_title),
        artist: best
            .and_then(|b| b.matched_artist.clone())
            .unwrap_or(resolved_artist),
        duration_sec: best.and_then(|b| b.matched_duration_sec).or(resolved_duration),
        isrc: resolved_isrc,
    };

    SearchLyricsResponse {
        query: parsed,
        resolved,
        best_source_id,
        found_count,
        word_synced_count,
        line_synced_count,
        total_latency_ms: started.elapsed().as_millis() as u64,
        sources,
    }
}
