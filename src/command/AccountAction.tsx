import { createPortal } from 'react-dom';
import { MAIN_ACCOUNT, needsSignIn, type AccountInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { LogoutIcon, LoginIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';

export function SignInButton({ account, primary = false, small = false }: { account: AccountInfo; primary?: boolean; small?: boolean }) {
  const mainAccount = useSessions((s) => s.claudeAccount);
  const main = account.id === MAIN_ACCOUNT;
  const signingIn = (main ? mainAccount?.busy : account.busy) === 'login';
  const words = t.common.accounts;
  const signIn = () => { const store = useSessions.getState(); if (main) store.claudeLogin(); else store.accountLogin(account.id); };
  return (
    <button type="button" className="cp-button" data-variant={primary ? 'primary' : undefined} data-size={small ? 'small' : undefined} title={signingIn ? words.signingIn : words.addHint} onClick={signIn}>
      <LoginIcon />{signingIn ? words.reopenSignIn : account.expired ? words.signInAgain : words.login}
    </button>
  );
}

export function AccountActionItems({ onPick, onLogout }: { onPick: () => void; onLogout: () => void }) {
  const account = useSessions((s) => s.claudeAccount);
  const refused = useSessions((s) => s.accounts.some((each) => each.id === MAIN_ACCOUNT && needsSignIn(each)));
  const words = t.settings.prefs.rows.account;
  if (!account) return null;
  const busy = !!account.busy;
  return (
    <>
      <button type="button" role="menuitem" disabled={busy} aria-busy={account.busy === 'login' || undefined} onClick={() => { onPick(); useSessions.getState().claudeLogin(); }}>
        <LoginIcon />{account.busy === 'login' ? words.waiting : account.loggedIn && !refused ? words.switch : words.login}
      </button>
      {account.loggedIn && (
        <button type="button" role="menuitem" disabled={busy} onClick={() => { onPick(); onLogout(); }}>
          <LogoutIcon />{words.logout}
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
