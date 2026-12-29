import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
import { FileText, History, Music2, Radio, Upload, X } from 'lucide-react';
import { SearchBar, type SearchParams } from './components/SearchBar';
import { SourcesAccordion } from './components/SourcesAccordion';
import { LyricsViewerCard } from './components/LyricsViewerCard';
import { LyricsStudio } from './components/LyricsStudio';
import type {
  AnimationConfig,
  AudioTrackInfo,
  BatchRenderJob,
  ProviderResult,
  RenderProgressEvent,
  SearchLyricsResponse,
  TrackHistoryEntry,
} from './types';

interface DirectStudioSession {
  source: ProviderResult;
  title: string;
  artist: string;
  durationSec: number | null;
  preferredVideoId: string | null;
  preferredCoverUrl: string | null;
  initialConfig?: Partial<AnimationConfig> | null;
  initialAudioInfo?: AudioTrackInfo | null;
}

export default function App() {
  const [hasTyped, setHasTyped] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [data, setData] = useState<SearchLyricsResponse | null>(null);
  const [selectedSourceId, setSelectedSourceId] = useState<string | null>(null);
  const [sourcesOpen, setSourcesOpen] = useState(false);
  const [studioOpen, setStudioOpen] = useState(false);
  const [directSession, setDirectSession] = useState<DirectStudioSession | null>(null);
  const [trackHints, setTrackHints] = useState<{
    videoId: string | null;
    coverUrl: string | null;
  }>({ videoId: null, coverUrl: null });

  // Recent track history persisted in %LOCALAPPDATA%/LyricsViewer/history.json
  const [history, setHistory] = useState<TrackHistoryEntry[]>([]);
  const [historyOpen, setHistoryOpen] = useState(false);

  // Global batch render queue (persists across tracks in the session)
  const [batchJobs, setBatchJobs] = useState<BatchRenderJob[]>([]);
  const [batchRunning, setBatchRunning] = useState(false);
  const batchJobsRef = useRef(batchJobs);
  batchJobsRef.current = batchJobs;
  const activeBatchJobIdRef = useRef<string | null>(null);
  const batchCancelledRef = useRef(false);

  useEffect(() => {
    invoke<TrackHistoryEntry[]>('list_history')
      .then((list) => setHistory(list))
      .catch(() => {});
  }, []);

  // Track batch progress events for the currently executing batch job
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    listen<RenderProgressEvent>('render-progress', (ev) => {
      const curId = activeBatchJobIdRef.current;
      if (!curId) return;
      setBatchJobs((prev) =>
        prev.map((j) =>
          j.id === curId
            ? {
                ...j,
                percent: ev.payload.percent,
              }
            : j,
        ),
      );
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  const handleAddBatchJob = useCallback((job: BatchRenderJob) => {
    setBatchJobs((prev) => [...prev, job]);
  }, []);

  const handleRemoveBatchJob = useCallback((id: string) => {
    setBatchJobs((prev) => prev.filter((j) => j.id !== id));
  }, []);

  const handleClearDoneBatch = useCallback(() => {
    setBatchJobs((prev) => prev.filter((j) => j.status === 'queued' || j.status === 'rendering'));
  }, []);

  const handleCancelBatch = useCallback(async () => {
    batchCancelledRef.current = true;
    await invoke('cancel_render').catch(() => {});
  }, []);

  const handleStartBatch = useCallback(async () => {
    if (batchRunning) return;
    batchCancelledRef.current = false;
    setBatchRunning(true);

    try {
      while (true) {
        if (batchCancelledRef.current) break;
        const nextJob = batchJobsRef.current.find((j) => j.status === 'queued');
        if (!nextJob) break;

        activeBatchJobIdRef.current = nextJob.id;
        setBatchJobs((prev) =>
          prev.map((j) => (j.id === nextJob.id ? { ...j, status: 'rendering', percent: 0 } : j)),
        );

        try {
          await invoke<string>('render_lyrics_video', {
            lines: nextJob.lines,
            config: nextJob.config,
            audioPath: nextJob.config.includeAudio ? nextJob.audioPath : null,
            coverPath: nextJob.coverPath,
            title: nextJob.title || null,
            artist: nextJob.artist || null,
            durationSec: nextJob.durationSec,
            preferredVideoId: nextJob.preferredVideoId,
            preferredCoverUrl: nextJob.preferredCoverUrl,
            outputPath: nextJob.outputPath,
          });
          setBatchJobs((prev) =>
            prev.map((j) => (j.id === nextJob.id ? { ...j, status: 'done', percent: 100 } : j)),
          );
        } catch (err) {
          const msg = err instanceof Error ? err.message : String(err);
          const wasCancelled = batchCancelledRef.current || msg.toLowerCase().includes('отмен');
          setBatchJobs((prev) =>
            prev.map((j) =>
              j.id === nextJob.id
                ? {
                    ...j,
                    status: wasCancelled ? 'cancelled' : 'error',
                    error: wasCancelled ? undefined : msg,
                  }
                : j,
            ),
          );
          if (wasCancelled) break;
        }
      }
    } finally {
      activeBatchJobIdRef.current = null;
      setBatchRunning(false);
    }
  }, [batchRunning]);

  const handleSaveHistory = useCallback(
    (snap: {
      source: ProviderResult;
      title: string;
      artist: string;
      durationSec: number | null;
      coverUrl: string | null;
      preferredVideoId: string | null;
      config: AnimationConfig;
    }) => {
      if (!snap.title.trim() && !snap.artist.trim()) return;
      const entry: TrackHistoryEntry = {
        id: `${snap.title.trim().toLowerCase()}|${snap.artist.trim().toLowerCase()}`,
        title: snap.title.trim() || 'Без названия',
        artist: snap.artist.trim(),
        durationSec: snap.durationSec,
        coverUrl: snap.coverUrl,
        preferredVideoId: snap.preferredVideoId,
        sourceName: snap.source.name,
        syncType: snap.source.syncType,
        updatedAtMs: Date.now(),
        sourceSnapshot: snap.source,
        configSnapshot: snap.config,
      };
      invoke<TrackHistoryEntry[]>('upsert_history_entry', { entry })
        .then((updated) => setHistory(updated))
        .catch(() => {});
    },
    [],
  );

  const handleDeleteHistory = async (id: string) => {
    try {
      const updated = await invoke<TrackHistoryEntry[]>('delete_history_entry', { id });
      setHistory(updated);
    } catch {
      // ignore
    }
  };

  const handleOpenHistoryEntry = (entry: TrackHistoryEntry) => {
    setHistoryOpen(false);
    setDirectSession({
      source: entry.sourceSnapshot,
      title: entry.title,
      artist: entry.artist,
      durationSec: entry.durationSec,
      preferredVideoId: entry.preferredVideoId,
      preferredCoverUrl: entry.coverUrl,
      initialConfig: entry.configSnapshot ?? null,
    });
    setStudioOpen(true);
  };

  const handleOpenLocalFiles = async () => {
    setError(null);
    try {
      const pickedLyrics = await open({
        multiple: false,
        title: 'Выберите файл текста (.lrc / .ttml / .srt / .txt)',
        filters: [{ name: 'Текст песни', extensions: ['lrc', 'ttml', 'xml', 'srt', 'txt'] }],
      });
      if (!pickedLyrics || Array.isArray(pickedLyrics)) return;
      const imported = await invoke<ProviderResult>('import_lyrics_file', {
        sourcePath: pickedLyrics,
      });

      const pickedAudio = await open({
        multiple: false,
        title: 'Выберите аудиофайл (опционально — можно пропустить)',
        filters: [
          {
            name: 'Аудиофайлы',
            extensions: ['mp3', 'wav', 'flac', 'm4a', 'aac', 'ogg', 'opus'],
          },
        ],
      });
      let localAudio: AudioTrackInfo | null = null;
      if (pickedAudio && !Array.isArray(pickedAudio)) {
        localAudio = await invoke<AudioTrackInfo>('load_local_audio', {
          sourcePath: pickedAudio,
        });
      }

      setDirectSession({
        source: imported,
        title: imported.matchedTitle || localAudio?.title || 'Локальный трек',
        artist: imported.matchedArtist || '',
        durationSec: localAudio ? Math.round(localAudio.durationSec) : null,
        preferredVideoId: null,
        preferredCoverUrl: null,
        initialAudioInfo: localAudio,
      });
      setStudioOpen(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleInputPresenceChange = useCallback((hasText: boolean) => {
    setHasTyped(hasText);
    if (hasText) {
      setHistoryOpen(false);
    } else {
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
    setDirectSession(null);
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

  if (studioOpen && directSession) {
    return (
      <LyricsStudio
        source={directSession.source}
        title={directSession.title}
        artist={directSession.artist}
        durationSec={directSession.durationSec}
        preferredVideoId={directSession.preferredVideoId}
        preferredCoverUrl={directSession.preferredCoverUrl}
        initialConfig={directSession.initialConfig}
        initialAudioInfo={directSession.initialAudioInfo}
        batchJobs={batchJobs}
        batchRunning={batchRunning}
        onAddBatchJob={handleAddBatchJob}
        onStartBatch={handleStartBatch}
        onCancelBatch={handleCancelBatch}
        onRemoveBatchJob={handleRemoveBatchJob}
        onClearDoneBatch={handleClearDoneBatch}
        onSaveHistory={handleSaveHistory}
        onBack={() => {
          setStudioOpen(false);
          setDirectSession(null);
        }}
      />
    );
  }

  if (studioOpen && data && activeSource) {
    return (
      <LyricsStudio
        source={activeSource}
        title={activeSource.matchedTitle || data.resolved.title}
        artist={activeSource.matchedArtist || data.resolved.artist}
        durationSec={activeSource.matchedDurationSec ?? data.resolved.durationSec}
        preferredVideoId={trackHints.videoId}
        preferredCoverUrl={trackHints.coverUrl}
        batchJobs={batchJobs}
        batchRunning={batchRunning}
        onAddBatchJob={handleAddBatchJob}
        onStartBatch={handleStartBatch}
        onCancelBatch={handleCancelBatch}
        onRemoveBatchJob={handleRemoveBatchJob}
        onClearDoneBatch={handleClearDoneBatch}
        onSaveHistory={handleSaveHistory}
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

        {!hasResultsStage && (
          <div className="home-extras">
            <div className="home-quick-actions">
              <button
                type="button"
                className="home-circle-btn"
                onClick={handleOpenLocalFiles}
                title="Открыть свои файлы (.lrc / .ttml + аудио)"
                aria-label="Открыть свои файлы"
              >
                <Upload size={15} />
              </button>

              <button
                type="button"
                className={`home-circle-btn ${historyOpen ? 'active' : ''}`}
                onClick={() => setHistoryOpen((v) => !v)}
                title="Недавние треки"
                aria-label="Недавние треки"
                aria-expanded={historyOpen}
              >
                <History size={15} />
              </button>

              <button
                type="button"
                className="home-circle-btn"
                onClick={() => invoke('open_live_lyrics_window').catch(() => {})}
                title="Live-текст в отдельном окне (Spotify / OBS)"
                aria-label="Live-текст (Spotify / OBS)"
              >
                <Radio size={15} />
              </button>
            </div>

            <div className={`history-collapse ${historyOpen ? 'open' : ''}`} aria-hidden={!historyOpen}>
              <div className="history-collapse-inner">
                <div className="history-dropdown">
                  {history.length === 0 ? (
                    <div className="history-empty">Пока нет недавних треков</div>
                  ) : (
                    <div className="history-list">
                      {history.map((item) => (
                        <div
                          key={item.id}
                          className="history-row"
                          onClick={() => handleOpenHistoryEntry(item)}
                          role="button"
                          tabIndex={historyOpen ? 0 : -1}
                          onKeyDown={(e) => {
                            if (e.key === 'Enter' || e.key === ' ') {
                              e.preventDefault();
                              handleOpenHistoryEntry(item);
                            }
                          }}
                        >
                          <div className="history-chip-icon">
                            {item.sourceSnapshot?.origin === 'Local' ? (
                              <FileText size={13} />
                            ) : (
                              <Music2 size={13} />
                            )}
                          </div>
                          <div className="history-chip-text">
                            <span className="history-chip-title">{item.title}</span>
                            <span className="history-chip-sub">
                              {item.artist || item.sourceName}
                            </span>
                          </div>
                          <button
                            type="button"
                            className="history-chip-del"
                            tabIndex={historyOpen ? 0 : -1}
                            onClick={(e) => {
                              e.stopPropagation();
                              handleDeleteHistory(item.id);
                            }}
                            aria-label="Удалить из истории"
                          >
                            <X size={12} />
                          </button>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              </div>
            </div>
          </div>
        )}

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
                    onGenerate={() => {
                      setDirectSession(null);
                      setStudioOpen(true);
                    }}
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
