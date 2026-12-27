//! The browsers a session's process gets, the Mac apps with them, and the relaunch when they change.

use shared::types::{AccountsBrowser, OfficeEvent};

use crate::browser::session::has_shared_browser;
use crate::computer::tools::{COMPUTER_TOOLS, has_computer_server, with_computer_server};
use crate::i18n::st;
use crate::mcp::server::BrowserSwitch;
use crate::sessions::manager::{BrowserLaunch, Relaunch, SessionManager};

impl SessionManager {
    /// The browsers a session's process gets when it starts now: the browser of the accounts it uses, its own choice or
    /// the setting's. With them, the Mac apps when the session has them on (Claude Code only: never another agent).
    pub(crate) fn browser_launch(&self, id: &str) -> BrowserLaunch {
        let Some(info) = self.get(id).map(|session| session.snapshot()) else { return BrowserLaunch::default() };
        let accounts = info.accounts_browser.unwrap_or_else(|| self.deps.accounts_browser());
        let mut browsers = self.deps.browser_mcp(id, info.untrusted == Some(true), accounts);
        if info.provider.is_none()
            && let Some(computer) = self.deps.computer_mcp(id)
        {
            browsers.mcp_config = Some(with_computer_server(browsers.mcp_config.as_deref(), &computer));
        }
        browsers
    }

    /// The tools a process launched with these browsers uses without asking: Snowkite checks each action on the Mac itself,
    /// Claude Code is not to ask again for each one.
    pub(crate) fn tools_allowed_with(&self, browsers: &BrowserLaunch) -> Vec<String> {
        has_computer_server(browsers.mcp_config.as_deref()).then(|| COMPUTER_TOOLS.to_owned()).into_iter().collect()
    }

    fn launched(&self, id: &str) -> Option<BrowserLaunch> {
        self.state.borrow().launched_browsers.get(id).cloned()
    }

    /// Whether the process a session runs was launched with other browsers than it would get now.
    fn browsers_changed(&self, id: &str) -> bool {
        let Some(launched) = self.launched(id) else { return false };
        let wanted = self.browser_launch(id);
        let shared = |browsers: &BrowserLaunch| has_shared_browser(browsers.mcp_config.as_deref());
        let computer = |browsers: &BrowserLaunch| has_computer_server(browsers.mcp_config.as_deref());
        launched.chrome != wanted.chrome || shared(&launched) != shared(&wanted) || computer(&launched) != computer(&wanted)
    }

    fn computer_switched(&self, id: &str) -> bool {
        let computer = |browsers: BrowserLaunch| has_computer_server(browsers.mcp_config.as_deref());
        self.launched(id).is_some_and(|launched| computer(launched) != computer(self.browser_launch(id)))
    }

    /// Whether its process was started on another account than the one it is on now.
    fn launched_on_other_account(&self, id: &str) -> bool {
        let launched = self.state.borrow().launched_accounts.get(id).cloned();
        launched.is_some_and(|launched| launched != self.account_of(id))
    }

    /// A session's process runs with other browsers than it now gets (or on another account): released while it waits, so
    /// that its next message starts with them (--resume, the conversation goes on); at work, or keeping its process
    /// (Remote Control, background work), once a turn of it is over.
    pub(crate) fn switch_browsers(&self, id: &str) {
        let account = self.launched_on_other_account(id);
        let asked = self.state.borrow().relaunch_requests.get(id).cloned();
        let always = asked.as_ref().is_some_and(|asked| asked.always);
        let session = self.get(id).filter(|session| session.alive() && (account || always || self.browsers_changed(id)));
        let Some(session) = session else {
            let mut state = self.state.borrow_mut();
            state.switching_browsers.remove(id);
            state.relaunch_requests.remove(id);
            return;
        };
        let switched = match asked {
            Some(asked) => session.relaunch(asked.note, st().sessions.stopped.relaunched),
            None => session.release(&self.release_note(id, account), None),
        };
        let mut state = self.state.borrow_mut();
        if switched {
            state.switching_browsers.remove(id);
            state.relaunch_requests.remove(id);
        } else {
            state.switching_browsers.insert(id.to_owned());
        }
    }

    fn release_note(&self, id: &str, account: bool) -> String {
        if account {
            let name = self.deps.accounts().map(|accounts| accounts.name_of(&self.account_of(id))).unwrap_or_default();
            return (st().sessions.stopped.account)(&name);
        }
        if self.computer_switched(id) { st().sessions.stopped.computer } else { st().sessions.stopped.browser }.to_owned()
    }

    /// The Mac apps of a session were turned on or off: its process gets them, or loses them, as for its browsers.
    pub fn computer_changed(&self, id: &str) {
        self.switch_browsers(id);
    }

    /// The browser of the user's accounts this session uses; the setting's own: it follows the setting again.
    pub fn set_accounts_browser(&self, id: &str, browser: AccountsBrowser) -> Result<(), String> {
        let session = self.session(id)?;
        session.set_accounts_browser(Some(browser).filter(|browser| *browser != self.deps.accounts_browser()));
        self.switch_browsers(id);
        Ok(())
    }

    /// switch_browser, once the user said yes to it: the session goes on with that browser right after its turn, without
    /// waiting for a message (an automaton's run has nobody to send one), Remote Control included. `Same` when it
    /// already has it.
    pub fn switch_browser_on_request(&self, id: &str, browser: AccountsBrowser) -> Result<BrowserSwitch, String> {
        // called during the session's turn: set_accounts_browser leaves the switch for its end
        self.set_accounts_browser(id, browser.clone())?;
        Ok(self.relaunch_with_browsers(id, (st().prompt.browser_switched)(browser.as_str())))
    }

    /// use_mac_apps, once the Mac's apps are on for the session: it goes on with them right after its turn.
    pub fn mac_apps_on_request(&self, id: &str) -> BrowserSwitch {
        self.relaunch_with_browsers(id, st().prompt.mac_apps_on.to_owned())
    }

    fn relaunch_with_browsers(&self, id: &str, note: String) -> BrowserSwitch {
        if !self.browsers_changed(id) {
            return BrowserSwitch::Same;
        }
        let mut state = self.state.borrow_mut();
        state.relaunch_requests.insert(id.to_owned(), Relaunch { note, always: false });
        state.switching_browsers.insert(id.to_owned());
        BrowserSwitch::Switching
    }

    /// The session goes on with `note` on a new process, which gets the tools connected meanwhile: now, or once its turn is
    /// over.
    pub fn go_on_relaunched(&self, id: &str, note: &str) {
        let Some(session) = self.get(id) else { return };
        if !session.alive() {
            if let Err(why) = session.send(note, Vec::new(), Vec::new(), false) {
                session.announce(OfficeEvent::Note { text: why });
            }
            return;
        }
        self.state.borrow_mut().relaunch_requests.insert(id.to_owned(), Relaunch { note: note.to_owned(), always: true });
        self.switch_browsers(id);
    }

    /// Preferences.accountsBrowser changed: the sessions without a choice of their own switch.
    pub fn accounts_browser_changed(&self) {
        for session in self.all() {
            let info = session.snapshot();
            if info.accounts_browser.is_none() {
                self.switch_browsers(&info.id);
            }
        }
    }

    /// Whether the session's process was given the shared browser.
    pub fn has_shared_browser(&self, id: &str) -> bool {
        has_shared_browser(self.launched(id).and_then(|launched| launched.mcp_config).as_deref())
    }
}
