import { useEffect, useRef, useState, type ClipboardEvent, type FormEvent } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Link2, Loader2, Search, SlidersHorizontal, X } from 'lucide-react';
import type { ResolvedTrackLink } from '../types';
import { SmoothWidth } from './SmoothWidth';

export interface SearchParams {
  q: string;
  artist: string;
  duration: string;
  preferredVideoId?: string | null;
  preferredCoverUrl?: string | null;
}

interface SearchBarProps {
  loading: boolean;
  onSearch: (params: SearchParams) => void;
  onInputPresenceChange?: (hasText: boolean) => void;
}

function detectLinkProvider(raw: string): 'spotify' | 'youtube_music' | 'youtube' | null {
  const s = raw.trim();
  if (!s) return null;
  if (/^spotify:track:[A-Za-z0-9]{22}/i.test(s)) return 'spotify';
  if (/^https?:\/\/(?:open|play)\.spotify\.com\/(?:intl-[a-z-]+\/)?(?:embed\/)?track\/[A-Za-z0-9]{22}/i.test(s)) {
    return 'spotify';
  }
  if (/^https?:\/\/(?:spotify\.link|spoti\.fi|spotify\.app\.link)\/\S+/i.test(s)) {
    return 'spotify';
  }
  if (/^https?:\/\/music\.youtube\.com\/(?:watch\?[^\s]*v=|shorts\/|embed\/)/i.test(s)) {
    return 'youtube_music';
  }
  if (
    /^https?:\/\/(?:(?:www|m)\.)?youtube\.com\/(?:watch\?[^\s]*v=|shorts\/|embed\/|live\/)/i.test(s) ||
    /^https?:\/\/(?:www\.)?youtu\.be\/[A-Za-z0-9_-]{11}/i.test(s)
  ) {
    return 'youtube';
  }
  return null;
}

function formatDurationSec(sec: number | null | undefined): string {
  if (!sec || sec <= 0) return '';
  const total = Math.round(sec);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  return `${m}:${String(s).padStart(2, '0')}`;
}

function providerLabel(provider: string): string {
  if (provider === 'spotify') return 'Spotify';
  if (provider === 'youtube_music') return 'YouTube Music';
  return 'YouTube';
}

