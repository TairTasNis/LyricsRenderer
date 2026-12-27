import { useState, type FormEvent } from 'react';
import { Loader2, Search, SlidersHorizontal, X } from 'lucide-react';

interface SearchBarProps {
  loading: boolean;
  onSearch: (params: { q: string; artist: string; duration: string }) => void;
}

export function SearchBar({ loading, onSearch }: SearchBarProps) {
  const [query, setQuery] = useState('');
  const [artist, setArtist] = useState('');
  const [duration, setDuration] = useState('');
  const [showExtras, setShowExtras] = useState(false);

  const hasInput = Boolean(query.trim() || artist.trim());

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    if (!hasInput || loading) return;
    onSearch({ q: query.trim(), artist: artist.trim(), duration: duration.trim() });
  };

  const handleClear = () => {
    setQuery('');
    setArtist('');
    setDuration('');
  };

  return (
    <form className="search-wrap" onSubmit={handleSubmit}>
      <div className="search-bar">
        <span className="search-icon" aria-hidden="true">
          <Search size={18} strokeWidth={2} />
        </span>
        <input
          type="text"
          className="search-input"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Название, автор, 3:20..."
          aria-label="Поиск текста песни"
          autoFocus
        />
        {(query || artist || duration) && (
          <button
            type="button"
            className="icon-btn"
            onClick={handleClear}
            title="Очистить"
            aria-label="Очистить"
          >
            <X size={16} />
          </button>
        )}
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
        <button type="submit" className="submit-btn" disabled={!hasInput || loading}>
          {loading ? <Loader2 size={16} className="spinner" /> : 'Найти'}
        </button>
      </div>

      {showExtras && (
        <div className="extra-fields">
          <input
            type="text"
            className="extra-input"
            value={artist}
            onChange={(e) => setArtist(e.target.value)}
            placeholder="Автор (необязательно)"
            aria-label="Автор"
          />
          <input
            type="text"
            className="extra-input"
            value={duration}
            onChange={(e) => setDuration(e.target.value)}
            placeholder="Длительность 3:20"
            aria-label="Длительность"
          />
        </div>
      )}
    </form>
  );
}
