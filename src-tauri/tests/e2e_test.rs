use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use lyrics_viewer_lib::lyrics::repository::search_all_lyrics;
use lyrics_viewer_lib::renderer::{render_video_blocking, AnimationConfig};
use lyrics_viewer_lib::ytmusic::{load_youtube_music_audio, LocalMediaServer};

#[tokio::test]
async fn test_full_rust_pipeline() {
    let res = search_all_lyrics("The Weeknd - Blinding Lights 3:20", None, None, None).await;
    println!(
        "Rust search: resolved={} - {} ({:?}s) | found={} word={} line={} best={:?}",
        res.resolved.title,
        res.resolved.artist,
        res.resolved.duration_sec,
        res.found_count,
        res.word_synced_count,
        res.line_synced_count,
        res.best_source_id
    );
    assert!(res.found_count >= 1);
    let best = res.sources.iter().find(|s| s.status == "found").unwrap();
    assert!(!best.lines.is_empty());

    let server = LocalMediaServer::start().await.expect("media server start");
    let audio = load_youtube_music_audio(
        &server,
        &res.resolved.title,
        &res.resolved.artist,
        res.resolved.duration_sec,
    )
    .await
    .expect("yt-dlp YouTube Music download failed");
    println!(
        "YT Music audio: id={} dur={:.1}s cover={:?}",
        audio.video_id, audio.duration_sec, audio.cover_path
    );
    assert!(audio.cover_path.is_some(), "Expected YouTube Music cover art to download!");

    let out_path = std::env::temp_dir().join("lyrics_viewer_tesify_e2e.mp4");
    let out_str = out_path.to_string_lossy().into_owned();
    let cfg = AnimationConfig {
        width: 1920,
        height: 1080,
        fps: 60,
        animation_mode: "letter".to_string(),
        font_family: "Manrope".to_string(),
        text_scale: 100.0,
        cover_scale: 100.0,
        title_scale: 100.0,
        artist_scale: 100.0,
        row_gap_px: 13.0,
        line_height_mult: 1.4,
        bg_vocal_gap_px: -2.0,
        bg_vocal_scale: 68.0,
        roman_gap_px: 1.0,
        cover_meta_gap_px: 26.0,
        title_artist_gap_px: 8.0,
        columns_gap_scale: 100.0,
        text_align: "left".to_string(),
        meta_align: "left".to_string(),
        show_cover: true,
        show_title: true,
        show_artist: true,
        animated_background: true,
        split_bg_vocals: true,
        duet_alignment: true,
        show_romanization: false,
        show_translation: false,
        translation_lang: "ru".to_string(),
        translation_gap_px: 1.0,
        transparent_background: false,
        text_color: "#ffffff".to_string(),
        inactive_text_color: "#ffffff".to_string(),
        glow_color: "#ffffff".to_string(),
        glow_intensity: 100.0,
        bg_type: "orbits".to_string(),
        bg_solid_color: "#121212".to_string(),
        bg_gradient_start: "#1e293b".to_string(),
        bg_gradient_end: "#0f172a".to_string(),
        bg_gradient_angle: 135.0,
        bg_media_path: None,
        bg_media_url: None,
        bg_blur_px: 0.0,
        bg_dim_opacity: 0.35,
        intro_outro_split: false,
        row_transition_ms: 640.0,
        row_stagger_ms: 45.0,
        max_line_blur_px: 2.5,
        past_min_opacity: 0.16,
        upcoming_base_opacity: 0.60,
        offset_ms: 0,
        start_sec: Some(27.0),
        end_sec: Some(30.0),
        include_audio: true,
    };

    let cancel = Arc::new(AtomicBool::new(false));
    let rendered = render_video_blocking(
        |ev| {
            if ev.status == "done" {
                println!(
                    "Rendered {} frames at {:.1} fps -> {}",
                    ev.total_frames, ev.fps, ev.output_path
                );
            }
        },
        &best.lines,
        &cfg,
        Some(&audio.file_path),
        audio.cover_path.as_deref(),
        &res.resolved.title,
        &res.resolved.artist,
        &out_str,
        cancel,
    )
    .expect("Rust TesifyV2 render failed");

    let meta = std::fs::metadata(&rendered).expect("MP4 file must exist");
    println!("Output MP4 size: {} bytes", meta.len());
    assert!(meta.len() > 20_000);

    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name",
            "-of",
            "csv=p=0",
            &rendered,
        ])
        .output()
        .expect("ffprobe failed");
    let streams = String::from_utf8_lossy(&probe.stdout);
    println!("Rendered MP4 streams:\n{}", streams);
    assert!(streams.contains("video"));
    assert!(streams.contains("audio"));

    let _ = std::fs::remove_file(&rendered);
}

#[tokio::test]
#[ignore]
async fn debug_search_to_studio_flow() {
    use lyrics_viewer_lib::ytmusic::load_youtube_music_audio_with_hints;
    use std::time::Instant;

    let res = search_all_lyrics("ток - zhanulka", None, None, None).await;
    println!(
        "SEARCH: resolved=({:?}, {:?}, {:?}) best={:?}",
        res.resolved.title, res.resolved.artist, res.resolved.duration_sec, res.best_source_id
    );
    let best = res
        .sources
        .iter()
        .find(|s| Some(&s.id) == res.best_source_id.as_ref() && s.status == "found")
        .or_else(|| res.sources.iter().find(|s| s.status == "found"))
        .expect("no source found");
    let t = best.matched_title.clone().unwrap_or_else(|| res.resolved.title.clone());
    let a = best.matched_artist.clone().unwrap_or_else(|| res.resolved.artist.clone());
    let d = best.matched_duration_sec.or(res.resolved.duration_sec);
    println!("BEST: id={} matched=({:?}, {:?}, {:?}) -> query=({:?}, {:?}, {:?})", best.id, best.matched_title, best.matched_artist, best.matched_duration_sec, t, a, d);

    let server = LocalMediaServer::start().await.unwrap();
    let t0 = Instant::now();
    // Simulate App.tsx prefetch + LyricsStudio mount calling load_yt_audio concurrently!
    let f1 = load_youtube_music_audio_with_hints(&server, &t, &a, d, None, None);
    let f2 = load_youtube_music_audio_with_hints(&server, &t, &a, d, None, None);
    let (r1, r2) = tokio::join!(f1, f2);
    println!("CONCURRENT DONE in {:?}: r1={:?} | r2={:?}", t0.elapsed(), r1.as_ref().map(|x| (&x.video_id, x.duration_sec)), r2.as_ref().map(|x| (&x.video_id, x.duration_sec)));
    r1.expect("r1 failed");
    r2.expect("r2 failed");
}