export function SearchBar({ loading, onSearch, onInputPresenceChange }: SearchBarProps) {
  const [query, setQuery] = useState('');
  const [artist, setArtist] = useState('');
  const [duration, setDuration] = useState('');
  const [showExtras, setShowExtras] = useState(false);

  const [resolvingProvider, setResolvingProvider] = useState<string | null>(null);
  const [resolvedLink, setResolvedLink] = useState<ResolvedTrackLink | null>(null);
  const [linkError, setLinkError] = useState<string | null>(null);
  const reqIdRef = useRef(0);

  const resolving = resolvingProvider !== null;
  const hasInput = Boolean(query.trim() || artist.trim());
  const hasAnyField = Boolean(query || artist || duration);
  const isBusy = loading || resolving;

  useEffect(() => {
    onInputPresenceChange?.(hasInput);
  }, [hasInput, onInputPresenceChange]);

  const resolveAndFill = async (rawUrl: string) => {
    const prov = detectLinkProvider(rawUrl);
    if (!prov) return;

    const myReq = ++reqIdRef.current;
    setResolvingProvider(prov);
    setLinkError(null);
    setResolvedLink(null);

    try {
      const info = await invoke<ResolvedTrackLink>('resolve_track_link', { url: rawUrl.trim() });
      if (myReq !== reqIdRef.current) return;

      const durStr = formatDurationSec(info.durationSec);
      setQuery(info.title);
      setArtist(info.artist);
      setDuration(durStr);
      setShowExtras(true);
      setResolvedLink(info);

      onSearch({
        q: info.title,
        artist: info.artist,
        duration: durStr,
        preferredVideoId: info.youtubeVideoId ?? null,
        preferredCoverUrl: info.coverUrl ?? null,
      });
    } catch (err) {
      if (myReq !== reqIdRef.current) return;
      setLinkError(err instanceof Error ? err.message : String(err));
    } finally {
      if (myReq === reqIdRef.current) {
        setResolvingProvider(null);
      }
    }
  };

  const handlePaste = (e: ClipboardEvent<HTMLInputElement>) => {
    const pasted = e.clipboardData.getData('text').trim();
    if (detectLinkProvider(pasted)) {
      e.preventDefault();
      setQuery(pasted);
      resolveAndFill(pasted);
    }
  };

  const handleQueryChange = (val: string) => {
    setQuery(val);
    setLinkError(null);
    if (resolvedLink && val.trim() !== resolvedLink.title) {
      setResolvedLink(null);
    }
  };

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (!hasInput || loading || resolving) return;

    if (detectLinkProvider(query)) {
      await resolveAndFill(query);
      return;
    }

    onSearch({
      q: query.trim(),
      artist: artist.trim(),
      duration: duration.trim(),
      preferredVideoId: resolvedLink?.youtubeVideoId ?? null,
      preferredCoverUrl: resolvedLink?.coverUrl ?? null,
    });
  };

  const handleClear = () => {
    reqIdRef.current++;
    setQuery('');
    setArtist('');
    setDuration('');
    setResolvingProvider(null);
    setResolvedLink(null);
    setLinkError(null);
  };

  return (
    <form className="search-wrap" onSubmit={handleSubmit}>
      <div className="search-bar">
        <span className="search-icon" aria-hidden="true">
          {resolving ? (
            <Loader2 size={18} strokeWidth={2} className="spinner" />
          ) : detectLinkProvider(query) ? (
            <Link2 size={18} strokeWidth={2} />
          ) : (
            <Search size={18} strokeWidth={2} />
          )}
        </span>
        <input
          type="text"
          className="search-input"
          value={query}
          onChange={(e) => handleQueryChange(e.target.value)}
          onPaste={handlePaste}
          placeholder="Название, автор, 3:20 или ссылка Spotify / YouTube..."
          aria-label="Поиск текста песни или ссылка Spotify / YouTube"
          autoFocus
        />
        <span className={`reveal-slot ${hasAnyField ? 'open' : ''}`}>
          <button
            type="button"
            className="icon-btn"
            onClick={handleClear}
            title="Очистить"
            aria-label="Очистить"
            tabIndex={hasAnyField ? 0 : -1}
          >
            <X size={16} />
          </button>
        </span>
        <button
          type="button"
          className={`icon-btn ${showExtras || artist || duration ? 'active' : ''}`}
          onClick={() => setShowExtras((v) => !v)}
          title="Уточнить автора и длительность"
          aria-label="Уточнить автора и длительность"
          aria-expanded={showExtras}
        >
          <SlidersHorizontal size={16} />
        </button>
        <button
          type="submit"
          className={`submit-btn ${isBusy ? 'is-loading' : ''}`}
          disabled={!hasInput || isBusy}
          aria-label={isBusy ? 'Поиск...' : 'Найти'}
        >
          <span className="submit-btn-label">Найти</span>
          <span className="submit-btn-spinner" aria-hidden={!isBusy}>
            <Loader2 size={16} className="spinner" />
          </span>
        </button>
      </div>

      <div
        className={`link-pill-collapse ${resolving || linkError || resolvedLink ? 'open' : ''}`}
        aria-hidden={!(resolving || linkError || resolvedLink)}
      >
        <div className="link-pill-collapse-inner">
          {resolving ? (
            <div className="link-pill">
              <SmoothWidth>
                <Loader2 size={13} className="spinner" />
                <span>Распознаём ссылку {providerLabel(resolvingProvider)}...</span>
              </SmoothWidth>
            </div>
          ) : linkError ? (
            <div className="link-pill error">
              <Link2 size={13} />
              <span>{linkError}</span>
            </div>
          ) : resolvedLink ? (
            <div className="link-pill">
              {resolvedLink.coverUrl && (
                <img src={resolvedLink.coverUrl} alt="" className="link-pill-thumb" />
              )}
              <span className={`link-pill-provider ${resolvedLink.provider}`}>
                {providerLabel(resolvedLink.provider)}
              </span>
              <span className="link-pill-text">
                {resolvedLink.title}
                {resolvedLink.artist ? ` — ${resolvedLink.artist}` : ''}
                {resolvedLink.durationSec ? ` · ${formatDurationSec(resolvedLink.durationSec)}` : ''}
              </span>
            </div>
          ) : null}
        </div>
      </div>

      <div className={`extra-fields-collapse ${showExtras ? 'open' : ''}`} aria-hidden={!showExtras}>
        <div className="extra-fields-inner">
          <div className="extra-fields">
            <input
              type="text"
              className="extra-input"
              value={artist}
              onChange={(e) => setArtist(e.target.value)}
              placeholder="Автор (необязательно)"
              aria-label="Автор"
              tabIndex={showExtras ? 0 : -1}
            />
            <input
              type="text"
              className="extra-input"
              value={duration}
              onChange={(e) => setDuration(e.target.value)}
              placeholder="Длительность 3:20"
              aria-label="Длительность"
              tabIndex={showExtras ? 0 : -1}
            />
          </div>
        </div>
      </div>
    </form>
  );
}
