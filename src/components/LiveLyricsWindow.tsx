import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import { getCurrentWindow } from '@tauri-apps/api/window';
import {
  Bookmark,
  Check,
  Frame,
  Image as ImageIcon,
  Languages,
  Loader2,
  Pause,
  Pin,
  PinOff,
  Play,
  Plus,
  RotateCcw,
  Save,
  Settings2,
  SkipBack,
  SkipForward,
  Trash2,
  X,
} from 'lucide-react';
import {
  DEFAULT_ANIMATION_CONFIG,
  type AnimationConfig,
  type BackgroundType,
  type CustomFontInfo,
  type LocalMediaInfo,
  type LyricLine,
  type LyricsAlign,
  type MediaSessionState,
  type ProviderResult,
  type SearchLyricsResponse,
  type StylePreset,
} from '../types';
import { SegmentedControl } from './SegmentedControl';
import {
  buildOrbitTextureFromImage,
  buildTesifyLayout,
  createTesifyRenderCache,
  drawTesifyFrame,
  formatClockSec,
  type LayoutCache,
  type RowHitBox,
  type TesifyRenderCache,
} from '../utils/tesifyEngine';

type LiveAnimChoice = 'auto' | 'letter' | 'line';
type LiveSettingsTab = 'motion' | 'style' | 'window';

interface LiveStoredState {
  config: AnimationConfig;
  animChoice: LiveAnimChoice;
  alwaysOnTop: boolean;
  frameless: boolean;
}

const DEFAULT_LIVE_CONFIG: AnimationConfig = {
  ...DEFAULT_ANIMATION_CONFIG,
  showCover: true,
  showTitle: true,
  showArtist: true,
  textAlign: 'center',
  metaAlign: 'center',
  animationMode: 'letter',
};

const STORAGE_KEY = 'lyrics_live_state_v2';

const LIVE_BUILTIN_PRESETS: StylePreset[] = [
  {
    id: 'live_default_center',
    name: 'Live по центру (Стандарт)',
    createdAtMs: 0,
    builtin: true,
    config: {
      ...DEFAULT_LIVE_CONFIG,
    },
  },
  {
    id: 'live_obs_chroma',
    name: 'OBS Хромакей (Только текст)',
    createdAtMs: 0,
    builtin: true,
    config: {
      ...DEFAULT_LIVE_CONFIG,
      showCover: false,
      showTitle: false,
      showArtist: false,
      bgType: 'transparent',
      transparentBackground: true,
      textScale: 120,
      glowIntensity: 130,
    },
  },
  {
    id: 'live_tesify_left',
    name: 'TesifyV2 16:9 (Слева)',
    createdAtMs: 0,
    builtin: true,
    config: {
      ...DEFAULT_ANIMATION_CONFIG,
      textAlign: 'left',
      metaAlign: 'left',
    },
  },
  {
    id: 'live_minimal_dark',
    name: 'Уютный тёмный (Без обложки)',
    createdAtMs: 0,
    builtin: true,
    config: {
      ...DEFAULT_LIVE_CONFIG,
      showCover: false,
      showTitle: false,
      showArtist: false,
      bgType: 'solid',
      bgSolidColor: '#0e1014',
      transparentBackground: false,
      textScale: 115,
    },
  },
];

const LIVE_ANIM_OPTIONS = [
  { value: 'auto', label: 'Авто' },
  { value: 'letter', label: 'Побуквенно' },
  { value: 'line', label: 'Построчно' },
] as const;

const LIVE_TAB_OPTIONS = [
  { value: 'motion', label: 'Анимация' },
  { value: 'style', label: 'Внешний вид' },
  { value: 'window', label: 'Окно / OBS' },
] as const;

const ALIGN_OPTIONS = [
  { value: 'left', label: 'Слева' },
  { value: 'center', label: 'Центр' },
  { value: 'right', label: 'Справа' },
] as const;

const BG_TYPE_OPTIONS: Array<{ value: BackgroundType; label: string }> = [
  { value: 'orbits', label: 'Орбиты' },
  { value: 'solid', label: 'Цвет' },
  { value: 'gradient', label: 'Градиент' },
  { value: 'image', label: 'Медиа' },
  { value: 'transparent', label: 'OBS Зелёный' },
];

const TRANSLATION_LANGS = [
  { code: 'ru', label: 'Русский' },
  { code: 'en', label: 'English' },
  { code: 'uk', label: 'Українська' },
  { code: 'kk', label: 'Қазақша' },
  { code: 'es', label: 'Español' },
  { code: 'de', label: 'Deutsch' },
  { code: 'fr', label: 'Français' },
  { code: 'ja', label: '日本語' },
  { code: 'ko', label: '한국어' },
  { code: 'zh-CN', label: '中文' },
];

function loadLiveState(): LiveStoredState {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<LiveStoredState>;
      return {
        config: { ...DEFAULT_LIVE_CONFIG, ...(parsed.config ?? {}) },
        animChoice:
          parsed.animChoice === 'letter' || parsed.animChoice === 'line' || parsed.animChoice === 'auto'
            ? parsed.animChoice
            : 'auto',
        alwaysOnTop: Boolean(parsed.alwaysOnTop),
        frameless: Boolean(parsed.frameless),
      };
    }
  } catch {
    // ignore corrupted state
  }
  return {
    config: { ...DEFAULT_LIVE_CONFIG },
    animChoice: 'auto',
    alwaysOnTop: false,
    frameless: false,
  };
}

function SliderRow({
  label,
  value,
  min,
  max,
  step,
  display,
  onChange,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  display: string;
  onChange: (v: number) => void;
}) {
  return (
    <div className="control-field">
      <div className="control-label">
        <span>{label}</span>
        <span className="control-value">{display}</span>
      </div>
      <input
        type="range"
        className="range-slider"
        min={min}
        max={max}
        step={step}
        value={value}
        onChange={(e) => onChange(Number(e.target.value))}
      />
    </div>
  );
}

