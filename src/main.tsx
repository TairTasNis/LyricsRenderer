import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import { LiveLyricsWindow } from './components/LiveLyricsWindow';
import './index.css';

const isLiveWindow =
  new URLSearchParams(window.location.search).get('window') === 'live';

createRoot(document.getElementById('root')!).render(
  <StrictMode>{isLiveWindow ? <LiveLyricsWindow /> : <App />}</StrictMode>,
);
