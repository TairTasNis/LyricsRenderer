import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import {
  AlignCenter,
  AlignLeft,
  AlignRight,
  Frame,
  Image as ImageIcon,
  Loader2,
  Minus,
  Music2,
  Pause,
  Pin,
  PinOff,
  Play,
  Plus,
  Radio,
  SkipBack,
  SkipForward,
  X,
} from 'lucide-react';
import type {
  LyricLine,
  LyricsAlign,
  LyricsAnimationMode,
  MediaSessionState,
  ProviderResult,
  SearchLyricsResponse,
} from '../types';

type LiveBgMode = 'orbits' | 'dark' | 'chroma';

interface LivePrefs {
  bgMode: LiveBgMode;
  showMeta: boolean;
  fontScale: number;
  align: LyricsAlign;
  animMode: LyricsAnimationMode;
  offsetMs: number;
  alwaysOnTop: boolean;
  frameless: boolean;
}

const DEFAULT_LIVE_PREFS: LivePrefs = {
  bgMode: 'orbits',
  showMeta: true,
  fontScale: 100,
  align: 'left',
  animMode: 'letter',
  offsetMs: 0,
  alwaysOnTop: false,
  frameless: false,
};

const PREFS_KEY = 'lyrics_live_prefs_v1';

function loadPrefs(): LivePrefs {
  try {
    const raw = localStorage.getItem(PREFS_KEY);
    if (!raw) return DEFAULT_LIVE_PREFS;
    return { ...DEFAULT_LIVE_PREFS, ...JSON.parse(raw) };
  } catch {
    return DEFAULT_LIVE_PREFS;
  }
}