export function LiveLyricsWindow() {
  const initialState = useMemo(() => loadLiveState(), []);
  const [config, setConfig] = useState<AnimationConfig>(initialState.config);
  const [animChoice, setAnimChoice] = useState<LiveAnimChoice>(initialState.animChoice);
  const [alwaysOnTop, setAlwaysOnTop] = useState<boolean>(initialState.alwaysOnTop);
  const [frameless, setFrameless] = useState<boolean>(initialState.frameless);

  const [settingsOpen, setSettingsOpen] = useState(false);
  const [tab, setTab] = useState<LiveSettingsTab>('style');
  const [chromeVisible, setChromeVisible] = useState(true);
  const [pointerHover, setPointerHover] = useState(false);

  const [media, setMedia] = useState<MediaSessionState | null>(null);
  const [lyricsSource, setLyricsSource] = useState<ProviderResult | null>(null);
  const [displayLines, setDisplayLines] = useState<LyricLine[]>([]);
  const [lyricsLoading, setLyricsLoading] = useState(false);
  const [lyricsError, setLyricsError] = useState<string | null>(null);
  const [uiPosSec, setUiPosSec] = useState(0);
  const [liveFps, setLiveFps] = useState(0);

  // Fonts, Presets, Background media, Translation
  const [customFonts, setCustomFonts] = useState<CustomFontInfo[]>([]);
  const [fontRev, setFontRev] = useState(0);
  const [fontError, setFontError] = useState<string | null>(null);

  const [userPresets, setUserPresets] = useState<StylePreset[]>([]);
  const [selectedPresetId, setSelectedPresetId] = useState<string>('live_default_center');
  const [savingPreset, setSavingPreset] = useState(false);
  const [presetNameDraft, setPresetNameDraft] = useState('');

  const [bgMediaKind, setBgMediaKind] = useState<'image' | 'video'>(
    initialState.config.bgType === 'video' ? 'video' : 'image',
  );
  const [bgMediaName, setBgMediaName] = useState<string | null>(
    initialState.config.bgMediaPath
      ? initialState.config.bgMediaPath.split(/[\\/]/).pop() ?? null
      : null,
  );

  const [translating, setTranslating] = useState(false);
  const [translateError, setTranslateError] = useState<string | null>(null);
  const translatedKeyRef = useRef<string | null>(null);

  // Canvas & layout refs
  const rootRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const ctxRef = useRef<CanvasRenderingContext2D | null>(null);
  const renderCacheRef = useRef<TesifyRenderCache>(createTesifyRenderCache());
  const [canvasSize, setCanvasSize] = useState<{ w: number; h: number }>({ w: 960, h: 640 });
  const layoutRef = useRef<LayoutCache | null>(null);
  const hitBoxesRef = useRef<RowHitBox[]>([]);
  const hoveredRowRef = useRef<number | null>(null);
  const chromeVisibleRef = useRef(true);
  chromeVisibleRef.current = chromeVisible || settingsOpen;

  const coverImgRef = useRef<HTMLImageElement | null>(null);
  const orbitTexRef = useRef<HTMLCanvasElement | null>(null);
  const bgImgRef = useRef<HTMLImageElement | null>(null);
  const bgVideoRef = useRef<HTMLVideoElement | null>(null);

  const lyricsCacheRef = useRef<Map<string, ProviderResult | null>>(new Map());
  const lastTrackKeyRef = useRef<string>('');
  const searchReqRef = useRef(0);
  const hideTimerRef = useRef<number | null>(null);
  const scrollTimerRef = useRef<number | null>(null);
  const manualScrollTargetRef = useRef(0);
  const manualScrollCurRef = useRef(0);

  // 60fps interpolated Spotify clock anchor
  const anchorRef = useRef({
    posMs: 0,
    perfMs: performance.now(),
    isPlaying: false,
    durationMs: 0,
    seekLockUntil: 0,
  });

  // Determine whether the current track has word-level timings
  const hasWordSync = useMemo(() => {
    if (!lyricsSource) return false;
    return (
      lyricsSource.syncType === 'word' ||
      lyricsSource.lines.some((l) => l.words && l.words.length > 0)
    );
  }, [lyricsSource]);

  const effectiveAnimMode: 'letter' | 'line' = useMemo(() => {
    if (animChoice === 'letter') return 'letter';
    if (animChoice === 'line') return 'line';
    return hasWordSync ? 'letter' : 'line';
  }, [animChoice, hasWordSync]);

  const effectiveConfig: AnimationConfig = useMemo(
    () => ({
      ...config,
      animationMode: effectiveAnimMode,
    }),
    [config, effectiveAnimMode],
  );

  // Live refs for RAF loop without re-binding RAF every state change
  const effectiveConfigRef = useRef(effectiveConfig);
  effectiveConfigRef.current = effectiveConfig;
  const mediaRef = useRef(media);
  mediaRef.current = media;
  const lyricsLoadingRef = useRef(lyricsLoading);
  lyricsLoadingRef.current = lyricsLoading;
  const lyricsErrorRef = useRef(lyricsError);
  lyricsErrorRef.current = lyricsError;

  const update = useCallback(<K extends keyof AnimationConfig>(key: K, val: AnimationConfig[K]) => {
    setConfig((prev) => ({ ...prev, [key]: val }));
  }, []);

  // Persist Live state
  useEffect(() => {
    try {
      const payload: LiveStoredState = {
        config,
        animChoice,
        alwaysOnTop,
        frameless,
      };
      localStorage.setItem(STORAGE_KEY, JSON.stringify(payload));
    } catch {
      // ignore
    }
  }, [config, animChoice, alwaysOnTop, frameless]);

  // Apply window flags (Always-on-top & Frameless)
  useEffect(() => {
    getCurrentWindow().setAlwaysOnTop(alwaysOnTop).catch(() => {});
  }, [alwaysOnTop]);

  useEffect(() => {
    getCurrentWindow().setDecorations(!frameless).catch(() => {});
  }, [frameless]);

  // Auto-hide chrome when idle (stays visible while Settings drawer is open!)
  const revealChrome = useCallback(() => {
    setChromeVisible(true);
    if (hideTimerRef.current) window.clearTimeout(hideTimerRef.current);
    if (!settingsOpen) {
      hideTimerRef.current = window.setTimeout(() => {
        setChromeVisible(false);
      }, 2200);
    }
  }, [settingsOpen]);

  useEffect(() => {
    if (settingsOpen) {
      if (hideTimerRef.current) window.clearTimeout(hideTimerRef.current);
      setChromeVisible(true);
    } else {
      revealChrome();
    }
  }, [settingsOpen, revealChrome]);

  useEffect(() => {
    return () => {
      if (hideTimerRef.current) window.clearTimeout(hideTimerRef.current);
      if (scrollTimerRef.current) window.clearTimeout(scrollTimerRef.current);
    };
  }, []);

  // Track viewport size for crisp native HiDPI fullscreen Canvas (capped at 2560px long side for 240 FPS!)
  useEffect(() => {
    const el = rootRef.current;
    if (!el) return;
    const syncSize = () => {
      const rawDpr = window.devicePixelRatio || 1;
      const cw = Math.max(320, el.clientWidth);
      const ch = Math.max(240, el.clientHeight);
      const maxDprByRes = 2560 / Math.max(cw, ch);
      const dpr = Math.max(1, Math.min(rawDpr, 1.5, maxDprByRes));
      const w = Math.max(320, Math.round(cw * dpr));
      const h = Math.max(240, Math.round(ch * dpr));
      setCanvasSize((prev) => (prev.w === w && prev.h === h ? prev : { w, h }));
    };
    syncSize();
    const ro = new ResizeObserver(syncSize);
    ro.observe(el);
    window.addEventListener('resize', syncSize);
    return () => {
      ro.disconnect();
      window.removeEventListener('resize', syncSize);
    };
  }, []);

  // Load saved custom fonts & shared presets on mount
  const registerFontFace = async (f: CustomFontInfo) => {
    try {
      const face = new FontFace(f.name, `url("${f.fontUrl}")`);
      const loaded = await face.load();
      document.fonts.add(loaded);
      setFontRev((r) => r + 1);
    } catch {
      // ignore if already registered
    }
  };

  useEffect(() => {
    let active = true;
    invoke<CustomFontInfo[]>('list_custom_fonts')
      .then(async (list) => {
        if (!active) return;
        setCustomFonts(list);
        await Promise.all(list.map(registerFontFace));
      })
      .catch(() => {});

    invoke<StylePreset[]>('list_presets')
      .then((list) => {
        if (active) setUserPresets(list);
      })
      .catch(() => {});

    return () => {
      active = false;
    };
  }, []);

  const handleAddCustomFont = async () => {
    setFontError(null);
    try {
      const selected = await open({
        multiple: false,
        filters: [{ name: 'Шрифты (TTF / OTF)', extensions: ['ttf', 'otf'] }],
      });
      if (!selected || typeof selected !== 'string') return;
      const imported = await invoke<CustomFontInfo>('import_custom_font', {
        sourcePath: selected,
      });
      await registerFontFace(imported);
      setCustomFonts((prev) => {
        const filtered = prev.filter((f) => f.fileName !== imported.fileName);
        return [...filtered, imported].sort((a, b) => a.name.localeCompare(b.name));
      });
      update('fontFamily', imported.name);
    } catch (err) {
      setFontError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleDeleteCustomFont = async (font: CustomFontInfo) => {
    try {
      await invoke('delete_custom_font', { fileName: font.fileName });
      setCustomFonts((prev) => prev.filter((f) => f.fileName !== font.fileName));
      if (config.fontFamily === font.name) {
        update('fontFamily', 'Manrope');
      }
    } catch (err) {
      setFontError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleLoadLocalBackground = async () => {
    try {
      const picked = await open({
        multiple: false,
        filters: [
          {
            name: 'Фото и видео для фона',
            extensions: ['jpg', 'jpeg', 'png', 'webp', 'mp4', 'mov', 'webm', 'mkv'],
          },
        ],
      });
      if (!picked || Array.isArray(picked)) return;
      const info = await invoke<LocalMediaInfo>('load_local_background', { sourcePath: picked });
      const kind = info.kind === 'video' ? 'video' : 'image';
      setBgMediaKind(kind);
      setBgMediaName(info.fileName);
      setConfig((prev) => ({
        ...prev,
        bgType: kind,
        bgMediaPath: info.filePath,
        bgMediaUrl: info.url,
        transparentBackground: false,
      }));
    } catch {
      // ignore
    }
  };

  // Load custom background image when bgType === 'image'
  useEffect(() => {
    if (config.bgType !== 'image' || !config.bgMediaUrl) {
      bgImgRef.current = null;
      return;
    }
    const img = new Image();
    img.crossOrigin = 'anonymous';
    img.onload = () => {
      bgImgRef.current = img;
    };
    img.src = config.bgMediaUrl;
  }, [config.bgType, config.bgMediaUrl]);

  // Build cover image & feathered 3-orbit texture from Spotify SMTC thumbnail!
  useEffect(() => {
    const src = media?.thumbnailDataUrl;
    if (!src) {
      coverImgRef.current = null;
      orbitTexRef.current = null;
      return;
    }
    const img = new Image();
    img.onload = () => {
      coverImgRef.current = img;
      orbitTexRef.current = buildOrbitTextureFromImage(img);
    };
    img.src = src;
  }, [media?.thumbnailDataUrl]);

  // Poll Windows SMTC (Spotify / system media) every 240ms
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
    const id = window.setInterval(poll, 240);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, []);

  // Automatically fetch synced lyrics whenever Spotify track changes
  useEffect(() => {
    if (!media?.active || (!media.title && !media.artist)) {
      if (lastTrackKeyRef.current !== '') {
        lastTrackKeyRef.current = '';
        translatedKeyRef.current = null;
        setLyricsSource(null);
        setDisplayLines([]);
        setLyricsError(null);
        setLyricsLoading(false);
      }
      return;
    }

    const key = `${media.title.trim().toLowerCase()}|${media.artist.trim().toLowerCase()}`;
    if (key === lastTrackKeyRef.current) return;
    lastTrackKeyRef.current = key;
    translatedKeyRef.current = null;
    manualScrollTargetRef.current = 0;
    manualScrollCurRef.current = 0;

    anchorRef.current.posMs = media.positionMs;
    anchorRef.current.perfMs = performance.now();
    anchorRef.current.seekLockUntil = 0;

    if (lyricsCacheRef.current.has(key)) {
      const cached = lyricsCacheRef.current.get(key) ?? null;
      setLyricsSource(cached);
      setDisplayLines(cached?.lines ?? []);
      setLyricsError(cached ? null : 'Текст для этого трека не найден');
      setLyricsLoading(false);
      return;
    }

    const myReq = ++searchReqRef.current;
    setLyricsLoading(true);
    setLyricsError(null);
    setLyricsSource(null);
    setDisplayLines([]);

    const durSec = media.durationMs > 1000 ? Math.round(media.durationMs / 1000) : null;
    const durStr = durSec
      ? `${Math.floor(durSec / 60)}:${String(durSec % 60).padStart(2, '0')}`
      : null;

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
        setDisplayLines(best?.lines ?? []);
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

  // Free zero-API-key translation whenever enabled or track changes
  const runTranslation = useCallback(
    async (lang: string, force = false) => {
      if (translating || displayLines.length === 0) return;
      const transKey = `${lastTrackKeyRef.current}|${lang}`;
      if (!force && translatedKeyRef.current === transKey && displayLines.some((l) => l.translation)) {
        return;
      }
      setTranslating(true);
      setTranslateError(null);
      try {
        const texts = displayLines.map((l) => l.text);
        const translated = await invoke<string[]>('translate_lyrics', {
          lines: texts,
          targetLang: lang,
        });
        translatedKeyRef.current = transKey;
        setDisplayLines((prev) =>
          prev.map((line, i) => ({
            ...line,
            translation: translated[i]?.trim() || line.translation,
          })),
        );
      } catch (err) {
        setTranslateError(err instanceof Error ? err.message : String(err));
      } finally {
        setTranslating(false);
      }
    },
    [translating, displayLines],
  );

  useEffect(() => {
    if (config.showTranslation && displayLines.length > 0) {
      runTranslation(config.translationLang, false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [config.showTranslation, config.translationLang, lyricsSource]);

  // Initialize low-latency 2D context once (alpha:false + desynchronized:true -> native 144/240 FPS!)
  const getCanvasCtx = useCallback((): CanvasRenderingContext2D | null => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    if (!ctxRef.current) {
      ctxRef.current =
        canvas.getContext('2d', { alpha: false, desynchronized: true }) ??
        canvas.getContext('2d');
    }
    return ctxRef.current;
  }, []);

  // Precompute exact 1:1 TesifyV2 layout when viewport, lyrics, or style changes
  useEffect(() => {
    const canvas = canvasRef.current;
    const ctx = getCanvasCtx();
    if (!canvas || !ctx) return;

    if (canvas.width !== canvasSize.w || canvas.height !== canvasSize.h) {
      canvas.width = canvasSize.w;
      canvas.height = canvasSize.h;
    }

    layoutRef.current = buildTesifyLayout(
      ctx,
      canvasSize.w,
      canvasSize.h,
      displayLines,
      effectiveConfig,
    );
  }, [canvasSize.w, canvasSize.h, displayLines, effectiveConfig, fontRev, getCanvasCtx]);

  // Native monitor-rate (60/144/240 FPS) 1:1 TesifyV2 Canvas render loop with zero React overhead when idle
  useEffect(() => {
    let raf = 0;
    let lastUiSync = 0;
    let fpsFrames = 0;
    let fpsWindowStart = performance.now();

    const tick = (now: number) => {
      fpsFrames++;
      const a = anchorRef.current;
      let posMs = a.posMs;
      if (a.isPlaying) {
        posMs = a.posMs + (now - a.perfMs);
        if (a.durationMs > 0) posMs = Math.min(posMs, a.durationMs);
      }
      posMs = Math.max(0, posMs);
      const tSec = posMs / 1000;

      // Smoothly damp manual wheel scroll offset
      const diff = manualScrollTargetRef.current - manualScrollCurRef.current;
      if (Math.abs(diff) > 0.25) {
        manualScrollCurRef.current += diff * 0.16;
      } else {
        manualScrollCurRef.current = manualScrollTargetRef.current;
      }

      // Only trigger React state updates when overlay chrome is actually visible!
      if (chromeVisibleRef.current) {
        if (now - lastUiSync > 180) {
          lastUiSync = now;
          setUiPosSec(tSec);
        }
        const fpsElapsed = now - fpsWindowStart;
        if (fpsElapsed >= 500) {
          setLiveFps(Math.round((fpsFrames * 1000) / fpsElapsed));
          fpsFrames = 0;
          fpsWindowStart = now;
        }
      } else if (now - fpsWindowStart >= 1000) {
        fpsFrames = 0;
        fpsWindowStart = now;
      }

      const ctx = getCanvasCtx();
      const layout = layoutRef.current;
      if (ctx && layout) {
        const m = mediaRef.current;
        const isActiveMedia = Boolean(m?.active);
        const loading = lyricsLoadingRef.current;
        const errMsg = lyricsErrorRef.current;

        let emptyMessage: { title: string; subtitle?: string } | null = null;
        if (!isActiveMedia) {
          emptyMessage = {
            title: 'Ждём воспроизведение Spotify',
            subtitle: 'Включите любой трек на ПК — текст и обложка появятся автоматически',
          };
        } else if (loading) {
          emptyMessage = {
            title: 'Поиск синхронизированного текста...',
            subtitle: `${m?.artist || ''} — ${m?.title || ''}`.replace(/^ — | — $/g, ''),
          };
        } else if (layout.rows.length === 0) {
          emptyMessage = {
            title: errMsg || 'Текст для этого трека не найден',
            subtitle: `${m?.artist || ''} — ${m?.title || ''}`.replace(/^ — | — $/g, ''),
          };
        }

        drawTesifyFrame({
          ctx,
          layout,
          cfg: effectiveConfigRef.current,
          tSec,
          totalDurationSec:
            m && m.durationMs > 0 ? m.durationMs / 1000 : 180,
          title: isActiveMedia ? m?.title || '' : 'Spotify Live',
          artist: isActiveMedia ? m?.artist || '' : 'Ожидание трека',
          coverImg: coverImgRef.current,
          orbitTex: orbitTexRef.current,
          bgImg: bgImgRef.current,
          bgVideo: bgVideoRef.current,
          isPlaying: Boolean(m?.isPlaying),
          chromaKeyGreen: true,
          manualScrollOffsetY: manualScrollCurRef.current,
          hoveredRowIdx: hoveredRowRef.current,
          outHitBoxes: hitBoxesRef.current,
          emptyMessage,
          cache: renderCacheRef.current,
        });
      }

      raf = requestAnimationFrame(tick);
    };

    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [getCanvasCtx]);

  // Seek Spotify to exact ms
  const handleSeekMs = useCallback(async (targetMs: number) => {
    const safeMs = Math.max(0, Math.round(targetMs));
    const a = anchorRef.current;
    a.posMs = safeMs;
    a.perfMs = performance.now();
    a.seekLockUntil = performance.now() + 900;
    manualScrollTargetRef.current = 0;
    setUiPosSec(safeMs / 1000);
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

  // Spacebar toggles Spotify play/pause; Escape closes settings drawer
  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape' && settingsOpen) {
        setSettingsOpen(false);
        return;
      }
      if (ev.code === 'Space') {
        const tag = (ev.target as HTMLElement | null)?.tagName;
        if (tag === 'INPUT' || tag === 'BUTTON' || tag === 'SELECT' || tag === 'TEXTAREA') return;
        ev.preventDefault();
        handleTogglePlay();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [handleTogglePlay, settingsOpen]);

  // Interactive Canvas hit-testing (hover & click-to-seek Spotify)
  const hitTestCanvas = (clientX: number, clientY: number): RowHitBox | null => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    const cx = (clientX - rect.left) * (canvas.width / rect.width);
    const cy = (clientY - rect.top) * (canvas.height / rect.height);
    const boxes = hitBoxesRef.current;
    for (let i = 0; i < boxes.length; i++) {
      const b = boxes[i];
      if (cx >= b.x && cx <= b.x + b.w && cy >= b.y && cy <= b.y + b.h) {
        return b;
      }
    }
    return null;
  };

  const handleCanvasMouseMove = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const hit = hitTestCanvas(e.clientX, e.clientY);
    hoveredRowRef.current = hit ? hit.rowIdx : null;
    const nextHover = Boolean(hit);
    if (nextHover !== pointerHover) setPointerHover(nextHover);
  };

  const handleCanvasMouseLeave = () => {
    hoveredRowRef.current = null;
    if (pointerHover) setPointerHover(false);
  };

  const handleCanvasClick = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const hit = hitTestCanvas(e.clientX, e.clientY);
    if (!hit) return;
    const targetMs = (hit.startS + effectiveConfig.offsetMs / 1000) * 1000;
    handleSeekMs(targetMs);
  };

  const handleCanvasWheel = (e: React.WheelEvent<HTMLCanvasElement>) => {
    if (displayLines.length === 0) return;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const next = Math.max(-2400 * dpr, Math.min(2400 * dpr, manualScrollTargetRef.current - e.deltaY * dpr * 1.15));
    manualScrollTargetRef.current = next;
    if (scrollTimerRef.current) window.clearTimeout(scrollTimerRef.current);
    scrollTimerRef.current = window.setTimeout(() => {
      manualScrollTargetRef.current = 0;
    }, 2400);
  };

  // Presets management
  const allPresets = useMemo(() => [...LIVE_BUILTIN_PRESETS, ...userPresets], [userPresets]);

  const handleSelectPreset = (id: string) => {
    setSelectedPresetId(id);
    const found = allPresets.find((p) => p.id === id);
    if (!found) return;
    setConfig((prev) => ({
      ...DEFAULT_LIVE_CONFIG,
      ...found.config,
      offsetMs: prev.offsetMs,
      bgMediaPath: found.config.bgMediaPath ?? prev.bgMediaPath,
      bgMediaUrl: found.config.bgMediaUrl ?? prev.bgMediaUrl,
    }));
  };

  const handleSavePreset = async () => {
    const name = presetNameDraft.trim();
    if (!name) return;
    try {
      const { startSec: _s, endSec: _e, offsetMs: _o, ...styleConfig } = config;
      const saved = await invoke<StylePreset>('save_preset', {
        name,
        config: styleConfig,
        id: null,
      });
      const updated = await invoke<StylePreset[]>('list_presets');
      setUserPresets(updated);
      setSelectedPresetId(saved.id);
      setSavingPreset(false);
      setPresetNameDraft('');
    } catch {
      // ignore
    }
  };

  const handleDeletePreset = async (id: string) => {
    try {
      await invoke('delete_preset', { id });
      const updated = await invoke<StylePreset[]>('list_presets');
      setUserPresets(updated);
      setSelectedPresetId('live_default_center');
    } catch {
      // ignore
    }
  };

  const totalDurSec = media && media.durationMs > 0 ? media.durationMs / 1000 : 0;
  const progressPct = totalDurSec > 0 ? Math.max(0, Math.min(100, (uiPosSec / totalDurSec) * 100)) : 0;

  return (
    <div
      ref={rootRef}
      className="live-root"
      onMouseMove={revealChrome}
      onMouseEnter={revealChrome}
      onMouseLeave={() => {
        if (!settingsOpen) setChromeVisible(false);
      }}
    >
      {config.bgType === 'video' && config.bgMediaUrl && (
        <video
          ref={bgVideoRef}
          src={config.bgMediaUrl}
          muted
          loop
          playsInline
          preload="auto"
          style={{ display: 'none' }}
        />
      )}

      {/* 1:1 TesifyV2 Canvas Stage */}
      <canvas
        ref={canvasRef}
        className={`live-canvas ${pointerHover ? 'clickable' : ''}`}
        onMouseMove={handleCanvasMouseMove}
        onMouseLeave={handleCanvasMouseLeave}
        onClick={handleCanvasClick}
        onWheel={handleCanvasWheel}
      />

      {/* Auto-hiding top bar (disappears completely when idle -> clean for OBS!) */}
      <header
        className={`live-topbar ${chromeVisible || settingsOpen ? 'visible' : ''}`}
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
          {lyricsSource && (
            <span className="live-sync-pill" data-tauri-drag-region>
              {effectiveAnimMode === 'letter' ? 'Побуквенно' : 'Построчно'}
              {animChoice === 'auto' ? ' · Авто' : ''}
            </span>
          )}
          {liveFps > 0 && (
            <span className="live-sync-pill" data-tauri-drag-region>
              {liveFps} fps
            </span>
          )}
        </div>

        <div className="live-topbar-controls">
          <button
            type="button"
            className="live-ctl-btn"
            onClick={() =>
              setAnimChoice((prev) =>
                prev === 'auto' ? 'letter' : prev === 'letter' ? 'line' : 'auto',
              )
            }
            title="Переключить режим подсветки: Авто (пословно → буквы, иначе строки) / Побуквенно / Построчно"
          >
            {animChoice === 'auto'
              ? `Авто (${effectiveAnimMode === 'letter' ? 'Буквы' : 'Строки'})`
              : animChoice === 'letter'
                ? 'Побуквенно'
                : 'Построчно'}
          </button>

          <button
            type="button"
            className={`live-ctl-btn ${config.transparentBackground ? 'active' : ''}`}
            onClick={() => {
              if (config.transparentBackground) {
                setConfig((p) => ({ ...p, transparentBackground: false, bgType: 'orbits' }));
              } else {
                setConfig((p) => ({ ...p, transparentBackground: true, bgType: 'transparent' }));
              }
            }}
            title="Быстро переключить OBS Хромакей (#00FF00)"
          >
            {config.transparentBackground ? 'OBS Зелёный' : 'Обычный фон'}
          </button>

          <button
            type="button"
            className={`live-icon-btn ${alwaysOnTop ? 'active' : ''}`}
            onClick={() => setAlwaysOnTop((v) => !v)}
            title={alwaysOnTop ? 'Открепить поверх окон' : 'Поверх всех окон'}
          >
            {alwaysOnTop ? <Pin size={13} /> : <PinOff size={13} />}
          </button>

          <button
            type="button"
            className={`live-icon-btn ${frameless ? 'active' : ''}`}
            onClick={() => setFrameless((v) => !v)}
            title={frameless ? 'Показать рамку окна' : 'Без рамки (для OBS)'}
          >
            <Frame size={13} />
          </button>

          <button
            type="button"
            className={`live-icon-btn ${settingsOpen ? 'active' : ''}`}
            onClick={() => setSettingsOpen((v) => !v)}
            title="Все настройки отображения и анимации"
          >
            <Settings2 size={14} />
          </button>

          {frameless && (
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

      {/* Auto-hiding bottom Spotify mini-transport bar */}
      {media?.active && (
        <div className={`live-bottom-dock ${chromeVisible && !settingsOpen ? 'visible' : ''}`}>
          <button
            type="button"
            className="live-icon-btn"
            onClick={() => invoke('smtc_prev').catch(() => {})}
            title="Предыдущий трек"
          >
            <SkipBack size={13} />
          </button>
          <button
            type="button"
            className="live-play-btn"
            onClick={handleTogglePlay}
            title={media.isPlaying ? 'Пауза (Пробел)' : 'Продолжить (Пробел)'}
          >
            {media.isPlaying ? <Pause size={14} /> : <Play size={14} />}
          </button>
          <button
            type="button"
            className="live-icon-btn"
            onClick={() => invoke('smtc_next').catch(() => {})}
            title="Следующий трек"
          >
            <SkipForward size={13} />
          </button>

          <span className="live-dock-clock">{formatClockSec(uiPosSec)}</span>
          <div
            className="live-dock-progress"
            onClick={(e) => {
              if (!media.durationMs) return;
              const rect = e.currentTarget.getBoundingClientRect();
              const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
              handleSeekMs(ratio * media.durationMs);
            }}
            title="Клик — перемотать Spotify"
          >
            <div className="live-dock-progress-fill" style={{ width: `${progressPct}%` }} />
          </div>
          <span className="live-dock-clock">{formatClockSec(totalDurSec)}</span>
        </div>
      )}

      {/* Slide-out full Render Studio Settings Drawer */}
      <div
        className={`live-drawer-backdrop ${settingsOpen ? 'open' : ''}`}
        onClick={() => setSettingsOpen(false)}
      />

      <aside
        className={`live-drawer ${settingsOpen ? 'open' : ''}`}
        aria-hidden={!settingsOpen}
      >
        <div className="live-drawer-head">
          <div className="live-drawer-title">Настройки Lyrics Live</div>
          <button
            type="button"
            className="live-icon-btn"
            onClick={() => setSettingsOpen(false)}
            aria-label="Закрыть настройки"
          >
            <X size={14} />
          </button>
        </div>

        <div className="live-drawer-preset-bar">
          <div className="preset-bar-row">
            <Bookmark size={13} className="preset-icon" />
            <select
              className="select-pill preset-select"
              value={selectedPresetId}
              onChange={(e) => handleSelectPreset(e.target.value)}
              aria-label="Пресет настроек"
            >
              <optgroup label="Пресеты Live">
                {LIVE_BUILTIN_PRESETS.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </optgroup>
              {userPresets.length > 0 && (
                <optgroup label="Мои пресеты">
                  {userPresets.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name}
                    </option>
                  ))}
                </optgroup>
              )}
            </select>
            <button
              type="button"
              className="live-icon-btn"
              onClick={() => setSavingPreset((v) => !v)}
              title="Сохранить текущие настройки как пресет"
            >
              <Save size={13} />
            </button>
            {userPresets.some((p) => p.id === selectedPresetId) && (
              <button
                type="button"
                className="live-icon-btn danger"
                onClick={() => handleDeletePreset(selectedPresetId)}
                title="Удалить пресет"
              >
                <Trash2 size={13} />
              </button>
            )}
          </div>

          {savingPreset && (
            <div className="preset-save-row">
              <input
                type="text"
                className="extra-input"
                placeholder="Название пресета..."
                value={presetNameDraft}
                autoFocus
                onChange={(e) => setPresetNameDraft(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') handleSavePreset();
                  if (e.key === 'Escape') setSavingPreset(false);
                }}
              />
              <button type="button" className="live-ctl-btn" onClick={handleSavePreset}>
                <Check size={13} />
              </button>
            </div>
          )}
        </div>

        <div className="live-drawer-tabs">
          <SegmentedControl
            options={LIVE_TAB_OPTIONS}
            value={tab}
            onChange={setTab}
            full
            compact
            ariaLabel="Раздел настроек Live"
          />
        </div>

        <div className="live-drawer-body">
          {tab === 'motion' && (
            <>
              <div className="control-field">
                <div className="control-label">
                  <span>Режим подсветки</span>
                </div>
                <SegmentedControl
                  options={LIVE_ANIM_OPTIONS}
                  value={animChoice}
                  onChange={setAnimChoice}
                  full
                  compact
                  ariaLabel="Режим подсветки Live"
                />
                <div className="live-mode-hint">
                  {animChoice === 'auto'
                    ? hasWordSync
                      ? 'Авто: у трека есть пословные тайминги → активно «Побуквенно».'
                      : 'Авто: пословных таймингов нет → активно «Построчно».'
                    : animChoice === 'letter'
                      ? 'Принудительно: плавная побуквенная анимация.'
                      : 'Принудительно: плавная построчная анимация.'}
                </div>
              </div>

              <label className="toggle-row">
                <span>Въезд обложки и текста (интро/аутро)</span>
                <input
                  type="checkbox"
                  checked={config.introOutroSplit}
                  onChange={(e) => update('introOutroSplit', e.target.checked)}
                />
              </label>

              <SliderRow
                label="Переход строк (--ease-drawer)"
                value={config.rowTransitionMs}
                min={240}
                max={1200}
                step={20}
                display={`${config.rowTransitionMs} ms`}
                onChange={(v) => update('rowTransitionMs', v)}
              />
              <SliderRow
                label="Каскад строк (stagger)"
                value={config.rowStaggerMs}
                min={0}
                max={140}
                step={5}
                display={`${config.rowStaggerMs} ms`}
                onChange={(v) => update('rowStaggerMs', v)}
              />
              <SliderRow
                label="Макс. блюр дальних строк"
                value={config.maxLineBlurPx}
                min={0}
                max={12}
                step={0.5}
                display={`${config.maxLineBlurPx.toFixed(1)} px`}
                onChange={(v) => update('maxLineBlurPx', v)}
              />
              <SliderRow
                label="Мин. прозрачность спетых строк"
                value={config.pastMinOpacity}
                min={0}
                max={0.5}
                step={0.02}
                display={`${Math.round(config.pastMinOpacity * 100)}%`}
                onChange={(v) => update('pastMinOpacity', v)}
              />
              <SliderRow
                label="Прозрачность будущих строк"
                value={config.upcomingBaseOpacity}
                min={0.25}
                max={0.85}
                step={0.02}
                display={`${Math.round(config.upcomingBaseOpacity * 100)}%`}
                onChange={(v) => update('upcomingBaseOpacity', v)}
              />
            </>
          )}

          {tab === 'style' && (
            <>
              <label className="toggle-row">
                <span>Показывать обложку</span>
                <input
                  type="checkbox"
                  checked={config.showCover}
                  onChange={(e) => update('showCover', e.target.checked)}
                />
              </label>

              <label className="toggle-row">
                <span>Показывать название песни</span>
                <input
                  type="checkbox"
                  checked={config.showTitle}
                  onChange={(e) => update('showTitle', e.target.checked)}
                />
              </label>

              <label className="toggle-row">
                <span>Показывать автора</span>
                <input
                  type="checkbox"
                  checked={config.showArtist}
                  onChange={(e) => update('showArtist', e.target.checked)}
                />
              </label>

              <div className="control-section-title">Фон и цвета</div>

              <div className="control-field">
                <div className="control-label">
                  <span>Тип фона</span>
                </div>
                <SegmentedControl
                  options={BG_TYPE_OPTIONS}
                  value={
                    config.transparentBackground
                      ? 'transparent'
                      : config.bgType === 'video'
                        ? 'image'
                        : config.bgType
                  }
                  onChange={(v) => {
                    if (v === 'transparent') {
                      setConfig((p) => ({
                        ...p,
                        bgType: 'transparent',
                        transparentBackground: true,
                      }));
                    } else if (v === 'image') {
                      setConfig((p) => ({
                        ...p,
                        bgType: p.bgMediaPath ? bgMediaKind : 'image',
                        transparentBackground: false,
                      }));
                    } else {
                      setConfig((p) => ({
                        ...p,
                        bgType: v,
                        transparentBackground: false,
                        animatedBackground: v === 'orbits' ? true : p.animatedBackground,
                      }));
                    }
                  }}
                  compact
                  full
                  ariaLabel="Тип фона"
                />
              </div>

              {config.bgType === 'orbits' && !config.transparentBackground && (
                <label className="toggle-row">
                  <span>Живой фон из обложки (3 орбиты)</span>
                  <input
                    type="checkbox"
                    checked={config.animatedBackground}
                    onChange={(e) => update('animatedBackground', e.target.checked)}
                  />
                </label>
              )}

              {config.bgType === 'solid' && !config.transparentBackground && (
                <div className="color-row">
                  <span>Цвет фона</span>
                  <label className="color-chip">
                    <input
                      type="color"
                      value={config.bgSolidColor}
                      onChange={(e) => update('bgSolidColor', e.target.value)}
                    />
                    <span>{config.bgSolidColor.toUpperCase()}</span>
                  </label>
                </div>
              )}

              {config.bgType === 'gradient' && !config.transparentBackground && (
                <>
                  <div className="color-pair-row">
                    <label className="color-chip">
                      <input
                        type="color"
                        value={config.bgGradientStart}
                        onChange={(e) => update('bgGradientStart', e.target.value)}
                      />
                      <span>Цвет 1</span>
                    </label>
                    <label className="color-chip">
                      <input
                        type="color"
                        value={config.bgGradientEnd}
                        onChange={(e) => update('bgGradientEnd', e.target.value)}
                      />
                      <span>Цвет 2</span>
                    </label>
                  </div>
                  <SliderRow
                    label="Угол градиента"
                    value={config.bgGradientAngle}
                    min={0}
                    max={360}
                    step={5}
                    display={`${config.bgGradientAngle}°`}
                    onChange={(v) => update('bgGradientAngle', v)}
                  />
                </>
              )}

              {(config.bgType === 'image' || config.bgType === 'video') &&
                !config.transparentBackground && (
                  <>
                    <button
                      type="button"
                      className="live-drawer-btn full-width"
                      onClick={handleLoadLocalBackground}
                    >
                      <ImageIcon size={13} />
                      <span>
                        {bgMediaName ? `Фон: ${bgMediaName}` : 'Выбрать фото или видео с диска'}
                      </span>
                    </button>
                    <SliderRow
                      label="Размытие фона"
                      value={config.bgBlurPx}
                      min={0}
                      max={40}
                      step={1}
                      display={`${config.bgBlurPx} px`}
                      onChange={(v) => update('bgBlurPx', v)}
                    />
                    <SliderRow
                      label="Затемнение фона"
                      value={config.bgDimOpacity}
                      min={0}
                      max={0.9}
                      step={0.05}
                      display={`${Math.round(config.bgDimOpacity * 100)}%`}
                      onChange={(v) => update('bgDimOpacity', v)}
                    />
                  </>
                )}

              <div className="color-grid">
                <div className="color-row">
                  <span>Активный текст</span>
                  <label className="color-chip">
                    <input
                      type="color"
                      value={config.textColor}
                      onChange={(e) => update('textColor', e.target.value)}
                    />
                  </label>
                </div>
                <div className="color-row">
                  <span>Неактивный</span>
                  <label className="color-chip">
                    <input
                      type="color"
                      value={config.inactiveTextColor}
                      onChange={(e) => update('inactiveTextColor', e.target.value)}
                    />
                  </label>
                </div>
                <div className="color-row">
                  <span>Свечение (Glow)</span>
                  <label className="color-chip">
                    <input
                      type="color"
                      value={config.glowColor}
                      onChange={(e) => update('glowColor', e.target.value)}
                    />
                  </label>
                </div>
              </div>

              <SliderRow
                label="Сила свечения букв"
                value={config.glowIntensity}
                min={0}
                max={200}
                step={5}
                display={`${config.glowIntensity}%`}
                onChange={(v) => update('glowIntensity', v)}
              />

              <div className="control-section-title">Вокал, транскрипция и перевод</div>

              <label className="toggle-row">
                <span>Бэк-вокал в скобках подстрочкой</span>
                <input
                  type="checkbox"
                  checked={config.splitBgVocals}
                  onChange={(e) => update('splitBgVocals', e.target.checked)}
                />
              </label>

              <label className="toggle-row">
                <span>Дуэты (второй вокал справа)</span>
                <input
                  type="checkbox"
                  checked={config.duetAlignment}
                  onChange={(e) => update('duetAlignment', e.target.checked)}
                />
              </label>

              <label className="toggle-row">
                <span>Транскрипция под строкой</span>
                <input
                  type="checkbox"
                  checked={config.showRomanization}
                  onChange={(e) => update('showRomanization', e.target.checked)}
                />
              </label>

              <label className="toggle-row">
                <span>Перевод под строкой (бесплатно)</span>
                <input
                  type="checkbox"
                  checked={config.showTranslation}
                  onChange={(e) => update('showTranslation', e.target.checked)}
                />
              </label>

              {config.showTranslation && (
                <div className="control-field">
                  <div className="font-row">
                    <select
                      className="select-pill"
                      value={config.translationLang}
                      onChange={(e) => {
                        update('translationLang', e.target.value);
                        translatedKeyRef.current = null;
                      }}
                    >
                      {TRANSLATION_LANGS.map((l) => (
                        <option key={l.code} value={l.code}>
                          {l.label}
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      className="live-drawer-btn"
                      disabled={translating || displayLines.length === 0}
                      onClick={() => runTranslation(config.translationLang, true)}
                    >
                      {translating ? (
                        <Loader2 size={13} className="spinner" />
                      ) : (
                        <Languages size={13} />
                      )}
                      <span>{translating ? 'Перевод...' : 'Перевести'}</span>
                    </button>
                  </div>
                  {translateError && <div className="live-drawer-err">{translateError}</div>}
                </div>
              )}

              <div className="control-section-title">Шрифт и выравнивание</div>

              <div className="control-field">
                <div className="font-row">
                  <select
                    className="select-pill"
                    value={config.fontFamily}
                    onChange={(e) => update('fontFamily', e.target.value)}
                  >
                    {customFonts.length > 0 && (
                      <optgroup label="Мои шрифты">
                        {customFonts.map((f) => (
                          <option key={f.fileName} value={f.name}>
                            {f.name}
                          </option>
                        ))}
                      </optgroup>
                    )}
                    <optgroup label="Встроенные">
                      <option value="Manrope">Manrope (TesifyV2)</option>
                      <option value="Segoe UI">Segoe UI</option>
                      <option value="Arial">Arial</option>
                      <option value="Calibri">Calibri</option>
                      <option value="Verdana">Verdana</option>
                      <option value="Georgia">Georgia</option>
                    </optgroup>
                  </select>
                  <button
                    type="button"
                    className="live-drawer-btn"
                    onClick={handleAddCustomFont}
                    title="Добавить шрифт (.ttf / .otf)"
                  >
                    <Plus size={13} />
                    <span>Шрифт</span>
                  </button>
                  {(() => {
                    const activeCustom = customFonts.find((f) => f.name === config.fontFamily);
                    return activeCustom ? (
                      <button
                        type="button"
                        className="live-icon-btn danger"
                        onClick={() => handleDeleteCustomFont(activeCustom)}
                        title="Удалить сохранённый шрифт"
                      >
                        <Trash2 size={13} />
                      </button>
                    ) : null;
                  })()}
                </div>
                {fontError && <div className="live-drawer-err">{fontError}</div>}
              </div>

              <div className="control-field">
                <div className="control-label">
                  <span>Выравнивание текста</span>
                </div>
                <SegmentedControl
                  options={ALIGN_OPTIONS}
                  value={config.textAlign}
                  onChange={(v: LyricsAlign) => update('textAlign', v)}
                  full
                  compact
                  ariaLabel="Выравнивание текста"
                />
              </div>

              {(config.showTitle || config.showArtist) && (
                <div className="control-field">
                  <div className="control-label">
                    <span>Выравнивание названия и автора</span>
                  </div>
                  <SegmentedControl
                    options={ALIGN_OPTIONS}
                    value={config.metaAlign}
                    onChange={(v: LyricsAlign) => update('metaAlign', v)}
                    full
                    compact
                    ariaLabel="Выравнивание названия и автора"
                  />
                </div>
              )}

              <SliderRow
                label="Размер текста песни"
                value={config.textScale}
                min={50}
                max={240}
                step={5}
                display={`${config.textScale}%`}
                onChange={(v) => update('textScale', v)}
              />
              {config.showCover && (
                <SliderRow
                  label="Размер обложки"
                  value={config.coverScale}
                  min={40}
                  max={200}
                  step={5}
                  display={`${config.coverScale}%`}
                  onChange={(v) => update('coverScale', v)}
                />
              )}
              {config.showTitle && (
                <SliderRow
                  label="Размер названия песни"
                  value={config.titleScale}
                  min={50}
                  max={220}
                  step={5}
                  display={`${config.titleScale}%`}
                  onChange={(v) => update('titleScale', v)}
                />
              )}
              {config.showArtist && (
                <SliderRow
                  label="Размер автора"
                  value={config.artistScale}
                  min={50}
                  max={220}
                  step={5}
                  display={`${config.artistScale}%`}
                  onChange={(v) => update('artistScale', v)}
                />
              )}

              <div className="control-section-title">Отступы и интервалы</div>

              <SliderRow
                label="Расстояние между строками"
                value={config.rowGapPx}
                min={0}
                max={48}
                step={1}
                display={`${config.rowGapPx} px`}
                onChange={(v) => update('rowGapPx', v)}
              />
              <SliderRow
                label="Межстрочный интервал"
                value={config.lineHeightMult}
                min={1.0}
                max={2.0}
                step={0.05}
                display={`${config.lineHeightMult.toFixed(2)}×`}
                onChange={(v) => update('lineHeightMult', v)}
              />

              {config.splitBgVocals && (
                <>
                  <SliderRow
                    label="Отступ до бэк-вокала"
                    value={config.bgVocalGapPx}
                    min={-12}
                    max={32}
                    step={1}
                    display={`${config.bgVocalGapPx > 0 ? '+' : ''}${config.bgVocalGapPx} px`}
                    onChange={(v) => update('bgVocalGapPx', v)}
                  />
                  <SliderRow
                    label="Размер бэк-вокала"
                    value={config.bgVocalScale}
                    min={45}
                    max={100}
                    step={2}
                    display={`${config.bgVocalScale}%`}
                    onChange={(v) => update('bgVocalScale', v)}
                  />
                </>
              )}

              {config.showRomanization && (
                <SliderRow
                  label="Отступ до транскрипции"
                  value={config.romanGapPx}
                  min={-8}
                  max={28}
                  step={1}
                  display={`${config.romanGapPx > 0 ? '+' : ''}${config.romanGapPx} px`}
                  onChange={(v) => update('romanGapPx', v)}
                />
              )}

              {config.showTranslation && (
                <SliderRow
                  label="Отступ до перевода"
                  value={config.translationGapPx}
                  min={-8}
                  max={28}
                  step={1}
                  display={`${config.translationGapPx > 0 ? '+' : ''}${config.translationGapPx} px`}
                  onChange={(v) => update('translationGapPx', v)}
                />
              )}

              {config.showCover && (config.showTitle || config.showArtist) && (
                <SliderRow
                  label="Отступ от обложки до названия"
                  value={config.coverMetaGapPx}
                  min={0}
                  max={72}
                  step={2}
                  display={`${config.coverMetaGapPx} px`}
                  onChange={(v) => update('coverMetaGapPx', v)}
                />
              )}

              {config.showTitle && config.showArtist && (
                <SliderRow
                  label="Отступ между названием и автором"
                  value={config.titleArtistGapPx}
                  min={0}
                  max={40}
                  step={1}
                  display={`${config.titleArtistGapPx} px`}
                  onChange={(v) => update('titleArtistGapPx', v)}
                />
              )}

              {(config.showCover || config.showTitle || config.showArtist) &&
                canvasSize.w >= canvasSize.h && (
                  <SliderRow
                    label="Отступ между обложкой и текстом"
                    value={config.columnsGapScale}
                    min={0}
                    max={220}
                    step={5}
                    display={`${config.columnsGapScale}%`}
                    onChange={(v) => update('columnsGapScale', v)}
                  />
                )}
            </>
          )}

          {tab === 'window' && (
            <>
              <SliderRow
                label="Сдвиг синхронизации"
                value={config.offsetMs}
                min={-2000}
                max={2000}
                step={25}
                display={`${config.offsetMs > 0 ? '+' : ''}${config.offsetMs} ms`}
                onChange={(v) => update('offsetMs', v)}
              />

              <label className="toggle-row">
                <span>Поверх всех окон (Always on Top)</span>
                <input
                  type="checkbox"
                  checked={alwaysOnTop}
                  onChange={(e) => setAlwaysOnTop(e.target.checked)}
                />
              </label>

              <label className="toggle-row">
                <span>Без рамки окна (удобно для OBS)</span>
                <input
                  type="checkbox"
                  checked={frameless}
                  onChange={(e) => setFrameless(e.target.checked)}
                />
              </label>

              <div className="live-obs-tip">
                <strong>Совет для OBS:</strong> добавьте «Захват окна» → выберите{' '}
                <code>Lyrics Live</code>. Когда курсор не на окне, верхняя и нижняя панели
                полностью исчезают. Для прозрачного наложения выберите фон «OBS Зелёный» и добавьте
                фильтр «Хромакей» в OBS.
              </div>

              <button
                type="button"
                className="live-drawer-btn full-width"
                onClick={() => {
                  setConfig({ ...DEFAULT_LIVE_CONFIG });
                  setAnimChoice('auto');
                  setSelectedPresetId('live_default_center');
                }}
              >
                <RotateCcw size={13} />
                <span>Сбросить к стандарту Lyrics Live</span>
              </button>
            </>
          )}
        </div>
      </aside>
    </div>
  );
}
