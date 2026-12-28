import { IlveUpdate } from './components/IlveUpdate'
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import './index.css';

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
    <IlveUpdate />
  </StrictMode>,
);
