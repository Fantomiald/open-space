import { createRoot } from 'react-dom/client';
import '@fontsource-variable/plus-jakarta-sans';
import '@fontsource-variable/inter';
import '@fontsource-variable/geist';
import '@fontsource-variable/jetbrains-mono';
import '@xyflow/react/dist/base.css';
import './design/tokens.css';
import './design/components.css';
import './design/redesign-focus.css';
import './design/redesign-settings.css';
import './design/redesign-launcher.css';
import './design/redesign-dashboards.css';
import './design/redesign-pipelines.css';
import './design/redesign-automata.css';
import './design/redesign-recap.css';
import './design/computer.css';
import './design/git.css';
import './design/addons.css';
import './design/devices.css';
import './design/onboarding.css';
import './design/redesign-mobile.css';
import './design/fibre.css';
import './design/messages.css';
import './design/open-tabs.css';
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
const insetTitleBar = !outTarget && !!window.openSpaceDesktop?.insetTitleBar;
const placeTitleBar = () => {
  if (insetTitleBar && window.outerHeight < screen.height) document.documentElement.dataset.titlebar = 'inset';
  else delete document.documentElement.dataset.titlebar;
};
placeTitleBar();
if (insetTitleBar) window.addEventListener('resize', placeTitleBar);
// browsers keep the page silent until it gets a click or a key press
for (const type of ['pointerdown', 'keydown']) window.addEventListener(type, unlockChime, { passive: true });
/** The page in the user's language: mounted again when it changes, so every text is read again (see src/i18n). */
function Root() {
  const language = useSessions((s) => s.language);
  if (outTarget) return <OutApp key={language} target={outTarget} />;
  return <>{insetTitleBar && <div className="cp-titlebar" aria-hidden="true" />}<App key={language} /></>;
}

createRoot(document.getElementById('root')!).render(<ErrorBoundary><Root /></ErrorBoundary>);