function fmtClock(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${m}:${String(r).padStart(2, '0')}`;
}

interface LiveWord {
  text: string;
  startMs: number;
  endMs: number;
}

interface LiveRow {
  idx: number;
  timeMs: number;
  endMs: number;
  text: string;
  words: LiveWord[];
  bgText: string | null;
  bgWords: LiveWord[];
  isDuetRight: boolean;
}

function buildLiveWords(line: LyricLine, nextStartMs: number): LiveWord[] {
  if (line.words.length > 0) {
    return line.words.map((w, wi) => {
      const nextWs = line.words[wi + 1]?.startMs;
      let endMs = w.endMs;
      if (nextWs !== undefined && nextWs > w.startMs + 40 && (endMs <= w.startMs + 60 || nextWs >= endMs - 20)) {
        const delta = nextWs - w.startMs;
        endMs = delta <= 3200 ? nextWs : endMs > w.startMs + 50 ? endMs : w.startMs + 1500;
      } else if (endMs <= w.startMs + 60) {
        endMs = Math.min(nextStartMs, w.startMs + 1200);
      }
      return { text: w.text, startMs: w.startMs, endMs: Math.max(w.startMs + 40, endMs) };
    });
  }
  const endMs = line.endMs && line.endMs > line.timeMs ? line.endMs : Math.min(nextStartMs, line.timeMs + 4000);
  const span = Math.max(300, (endMs - line.timeMs) * 0.92);
  const tokens = line.text.trim().split(/\s+/).filter(Boolean);
  const totalChars = Math.max(1, tokens.reduce((a, t) => a + t.length, 0));
  let acc = 0;
  return tokens.map((tok) => {
    const ws = line.timeMs + (span * acc) / totalChars;
    acc += tok.length;
    const we = Math.max(ws + 40, line.timeMs + (span * acc) / totalChars);
    return { text: tok, startMs: ws, endMs: we };
  });
}

function buildLiveRows(lines: LyricLine[]): LiveRow[] {
  return lines
    .filter((l) => l.text.trim().length > 0)
    .map((line, idx, arr) => {
      const nextStart = arr[idx + 1]?.timeMs ?? (line.endMs ?? line.timeMs + 4000);
      const endMs = line.endMs && line.endMs > line.timeMs ? line.endMs : Math.min(nextStart, line.timeMs + 4500);
      const words = buildLiveWords(line, nextStart);
      const bgWords = line.background ? buildLiveWords(line.background, nextStart) : [];
      return {
        idx,
        timeMs: line.timeMs,
        endMs,
        text: line.text.trim(),
        words,
        bgText: line.background?.text?.trim() || null,
        bgWords,
        isDuetRight: line.alignment === 'end',
      };
    });
}

function activeRowAt(rows: LiveRow[], posMs: number): number {
  let lo = 0;
  let hi = rows.length - 1;
  let ans = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >>> 1;
    if (rows[mid].timeMs <= posMs) {
      ans = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return ans;
}

export function LiveLyricsWindow() {
  const [prefs, setPrefs] = useState<LivePrefs>(loadPrefs);
  const [media, setMedia] = useState<MediaSessionState | null>(null);
  const [lyricsSource, setLyricsSource] = useState<ProviderResult | null>(null);
  const [lyricsLoading, setLyricsLoading] = useState(false);
  const [lyricsError, setLyricsError] = useState<string | null>(null);
  const [chromeVisible, setChromeVisible] = useState(true);
  const [renderPosMs, setRenderPosMs] = useState(0);
  const [userScrolling, setUserScrolling] = useState(false);

  const lyricsCacheRef = useRef<Map<string, ProviderResult | null>>(new Map());
  const lastTrackKeyRef = useRef<string>('');
  const searchReqRef = useRef(0);
  const hideTimerRef = useRef<number | null>(null);
  const scrollTimerRef = useRef<number | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const rowRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const lastActiveIdxRef = useRef<number>(-99);

  // Smooth 60fps clock anchor synced to SMTC
  const anchorRef = useRef({
    posMs: 0,
    perfMs: performance.now(),
    isPlaying: false,
    durationMs: 0,
    seekLockUntil: 0,
  });

  const updatePref = useCallback(<K extends keyof LivePrefs>(key: K, val: LivePrefs[K]) => {
    setPrefs((prev) => {
      const next = { ...prev, [key]: val };
      try {
        localStorage.setItem(PREFS_KEY, JSON.stringify(next));
      } catch {
        // ignore
      }
      return next;
    });
  }, []);

  // Apply always-on-top & decorations to the Tauri window
  useEffect(() => {
    const win = getCurrentWindow();
    win.setAlwaysOnTop(prefs.alwaysOnTop).catch(() => {});
  }, [prefs.alwaysOnTop]);

  useEffect(() => {
    const win = getCurrentWindow();
    win.setDecorations(!prefs.frameless).catch(() => {});
  }, [prefs.frameless]);

  // Auto-hide toolbar for clean OBS capture!
  const revealChrome = useCallback(() => {
    setChromeVisible(true);
    if (hideTimerRef.current) window.clearTimeout(hideTimerRef.current);
    hideTimerRef.current = window.setTimeout(() => {
      setChromeVisible(false);
    }, 2000);
  }, []);

  useEffect(() => {
    revealChrome();
    return () => {
      if (hideTimerRef.current) window.clearTimeout(hideTimerRef.current);
    };
  }, [revealChrome]);

  // Poll Windows SMTC (Spotify / system media) every 260ms
  useEffect(() => {
    let alive = true;
    const poll = async () => {
      try {
        const st = await invoke<MediaSessionState>('smtc_get_state');
        if (!alive) return;
        setMedia(st);

        const nowPerf = performance.now();
        const a = anchorRef.current;
        if (st.active) {
          if (nowPerf >= a.seekLockUntil) {
            const currentEst = a.isPlaying ? a.posMs + (nowPerf - a.perfMs) : a.posMs;
            const drift = Math.abs(st.positionMs - currentEst);
            // Re-anchor on play/pause change, track change, or >220ms drift; gently pull small drift
            if (st.isPlaying !== a.isPlaying || drift > 220 || !st.isPlaying) {
              a.posMs = st.positionMs;
              a.perfMs = nowPerf;
            } else if (drift > 25) {
              a.posMs = currentEst + (st.positionMs - currentEst) * 0.35;
              a.perfMs = nowPerf;
            }
            a.isPlaying = st.isPlaying;
            a.durationMs = st.durationMs;
          } else {
            a.isPlaying = st.isPlaying;
            a.durationMs = st.durationMs;
          }
        } else {
          a.isPlaying = false;
        }
      } catch {
        // ignore transient poll error
      }
    };

    poll();
    const id = window.setInterval(poll, 260);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, []);

  // 60fps smooth playback clock interpolation
  useEffect(() => {
    let raf = 0;
    const tick = (now: number) => {
      const a = anchorRef.current;
      let pos = a.posMs;
      if (a.isPlaying) {
        pos = a.posMs + (now - a.perfMs);
        if (a.durationMs > 0) pos = Math.min(pos, a.durationMs);
      }
      setRenderPosMs(Math.max(0, pos));
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, []);

  // Fetch synced lyrics automatically whenever the playing track changes!
  useEffect(() => {
    if (!media?.active || (!media.title && !media.artist)) {
      if (lastTrackKeyRef.current !== '') {
        lastTrackKeyRef.current = '';
        setLyricsSource(null);
        setLyricsError(null);
        setLyricsLoading(false);
      }
      return;
    }

    const key = `${media.title.trim().toLowerCase()}|${media.artist.trim().toLowerCase()}`;
    if (key === lastTrackKeyRef.current) return;
    lastTrackKeyRef.current = key;
    lastActiveIdxRef.current = -99;

    // Reset clock anchor cleanly on track switch
    anchorRef.current.posMs = media.positionMs;
    anchorRef.current.perfMs = performance.now();
    anchorRef.current.seekLockUntil = 0;

    if (lyricsCacheRef.current.has(key)) {
      const cached = lyricsCacheRef.current.get(key) ?? null;
      setLyricsSource(cached);
      setLyricsError(cached ? null : 'Текст для этого трека не найден');
      setLyricsLoading(false);
      return;
    }

    const myReq = ++searchReqRef.current;
    setLyricsLoading(true);
    setLyricsError(null);
    setLyricsSource(null);

    const durSec = media.durationMs > 1000 ? Math.round(media.durationMs / 1000) : null;
    const durStr = durSec ? `${Math.floor(durSec / 60)}:${String(durSec % 60).padStart(2, '0')}` : null;

    invoke<SearchLyricsResponse>('search_lyrics', {
      query: media.title,
      title: media.title || null,
      artist: media.artist || null,
      duration: durStr,
    })
      .then((res) => {
        if (myReq !== searchReqRef.current) return;
        const best =
          res.sources.find((s) => s.id === res.bestSourceId && s.status === 'found') ??
          res.sources.find((s) => s.status === 'found') ??
          null;
        lyricsCacheRef.current.set(key, best);
        setLyricsSource(best);
        setLyricsError(best ? null : 'Текст для этого трека не найден');
      })
      .catch((err) => {
        if (myReq !== searchReqRef.current) return;
        setLyricsError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (myReq === searchReqRef.current) setLyricsLoading(false);
      });
  }, [media?.active, media?.title, media?.artist, media?.durationMs, media?.positionMs]);

  const rows = useMemo(() => buildLiveRows(lyricsSource?.lines ?? []), [lyricsSource]);
  const hasAnyDuet = useMemo(() => rows.some((r) => r.isDuetRight), [rows]);
  const effectivePosMs = renderPosMs - prefs.offsetMs;
  const activeIdx = useMemo(() => activeRowAt(rows, effectivePosMs), [rows, effectivePosMs]);

  // Smooth Apple Music / TesifyV2 scroll to active row
  useEffect(() => {
    if (userScrolling) return;
    if (activeIdx === lastActiveIdxRef.current) return;
    lastActiveIdxRef.current = activeIdx;
    const target = activeIdx >= 0 ? rowRefs.current[activeIdx] : rowRefs.current[0];
    if (target) {
      target.scrollIntoView({ behavior: 'smooth', block: 'center' });
    }
  }, [activeIdx, userScrolling]);

  const handleSeekMs = useCallback(async (targetMs: number) => {
    const safeMs = Math.max(0, Math.round(targetMs));
    const a = anchorRef.current;
    a.posMs = safeMs;
    a.perfMs = performance.now();
    a.seekLockUntil = performance.now() + 900;
    setRenderPosMs(safeMs);
    setUserScrolling(false);
    try {
      await invoke('smtc_seek', { positionMs: safeMs });
    } catch {
      // ignore if player rejects seek
    }
  }, []);

  const handleTogglePlay = useCallback(async () => {
    const a = anchorRef.current;
    const nowPerf = performance.now();
    if (a.isPlaying) {
      a.posMs = a.posMs + (nowPerf - a.perfMs);
      a.isPlaying = false;
    } else {
      a.isPlaying = true;
    }
    a.perfMs = nowPerf;
    a.seekLockUntil = nowPerf + 500;
    try {
      await invoke('smtc_toggle_play_pause');
    } catch {
      // ignore
    }
  }, []);

  // Spacebar toggles Spotify play/pause!
  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => {
      if (ev.code === 'Space') {
        const tag = (ev.target as HTMLElement | null)?.tagName;
        if (tag === 'INPUT' || tag === 'BUTTON' || tag === 'SELECT') return;
        ev.preventDefault();
        handleTogglePlay();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [handleTogglePlay]);

  const handleManualWheel = () => {
    setUserScrolling(true);
    if (scrollTimerRef.current) window.clearTimeout(scrollTimerRef.current);
    scrollTimerRef.current = window.setTimeout(() => {
      setUserScrolling(false);
      lastActiveIdxRef.current = -99;
    }, 2600);
  };

  const progressPct =
    media && media.durationMs > 0
      ? Math.max(0, Math.min(100, (renderPosMs / media.durationMs) * 100))
      : 0;

  return (
    <div
      className={`live-root bg-${prefs.bgMode}`}
      onMouseMove={revealChrome}
      onMouseEnter={revealChrome}
      onMouseLeave={() => setChromeVisible(false)}
    >
      {/* Dynamic 3-orbit blurred cover background (exact TesifyV2 cozy aesthetic) */}
      {prefs.bgMode === 'orbits' && (
        <div className="live-bg-layer" aria-hidden="true">
          <div className="live-bg-base" />
          {media?.thumbnailDataUrl && (
            <>
              <img src={media.thumbnailDataUrl} alt="" className="live-orbit live-orbit-1" />
              <img src={media.thumbnailDataUrl} alt="" className="live-orbit live-orbit-2" />
              <img src={media.thumbnailDataUrl} alt="" className="live-orbit live-orbit-3" />
            </>
          )}
          <div className="live-bg-shade" />
        </div>
      )}

      {/* Auto-hiding top bar (disappears completely when idle -> clean for OBS!) */}
      <header
        className={`live-topbar ${chromeVisible ? 'visible' : ''}`}
        data-tauri-drag-region
      >
        <div className="live-topbar-left" data-tauri-drag-region>
          <span className={`live-dot ${media?.isPlaying ? 'playing' : ''}`} />
          <span className="live-source-tag" data-tauri-drag-region>
            {media?.active
              ? media.isSpotify
                ? 'Spotify'
                : media.sourceAppId.replace(/\.exe$/i, '') || 'Плеер'
              : 'Ожидание Spotify...'}
          </span>
        </div>

        <div className="live-topbar-controls">
          <button
            type="button"
            className="live-ctl-btn"
            onClick={() =>
              updatePref(
                'bgMode',
                prefs.bgMode === 'orbits' ? 'dark' : prefs.bgMode === 'dark' ? 'chroma' : 'orbits',
              )
            }
            title="Переключить фон: Орбиты / Тёмный / OBS Хромакей (#00FF00)"
          >
            {prefs.bgMode === 'orbits' ? 'Орбиты' : prefs.bgMode === 'dark' ? 'Тёмный' : 'OBS Зелёный'}
          </button>

          <button
            type="button"
            className="live-ctl-btn"
            onClick={() =>
              updatePref(
                'animMode',
                prefs.animMode === 'letter' ? 'word' : prefs.animMode === 'word' ? 'line' : 'letter',
              )
            }
            title="Режим подсветки: Побуквенно / Пословно / Построчно"
          >
            {prefs.animMode === 'letter' ? 'Буквы' : prefs.animMode === 'word' ? 'Слова' : 'Строки'}
          </button>

          <div className="live-ctl-group">
            <button
              type="button"
              className="live-icon-btn"
              onClick={() => updatePref('fontScale', Math.max(60, prefs.fontScale - 10))}
              title="Уменьшить шрифт"
            >
              <Minus size={12} />
            </button>
            <span className="live-ctl-val">{prefs.fontScale}%</span>
            <button
              type="button"
              className="live-icon-btn"
              onClick={() => updatePref('fontScale', Math.min(200, prefs.fontScale + 10))}
              title="Увеличить шрифт"
            >
              <Plus size={12} />
            </button>
          </div>

          <button
            type="button"
            className="live-icon-btn"
            onClick={() =>
              updatePref(
                'align',
                prefs.align === 'left' ? 'center' : prefs.align === 'center' ? 'right' : 'left',
              )
            }
            title="Выравнивание текста"
          >
            {prefs.align === 'left' ? (
              <AlignLeft size={13} />
            ) : prefs.align === 'center' ? (
              <AlignCenter size={13} />
            ) : (
              <AlignRight size={13} />
            )}
          </button>

          <div className="live-ctl-group" title="Сдвиг синхронизации">
            <button
              type="button"
              className="live-icon-btn"
              onClick={() => updatePref('offsetMs', prefs.offsetMs - 50)}
            >
              −
            </button>
            <span className="live-ctl-val">
              {prefs.offsetMs >= 0 ? `+${prefs.offsetMs}` : prefs.offsetMs}ms
            </span>
            <button
              type="button"
              className="live-icon-btn"
              onClick={() => updatePref('offsetMs', prefs.offsetMs + 50)}
            >
              +
            </button>
          </div>

          <button
            type="button"
            className={`live-icon-btn ${prefs.showMeta ? 'active' : ''}`}
            onClick={() => updatePref('showMeta', !prefs.showMeta)}
            title="Показать / скрыть обложку и название"
          >
            <ImageIcon size={13} />
          </button>

          <button
            type="button"
            className={`live-icon-btn ${prefs.alwaysOnTop ? 'active' : ''}`}
            onClick={() => updatePref('alwaysOnTop', !prefs.alwaysOnTop)}
            title={prefs.alwaysOnTop ? 'Открепить поверх окон' : 'Поверх всех окон'}
          >
            {prefs.alwaysOnTop ? <Pin size={13} /> : <PinOff size={13} />}
          </button>

          <button
            type="button"
            className={`live-icon-btn ${prefs.frameless ? 'active' : ''}`}
            onClick={() => updatePref('frameless', !prefs.frameless)}
            title={prefs.frameless ? 'Показать рамку окна' : 'Без рамки (для OBS и рабочего стола)'}
          >
            <Frame size={13} />
          </button>

          {prefs.frameless && (
            <button
              type="button"
              className="live-icon-btn danger"
              onClick={() => getCurrentWindow().close()}
              title="Закрыть окно"
            >
              <X size={13} />
            </button>
          )}
        </div>
      </header>

      {/* Main Live Stage */}
      <div className={`live-body ${prefs.showMeta ? 'with-meta' : 'lyrics-only'}`}>
        {prefs.showMeta && (
          <aside className="live-meta-col">
            <div className="live-cover-card">
              {media?.thumbnailDataUrl ? (
                <img src={media.thumbnailDataUrl} alt="" className="live-cover-img" />
              ) : (
                <div className="live-cover-placeholder">
                  <Music2 size={36} />
                </div>
              )}
            </div>

            <div className="live-track-info">
              <div className="live-track-title">
                {media?.active ? media.title : 'Включите музыку в Spotify'}
              </div>
              <div className="live-track-artist">
                {media?.active ? media.artist : 'Окно синхронизируется автоматически'}
              </div>
            </div>

            {media?.active && (
              <div className="live-player-mini">
                <div
                  className="live-progress-bar"
                  onClick={(e) => {
                    if (!media.durationMs) return;
                    const rect = e.currentTarget.getBoundingClientRect();
                    const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
                    handleSeekMs(ratio * media.durationMs);
                  }}
                  title="Клик — перемотать Spotify"
                >
                  <div className="live-progress-fill" style={{ width: `${progressPct}%` }} />
                </div>
                <div className="live-progress-clocks">
                  <span>{fmtClock(renderPosMs)}</span>
                  <span>{fmtClock(media.durationMs)}</span>
                </div>

                <div className={`live-transport-btns ${chromeVisible ? 'visible' : ''}`}>
                  <button
                    type="button"
                    className="live-icon-btn"
                    onClick={() => invoke('smtc_prev').catch(() => {})}
                    title="Предыдущий трек"
                  >
                    <SkipBack size={14} />
                  </button>
                  <button
                    type="button"
                    className="live-play-btn"
                    onClick={handleTogglePlay}
                    title={media.isPlaying ? 'Пауза (Пробел)' : 'Продолжить (Пробел)'}
                  >
                    {media.isPlaying ? <Pause size={15} /> : <Play size={15} />}
                  </button>
                  <button
                    type="button"
                    className="live-icon-btn"
                    onClick={() => invoke('smtc_next').catch(() => {})}
                    title="Следующий трек"
                  >
                    <SkipForward size={14} />
                  </button>
                </div>
              </div>
            )}
          </aside>
        )}

        <section
          ref={stageRef}
          className="live-lyrics-col"
          onWheel={handleManualWheel}
          style={{ ['--live-scale' as string]: prefs.fontScale / 100 }}
        >
          {!media?.active ? (
            <div className="live-empty-state">
              <Radio size={30} className="live-pulse-icon" />
              <div className="live-empty-title">Ждём воспроизведение Spotify</div>
              <div className="live-empty-sub">
                Запустите любой трек на ПК — текст и обложка появятся автоматически.
                <br />
                Нажмите на любую строчку, чтобы перемотать музыку.
              </div>
            </div>
          ) : lyricsLoading ? (
            <div className="live-empty-state">
              <Loader2 size={26} className="spinner" />
              <div className="live-empty-title">Поиск синхронизированного текста...</div>
              <div className="live-empty-sub">
                {media.artist} — {media.title}
              </div>
            </div>
          ) : rows.length === 0 ? (
            <div className="live-empty-state">
              <Music2 size={28} />
              <div className="live-empty-title">{lyricsError || 'Текст не найден'}</div>
              <div className="live-empty-sub">
                {media.artist} — {media.title}
              </div>
            </div>
          ) : (
            <div className="live-lyrics-list">
              {rows.map((row, idx) => {
                const isActive = idx === activeIdx;
                const isPast = activeIdx >= 0 && idx < activeIdx;
                const dist = activeIdx < 0 ? idx : Math.abs(idx - activeIdx);
                const blurPx = isActive ? 0 : Math.min(2.6, Math.max(0, dist - 1) * 0.65);
                const rowAlign: LyricsAlign = hasAnyDuet
                  ? row.isDuetRight
                    ? 'right'
                    : 'left'
                  : prefs.align;

                return (
                  <button
                    key={`${row.idx}-${row.timeMs}`}
                    ref={(el) => {
                      rowRefs.current[idx] = el;
                    }}
                    type="button"
                    className={`live-row align-${rowAlign} ${isActive ? 'active' : isPast ? 'past' : 'upcoming'}`}
                    style={{
                      filter: blurPx >= 0.3 && !userScrolling ? `blur(${blurPx.toFixed(2)}px)` : 'none',
                    }}
                    onClick={() => handleSeekMs(row.timeMs)}
                    title={`Перемотать на ${fmtClock(row.timeMs)}`}
                  >
                    <span className="live-row-main">
                      {!isActive || prefs.animMode === 'line'
                        ? row.text
                        : row.words.map((w, wi) => {
                            const span = Math.max(1, w.endMs - w.startMs);
                            const wProg = Math.max(0, Math.min(1, (effectivePosMs - w.startMs) / span));
                            const isWordSinging =
                              effectivePosMs >= w.startMs && effectivePosMs < w.endMs;
                            const trailingSpace = wi + 1 < row.words.length ? ' ' : '';

                            if (prefs.animMode === 'word') {
                              const lit = effectivePosMs >= w.startMs;
                              return (
                                <span
                                  key={wi}
                                  className={`live-word ${lit ? 'lit' : ''} ${isWordSinging ? 'singing' : ''}`}
                                >
                                  {w.text}
                                  {trailingSpace}
                                </span>
                              );
                            }

                            const chars = [...w.text];
                            const count = Math.max(1, chars.length);
                            const litPos = effectivePosMs < w.startMs ? 0 : wProg * count + 0.35;
                            const slot = span / count;

                            return (
                              <span key={wi} className="live-word-wrap">
                                {chars.map((ch, ci) => {
                                  const tLit = Math.max(0, Math.min(1, litPos - ci));
                                  const smooth = tLit * tLit * (3 - 2 * tLit);
                                  const op = 0.29 + 0.71 * smooth;
                                  const lStart = w.startMs + ci * slot;
                                  const waveDur = Math.max(220, slot * 1.45);
                                  const u = (effectivePosMs - lStart) / waveDur;
                                  const arch =
                                    u > 0 && u < 1
                                      ? Math.max(0, Math.sin(Math.PI * Math.pow(u, 0.72)))
                                      : 0;
                                  const lift = -3.0 * arch;
                                  const glow = arch > 0.15 && op > 0.45;
                                  return (
                                    <span
                                      key={ci}
                                      className={`live-char ${glow ? 'glow' : ''}`}
                                      style={{
                                        opacity: op,
                                        transform: lift < -0.05 ? `translateY(${lift.toFixed(2)}px)` : undefined,
                                      }}
                                    >
                                      {ch}
                                    </span>
                                  );
                                })}
                                {trailingSpace}
                              </span>
                            );
                          })}
                    </span>

                    {row.bgText && (
                      <span className="live-row-bg">{row.bgText}</span>
                    )}
                  </button>
                );
              })}
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
