import { StrictMode, lazy, Suspense } from 'react';
import { createRoot } from 'react-dom/client';
import { isMobile } from './platform';

// The phone and tablet app (Home, drawer, two panes) or the desktop app; each
// loads only its own code, so a phone's cold start doesn't wait for the desktop's.
const Root = lazy(() => (isMobile ? import('./phone/PhoneApp') : import('./App')));

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Suspense fallback={null}>
      <Root />
    </Suspense>
  </StrictMode>,
);
