import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import { startShell } from './android';
import './styles.css';

startShell();

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
