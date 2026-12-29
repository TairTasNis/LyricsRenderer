export type SyncType = 'word' | 'line' | 'plain' | 'none';

export interface LyricSyllable {
  startMs: number;
  endMs: number;
  text: string;
}

export interface LyricWord {
  startMs: number;
  endMs: number;
  text: string;
  syllables?: LyricSyllable[];
}

export interface LyricLine {
  timeMs: number;
  endMs?: number;
  text: string;
  words: LyricWord[];
  background?: LyricLine;
  alignment?: 'start' | 'end';
  romanization?: string;
  translation?: string;
}

export interface ProviderResult {
  id: string;
  name: string;
  origin: 'BitChord' | 'EchoMusic' | 'Both' | string;
  supportsWordSync: boolean;
  status: 'found' | 'not_found' | 'error' | string;
  syncType: SyncType;
  latencyMs: number;
  lineCount: number;
  wordCount: number;
  matchedTitle?: string;
  matchedArtist?: string;
  matchedDurationSec?: number;
  format?: string;
  raw?: string;
  lines: LyricLine[];
  error?: string;
}

export interface SearchLyricsResponse {
  query: {
    raw: string;
    title: string;
    artist: string;
    durationSec: number | null;
  };
  resolved: {
    title: string;
    artist: string;
    durationSec: number | null;
    isrc?: string;
  };
  bestSourceId: string | null;
  foundCount: number;
  wordSyncedCount: number;
  lineSyncedCount: number;
  totalLatencyMs: number;
  sources: ProviderResult[];
}

export interface AudioTrackInfo {
  videoId: string;
  title: string;
  artist: string;
  durationSec: number;
  filePath: string;
  streamUrl: string;
  coverPath?: string | null;
  coverUrl?: string | null;
  sourceKind: string;
}

export interface AudioSearchCandidate {
  videoId: string;
  title: string;
  artist: string;
  durationSec?: number | null;
  thumbnailUrl?: string | null;
  sourceKind: string;
}

export interface CustomFontInfo {
  name: string;
  fileName: string;
  filePath: string;
  fontUrl: string;
}

export interface MediaSessionState {
  active: boolean;
  sourceAppId: string;
  isSpotify: boolean;
  title: string;
  artist: string;
  album: string;
  isPlaying: boolean;
  positionMs: number;
  rawPositionMs: number;
  durationMs: number;
  sampledAtUnixMs: number;
  canSeek: boolean;
  thumbnailDataUrl: string | null;
}

export interface LocalMediaInfo {
  filePath: string;
  url: string;
  kind: 'image' | 'video' | string;
  fileName: string;
}

export interface StylePreset {
  id: string;
  name: string;
  config: Partial<AnimationConfig>;
  createdAtMs: number;
  builtin?: boolean;
}

export interface TrackHistoryEntry {
  id: string;
  title: string;
  artist: string;
  durationSec: number | null;
  coverUrl: string | null;
  preferredVideoId: string | null;
  sourceName: string;
  syncType: string;
  updatedAtMs: number;
  sourceSnapshot: ProviderResult;
  configSnapshot?: Partial<AnimationConfig> | null;
}

export interface BatchRenderJob {
  id: string;
  label: string;
  title: string;
  artist: string;
  durationSec: number | null;
  preferredVideoId: string | null;
  preferredCoverUrl: string | null;
  audioPath: string | null;
  coverPath: string | null;
  lines: LyricLine[];
  config: AnimationConfig;
  outputPath: string;
  status: 'queued' | 'rendering' | 'done' | 'error' | 'cancelled';
  percent: number;
  error?: string;
}

export interface ResolvedTrackLink {
  provider: 'spotify' | 'youtube_music' | 'youtube' | string;
  title: string;
  artist: string;
  durationSec?: number | null;
  coverUrl?: string | null;
  youtubeVideoId?: string | null;
  sourceUrl: string;
}

export type LyricsAnimationMode = 'letter' | 'word' | 'line';
export type LyricsAlign = 'left' | 'center' | 'right';
export type BackgroundType = 'orbits' | 'solid' | 'gradient' | 'image' | 'video' | 'transparent';

export interface AnimationConfig {
  width: number;
  height: number;
  fps: number;
  animationMode: LyricsAnimationMode;
  fontFamily: string;
  textScale: number;
  coverScale: number;
  titleScale: number;
  artistScale: number;
  rowGapPx: number;
  lineHeightMult: number;
  bgVocalGapPx: number;
  bgVocalScale: number;
  romanGapPx: number;
  coverMetaGapPx: number;
  titleArtistGapPx: number;
  columnsGapScale: number;
  textAlign: LyricsAlign;
  metaAlign: LyricsAlign;
  showCover: boolean;
  showTitle: boolean;
  showArtist: boolean;
  animatedBackground: boolean;
  splitBgVocals: boolean;
  duetAlignment: boolean;
  showRomanization: boolean;
  showTranslation: boolean;
  translationLang: string;
  translationGapPx: number;
  transparentBackground: boolean;
  textColor: string;
  inactiveTextColor: string;
  glowColor: string;
  glowIntensity: number;
  bgType: BackgroundType;
  bgSolidColor: string;
  bgGradientStart: string;
  bgGradientEnd: string;
  bgGradientAngle: number;
  bgMediaPath: string | null;
  bgMediaUrl: string | null;
  bgBlurPx: number;
  bgDimOpacity: number;
  introOutroSplit: boolean;
  rowTransitionMs: number;
  rowStaggerMs: number;
  maxLineBlurPx: number;
  pastMinOpacity: number;
  upcomingBaseOpacity: number;
  offsetMs: number;
  startSec: number | null;
  endSec: number | null;
  includeAudio: boolean;
}

export interface RenderProgressEvent {
  frame: number;
  totalFrames: number;
  percent: number;
  fps: number;
  status: 'rendering' | 'encoding' | 'done' | 'cancelled' | 'error';
  outputPath: string;
  message?: string | null;
}

export const DEFAULT_ANIMATION_CONFIG: AnimationConfig = {
  width: 1920,
  height: 1080,
  fps: 60,
  animationMode: 'letter',
  fontFamily: 'Manrope',
  textScale: 100,
  coverScale: 100,
  titleScale: 100,
  artistScale: 100,
  rowGapPx: 13,
  lineHeightMult: 1.4,
  bgVocalGapPx: -2,
  bgVocalScale: 68,
  romanGapPx: 1,
  coverMetaGapPx: 26,
  titleArtistGapPx: 8,
  columnsGapScale: 100,
  textAlign: 'left',
  metaAlign: 'left',
  showCover: true,
  showTitle: true,
  showArtist: true,
  animatedBackground: true,
  splitBgVocals: true,
  duetAlignment: true,
  showRomanization: false,
  showTranslation: false,
  translationLang: 'ru',
  translationGapPx: 1,
  transparentBackground: false,
  textColor: '#ffffff',
  inactiveTextColor: '#ffffff',
  glowColor: '#ffffff',
  glowIntensity: 100,
  bgType: 'orbits',
  bgSolidColor: '#121212',
  bgGradientStart: '#1e293b',
  bgGradientEnd: '#0f172a',
  bgGradientAngle: 135,
  bgMediaPath: null,
  bgMediaUrl: null,
  bgBlurPx: 0,
  bgDimOpacity: 0.35,
  introOutroSplit: false,
  rowTransitionMs: 640,
  rowStaggerMs: 45,
  maxLineBlurPx: 2.5,
  pastMinOpacity: 0.16,
  upcomingBaseOpacity: 0.6,
  offsetMs: 0,
  startSec: null,
  endSec: null,
  includeAudio: true,
};
