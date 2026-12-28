import { useCallback, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { SearchBar, type SearchParams } from './components/SearchBar';
import { SourcesAccordion } from './components/SourcesAccordion';
import { LyricsViewerCard } from './components/LyricsViewerCard';
import { LyricsStudio } from './components/LyricsStudio';
import type { SearchLyricsResponse } from './types';

export default function App() {
  const [hasTyped, setHasTyped] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [data, setData] = useState<SearchLyricsResponse | null>(null);
  const [selectedSourceId, setSelectedSourceId] = useState<string | null>(null);
  const [sourcesOpen, setSourcesOpen] = useState(false);
  const [studioOpen, setStudioOpen] = useState(false);
  const [trackHints, setTrackHints] = useState<{
    videoId: string | null;
    coverUrl: string | null;
  }>({ videoId: null, coverUrl: null });

  const handleInputPresenceChange = useCallback((hasText: boolean) => {
    setHasTyped(hasText);
    if (!hasText) {
      setSourcesOpen(false);
      setError(null);
      setData(null);
      setSelectedSourceId(null);
    }
  }, []);

  const isElevated = hasTyped || loading;
  const hasResultsStage = Boolean(loading || error || data);

  const handleSearch = async (params: SearchParams) => {
    setLoading(true);
    setError(null);
    setSourcesOpen(false);
    setStudioOpen(false);
    setTrackHints({
      videoId: params.preferredVideoId ?? null,
      coverUrl: params.preferredCoverUrl ?? null,
    });

    try {
      const payload = await invoke<SearchLyricsResponse>('search_lyrics', {
        query: params.q,
        title: null,
        artist: params.artist || null,
        duration: params.duration || null,
      });
      setData(payload);
      setSelectedSourceId(payload.bestSourceId);

      // Silently prefetch YouTube Music audio & cover art in background so Studio opens instantly!
      const best =
        payload.sources.find((s) => s.id === payload.bestSourceId && s.status === 'found') ??
        payload.sources.find((s) => s.status === 'found');
      if (best) {
        const prefetchTitle = best.matchedTitle || payload.resolved.title;
        const prefetchArtist = best.matchedArtist || payload.resolved.artist;
        const prefetchDur = best.matchedDurationSec ?? payload.resolved.durationSec;
        if (prefetchTitle || prefetchArtist || params.preferredVideoId) {
          invoke('load_yt_audio', {
            title: prefetchTitle,
            artist: prefetchArtist,
            durationSec: prefetchDur ?? null,
            preferredVideoId: params.preferredVideoId ?? null,
            preferredCoverUrl: params.preferredCoverUrl ?? null,
          }).catch(() => {});
        }
      }
    } catch (err) {
      setData(null);
      setSelectedSourceId(null);
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  };

  const activeSource =
    data?.sources.find((s) => s.id === selectedSourceId && s.status === 'found') ??
    data?.sources.find((s) => s.status === 'found') ??
    null;

  if (studioOpen && data && activeSource) {
    return (
      <LyricsStudio
        source={activeSource}
        title={activeSource.matchedTitle || data.resolved.title}
        artist={activeSource.matchedArtist || data.resolved.artist}
        durationSec={activeSource.matchedDurationSec ?? data.resolved.durationSec}
        preferredVideoId={trackHints.videoId}
        preferredCoverUrl={trackHints.coverUrl}
        onBack={() => setStudioOpen(false)}
      />
    );
  }

  return (
    <main className={`page ${isElevated ? 'with-results' : 'centered'}`}>
      <div className="container">
        <SearchBar
          loading={loading}
          onSearch={handleSearch}
          onInputPresenceChange={handleInputPresenceChange}
        />

        <div className={`results-stage ${hasResultsStage ? 'open' : ''}`} aria-hidden={!hasResultsStage}>
          <div className="results-stage-inner">
            {loading && (
              <div className="status-box">Поиск текста по источникам...</div>
            )}

            {!loading && error && (
              <div className="status-box">{error}</div>
            )}

            {!loading && data && (
              <>
                <SourcesAccordion
                  sources={data.sources}
                  selectedSourceId={activeSource?.id ?? null}
                  expanded={sourcesOpen}
                  onToggle={() => setSourcesOpen((v) => !v)}
                  onSelectSource={(id) => setSelectedSourceId(id)}
                  foundCount={data.foundCount}
                  wordSyncedCount={data.wordSyncedCount}
                  lineSyncedCount={data.lineSyncedCount}
                />

                {activeSource ? (
                  <LyricsViewerCard
                    source={activeSource}
                    resolvedTitle={data.resolved.title}
                    resolvedArtist={data.resolved.artist}
                    resolvedDurationSec={data.resolved.durationSec}
                    onGenerate={() => setStudioOpen(true)}
                  />
                ) : (
                  <div className="status-box">
                    Текст не найден ни в одном источнике. Попробуйте указать автора или длительность.
                  </div>
                )}
              </>
            )}
          </div>
        </div>
      </div>
    </main>
  );
}
