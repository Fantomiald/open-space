import { createPortal } from 'react-dom';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { PowerIcon, RefreshIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';

export function AccountActionItems({ onPick, onLogout }: { onPick: () => void; onLogout: () => void }) {
  const account = useSessions((s) => s.claudeAccount);
  const words = t.settings.prefs.rows.account;
  if (!account) return null;
  const busy = !!account.busy;
  return (
    <>
      <button type="button" role="menuitem" disabled={busy} aria-busy={account.busy === 'login' || undefined} onClick={() => { onPick(); useSessions.getState().claudeLogin(); }}>
        <RefreshIcon />{account.busy === 'login' ? words.waiting : account.loggedIn ? words.switch : words.login}
      </button>
      {account.loggedIn && (
        <button type="button" role="menuitem" disabled={busy} onClick={() => { onPick(); onLogout(); }}>
          <PowerIcon />{words.logout}
        </button>
      )}
    </>
  );
}

export function LogoutWarning({ onClose }: { onClose: () => void }) {
  const words = t.settings.prefs.rows.account;
  const logout = () => { onClose(); useSessions.getState().claudeLogout(); };
  return createPortal(
    <Modal title={words.logoutQuestion} onClose={onClose}>
      <p className="cp-muted">{words.logoutWarning}</p>
      <div className="cp-form__actions">
        <button type="button" className="cp-button" onClick={onClose}>{t.settings.prefs.update.cancel}</button>
        <button type="button" className="cp-button" data-variant="primary" data-autofocus onClick={logout}>{words.logout}</button>
      </div>
    </Modal>,
    document.body,
  );
}
