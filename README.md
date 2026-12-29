# LyricsRenderer

Minimalist desktop lyrics search & 1:1 Rust video renderer built with **Rust + Tauri v2**.

## Features

- **Multi-provider word & line lyrics search** (mechanics ported from EchoMusic & BitChord):
  - **Word-synced priority:** `lrc.red`, `BiniLyrics` (with ISRC pre-identification), `BetterLyrics`, `BetterLyrics Portato`, `LyricsPlus / YouLy+` (6-mirror race), `Paxsenix`, `Unison`
  - **Line-synced fallback:** `LRCLIB`, `KuGou`
  - Expandable source inspector to compare every provider's output (`Text`, `Timings`, raw `TTML` / `LRC`)
- **YouTube Music audio & cover art backend (`yt-dlp`)**:
  - Automatically matches track duration and caches audio + high-res cover art locally with range-seeking playback
- **1:1 TesifyV2 Lyrics Studio & Rust Video Renderer**:
  - Exact CSS cubic-bezier curves (`--ease-drawer`, `--ease-out`, `--ease-in-out`, `ease`)
  - 3-orbit blurred cover-art animated background (`screen` & `soft-light` blends)
  - 2-column cover + lyrics layout (or centered lyrics-only mode) with embedded `Manrope ExtraBold`
  - Staggered Apple Music-style row cascade (`45ms` stagger), countdown cues for instrumental breaks, and **Letter / Word / Line** highlight modes
  - Real-time 60fps Canvas preview & direct multi-threaded Rust + FFmpeg MP4 export (H.264 + AAC)

## Requirements

- `yt-dlp` and `ffmpeg` are **bundled** inside `src-tauri/tools/` (`yt-dlp.exe` + `ffmpeg.exe`) and included automatically in builds/installers (with automatic one-time download fallback if missing in portable/launcher installs)

## Development & Build

```bash
npm install
npm run tauri:dev
npm run tauri:build
```
