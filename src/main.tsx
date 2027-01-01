import { createRoot } from 'react-dom/client';
import '@fontsource-variable/plus-jakarta-sans';
import '@fontsource-variable/inter';
import '@fontsource-variable/geist';
import '@fontsource-variable/jetbrains-mono';
import '@xyflow/react/dist/base.css';
import './design/tokens.css';
import './design/components.css';
import './design/sheet.css';
import './design/place.css';
import './design/redesign-focus.css';
import './design/redesign-settings.css';
import './design/redesign-launcher.css';
import './design/redesign-dashboards.css';
import './design/redesign-pipelines.css';
import './design/live-flow.css';
import './design/redesign-automata.css';
import './design/redesign-recap.css';
import './design/computer.css';
import './design/git.css';
import './design/addons.css';
import './design/devices.css';
import './design/onboarding.css';
import './design/frame.css';
import './design/redesign-mobile.css';
import './design/fibre.css';
import './design/agent-light.css';
import './design/messages.css';
import './design/open-tabs.css';
import './design/work-panel.css';
import './design/session-list.css';
import './design/session-row.css';
import './design/wallpaper.css';
import './design/banner-studio.css';
import './design/tiles.css';
import './design/tour.css';
import './design/film.css';
import './design/first-steps.css';
import { App } from './App.tsx';
import { ErrorBoundary } from './command/ErrorBoundary.tsx';
import { OutApp } from './command/OutApp.tsx';
import { outTarget } from './state/out.ts';
import { unlockChime } from './lib/chime.ts';
import { trackViewport } from './lib/viewport.ts';
import { connect } from './net/connection.ts';
import { useSessions } from './state/sessions.ts';

connect();
trackViewport();
// browsers keep the page silent until it gets a click or a key press
for (const type of ['pointerdown', 'keydown']) window.addEventListener(type, unlockChime, { passive: true });
/** The page in the user's language: mounted again when it changes, so every text is read again (see src/i18n). */
function Root() {
  const language = useSessions((s) => s.language);
  if (outTarget) return <OutApp key={language} target={outTarget} />;
  return <App key={language} />;
}

createRoot(document.getElementById('root')!).render(<ErrorBoundary><Root /></ErrorBoundary>);
