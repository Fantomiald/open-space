//! Who takes over a session the usage limit stopped: on its own when the settings say so, else the question asked once for
//! every session of the same limit, and the way back once it has reset.

use shared::accounts::providers::{LimitedSession, RelayAccount, account_relay, agents_at_limit, is_provider, is_worker_cli, relay_account, relay_list, relay_order, saved_relays};
use shared::lists::js::once;
use shared::lists::session_names::display_name;
use shared::types::{LimitChoice, LimitDirection, LimitQuestion, Num, OwnMessage, Provider, Relay, SessionInfo, SwitchReason};

use crate::agents::specs::labels::agent_label;
use crate::agents::specs::limit_question::{LimitDetails, LimitText, choice_account, limit_question_text};
use crate::i18n::st;
use crate::sessions::manager::SessionManager;

fn on(info: &SessionInfo) -> &str {
    info.provider.as_deref().unwrap_or("claude")
}

/// Who moves a paused session to another account: only the user's own choice stops its sub-agents and background work.
#[derive(Clone, Copy)]
enum Move {
    Automatic,
    Chosen,
}

impl SessionManager {
    /// The usage limit paused a session: it goes on now with the first account or agent of the order that can take it,
    /// its conversation kept, else the user is asked. An account the user chose by hand is never left for another one.
    pub(crate) fn fall_back(&self, id: &str) {
        let Some(session) = self.get(id).filter(|session| session.paused()) else { return };
        // the limit is that of the account the user just took it off, its process not replaced yet. Not after a refused
        // start: going on again at once would be refused again, and pause again, without end
        if session.get().info.account_chosen && !session.get().start_refused && self.account_changed(id) && self.go_on_moved(id) {
            return;
        }
        let taken = self.automatic_relays(&session.snapshot()).iter().any(|relay| match relay_account(relay) {
            Some(account) => self.go_on_account(id, account, Move::Automatic),
            None => self.switch_provider(id, relay, SwitchReason::Limit, false).unwrap_or_default(),
        });
        if !taken {
            self.offer_agents(id);
        }
    }

    /// The limit of the agent a session left has reset: back to it at once (Preferences.providerFallback), or the user is
    /// asked, once for every session that left it. An agent not signed in (or not found yet, as the server starts) is
    /// tried again later (arm_limit_timer).
    pub(super) fn origin_is_back(&self, id: &str, agent: &str) {
        if agent != "claude" && !self.deps.agents_ready().iter().any(|ready| ready == agent) {
            return;
        }
        let Some(session) = self.get(id) else { return };
        session.origin_back();
        let account = if agent == "claude" { self.account_of(id) } else { format!("agent:{agent}") };
        let answered = {
            let mut state = self.state.borrow_mut();
            state.limit_questions.forget(&account, &LimitDirection::Away);
            state.limit_questions.answered(&account, &LimitDirection::Back, self.deps.now()).and_then(|question| question.answer.clone())
        };
        if self.deps.provider_fallback() || answered.as_deref() == Some(agent) {
            if self.switch_provider(id, agent, SwitchReason::Limit, false).unwrap_or_default() {
                self.leave_limit_question(id);
            }
        } else if answered.as_deref() == Some("stay") {
            session.stay_on_provider();
        } else {
            self.ask_limit(&account, LimitDirection::Back, id, None, (agent != "claude").then_some(agent));
        }
        self.limit_questions_changed();
    }

    /// The settings' order of who takes over.
    fn saved_order(&self) -> Vec<Relay> {
        self.deps.provider_fallback_order().unwrap_or_else(|| saved_relays(&[], &[]))
    }

    fn providers_in_order(&self) -> Vec<Provider> {
        let agents: Vec<Provider> = self.saved_order().into_iter().filter(|relay| is_provider(relay)).collect();
        relay_order(&agents, self.deps.default_provider().as_deref().unwrap_or("claude"))
    }

    /// Whether the user lets this account or agent take over (Preferences.relaysOff).
    pub(super) fn takes_over(&self, relay: &str) -> bool {
        !self.deps.relays_off().iter().any(|off| off == relay)
    }

    pub(super) fn relays_in_order(&self) -> Vec<Relay> {
        let accounts = self.deps.accounts();
        let ids = accounts.as_ref().map(|accounts| accounts.ids()).unwrap_or_default();
        let listed: Vec<RelayAccount> = ids.iter().map(|id| RelayAccount { id, paid: accounts.as_ref().is_some_and(|accounts| accounts.on_key(id)) }).collect();
        let agent = self.deps.default_provider().unwrap_or_else(|| "claude".to_owned());
        let preferred = if agent == "claude" { account_relay(&self.deps.default_account()) } else { agent };
        relay_list(&self.saved_order(), &listed, &preferred)
    }

    /// Who a stopped session goes on with without asking, first one first (Preferences.accountFallback,
    /// providerFallback).
    pub(super) fn automatic_relays(&self, info: &SessionInfo) -> Vec<Relay> {
        let unattended = info.trigger.is_some() || info.team.is_some();
        let to_agents = self.deps.provider_fallback() && !unattended;
        let agents = if to_agents { self.relays_for(info) } else { Vec::new() };
        let to_accounts = if info.provider.is_some() { to_agents && self.deps.spawn_process().is_some() } else { self.deps.account_fallback() } && !info.account_chosen;
        let current = self.account_of(&info.id);
        let mut relays = self.relays_in_order();
        if info.provider.is_some() && !relays.contains(&account_relay(&current)) {
            relays.push(account_relay(&current));
        }
        let takes = |relay: &Relay| match relay_account(relay) {
            None => agents.contains(relay),
            Some(account) if account == current => agents.iter().any(|agent| agent == "claude"),
            Some(account) => {
                let Some(accounts) = self.deps.accounts().filter(|accounts| to_accounts && self.takes_over(relay) && self.signed_in(&**accounts, account)) else { return false };
                if accounts.on_key(account) { !unattended && !info.from_run && !accounts.over_budget(account) } else { !self.full(account) }
            }
        };
        relays.retain(takes);
        relays
    }

    /// The agents a usage limit holds now.
    fn agents_limited(&self) -> Vec<String> {
        let sessions = self.list();
        let limited: Vec<LimitedSession> = sessions
            .iter()
            .map(|info| LimitedSession {
                provider: info.provider.as_deref(),
                paused_until: info.paused_until,
                limit_origin: info.limit_origin.as_ref(),
                agent_limits: info.agent_limits.as_ref(),
            })
            .collect();
        agents_at_limit(&limited, self.deps.now())
    }

    /// Who could take a stopped session over now, first one first: never the agent it is on, nor one at its own limit.
    fn relays_for(&self, info: &SessionInfo) -> Vec<Provider> {
        let limited = self.agents_limited();
        let mut ready = if info.untrusted == Some(true) || self.deps.spawn_acp_process().is_none() { Vec::new() } else { self.deps.agents_ready() };
        ready.retain(|cli| Some(cli) != info.provider.as_ref() && !limited.contains(cli) && self.takes_over(cli));
        let claude = info.provider.is_some() && self.takes_over(&account_relay(&self.account_of(&info.id))) && self.claude_can_resume(info);
        let mut relays = self.providers_in_order();
        relays.retain(|each| if each == "claude" { claude } else { ready.contains(each) });
        relays
    }

    /// A usage limit stopped a session and nobody took it over on their own (automatic_relays): it follows what the user
    /// answered for this limit, or joins the question. With nobody to take over, nothing is asked: it waits.
    fn offer_agents(&self, id: &str) {
        let Some(info) = self.get(id).map(|session| session.snapshot()) else { return };
        let limited = info.provider.as_deref();
        if info.trigger.is_some() || info.team.is_some() {
            return;
        }
        let relays = self.relays_for(&info);
        if relays.is_empty() && (limited.is_some() || !self.key_accounts().iter().any(|key| self.takes_over(&account_relay(key)))) {
            return;
        }
        let account = limited.map_or_else(|| self.account_of(id), |agent| format!("agent:{agent}"));
        if self.deps.provider_fallback() && !relays.is_empty() {
            return;
        }
        let answered = {
            let mut state = self.state.borrow_mut();
            state.limit_questions.forget(&account, &LimitDirection::Back);
            state.limit_questions.answered(&account, &LimitDirection::Away, self.deps.now()).and_then(|question| question.answer.clone())
        };
        if let Some(answer) = answered {
            if relays.contains(&answer) {
                let _ = self.switch_provider(id, &answer, SwitchReason::Limit, false);
            }
            if let Some(on_key) = choice_account(Some(&answer))
                && self.other_accounts().iter().any(|account| account == on_key)
                && !self.go_on_account(id, on_key, Move::Automatic)
            {
                self.ask_limit(&account, LimitDirection::Away, id, info.paused_until, limited);
                self.limit_questions_changed();
            }
            return;
        }
        self.ask_limit(&account, LimitDirection::Away, id, info.paused_until, limited);
        self.limit_questions_changed();
    }

    /// Whether a session of a limit question is still where the question found it: paused on the provider at its limit
    /// ('away'), or away from the agent whose limit it left ('back'). One that moved or resumed since is left alone.
    fn still_asked(&self, question: &LimitQuestion, info: &SessionInfo) -> bool {
        let origin = question.agent.as_deref().unwrap_or("claude");
        if question.direction == LimitDirection::Back {
            return info.limit_origin.as_ref().is_some_and(|left| left.agent == origin) && on(info) != origin;
        }
        info.paused_until.is_some() && info.provider == question.agent
    }

    /// Whether Claude is at its own limit for this session: it left Claude for it and the limit has not reset yet.
    fn claude_limited(&self, info: &SessionInfo) -> bool {
        info.limit_origin.as_ref().is_some_and(|origin| origin.agent == "claude" && origin.back_at.is_some_and(|at| at.0 > self.deps.now()))
    }

    /// Whether Claude could take this session back now: Claude Code is there, past the limit the session left it for, and
    /// its account not at its limit.
    fn claude_can_resume(&self, info: &SessionInfo) -> bool {
        self.deps.spawn_process().is_some() && !self.claude_limited(info) && !self.full_at(&self.account_of(&info.id), 1.0)
    }

    /// The user answered a limit question: every session of it goes on with that choice, or only `chosen`, the others
    /// waiting. false: no such open question, none of its sessions chosen, or a choice that cannot be taken now (an agent
    /// not ready, Claude unable to resume, an account gone).
    pub fn limit_answer(&self, question_id: &str, choice: &str, chosen: Option<&[String]>) -> bool {
        let on_key = choice_account(Some(choice));
        if on_key.is_some_and(|wanted| !self.other_accounts().iter().any(|account| account == wanted)) {
            return false;
        }
        if is_worker_cli(choice) && !self.deps.agents_ready().iter().any(|ready| ready == choice) {
            return false;
        }
        let Some(open) = self.open_limit_questions().into_iter().find(|question| question.id == question_id) else { return false };
        let back = open.direction == LimitDirection::Back;
        // Claude may take over one of its sessions at least
        let claude = || open.sessions.iter().any(|id| self.get(id).is_some_and(|session| self.claude_can_resume(&session.snapshot())));
        if choice == "claude" && !claude() {
            return false;
        }
        if !back && is_worker_cli(choice) && self.agents_limited().iter().any(|held| held == choice) {
            return false;
        }
        if back && choice != "stay" && choice != open.agent.as_deref().unwrap_or("claude") {
            return false;
        }
        let going: Vec<&String> = open
            .sessions
            .iter()
            .filter(|&id| chosen.is_none_or(|chosen| chosen.contains(id)) && self.get(id).is_some_and(|session| self.still_asked(&open, &session.snapshot())))
            .collect();
        if chosen.is_some() && going.is_empty() {
            return false;
        }
        {
            let mut state = self.state.borrow_mut();
            state.limit_questions.answer(question_id, choice);
            if going.len() < open.sessions.len() {
                state.limit_questions.forget(&open.account, &open.direction);
            }
        }
        for id in going {
            let Some(session) = self.get(id) else { continue };
            if choice == "stay" {
                if back {
                    session.stay_on_provider();
                }
            } else if let Some(account) = on_key {
                if !back && !self.go_on_account(id, account, Move::Chosen) {
                    let name = self.deps.accounts().map(|accounts| accounts.name_of(account)).unwrap_or_default();
                    session.note((st().sessions.account_refused)(&name));
                    self.ask_limit(&open.account, LimitDirection::Away, id, open.resets_at, open.agent.as_deref());
                }
            } else if is_worker_cli(choice) || (choice == "claude" && self.claude_can_resume(&session.snapshot())) {
                let _ = self.switch_provider(id, choice, SwitchReason::Limit, false);
            }
        }
        self.limit_questions_changed();
        true
    }

    /// The session joins the limit's question; the first one to join asks it, and the phones are told.
    fn ask_limit(&self, account: &str, direction: LimitDirection, id: &str, resets_at: Option<Num>, agent: Option<&str>) {
        let (asked, question) = {
            let mut state = self.state.borrow_mut();
            let asked = state.limit_questions.open().iter().any(|question| question.account == account && question.direction == direction);
            (asked, state.limit_questions.add(account, direction, id, resets_at, agent))
        };
        if !asked {
            let words = self.limit_words(&question);
            self.deps.on_limit_question(question, &words.title, &words.body);
        }
    }

    /// What a limit question says outside the page, as things are now.
    pub fn limit_words(&self, question: &LimitQuestion) -> LimitText {
        let sessions: Vec<SessionInfo> = question.sessions.iter().filter_map(|id| self.get(id)).map(|session| session.snapshot()).collect();
        let details = LimitDetails {
            relays: self.relays_of(question).iter().map(|each| agent_label(each)).collect(),
            running: once(sessions.iter().map(|info| agent_label(on(info)))),
            name: match sessions.as_slice() {
                [alone] => Some(display_name(&alone.name, alone.title.as_deref()).to_owned()),
                _ => None,
            },
        };
        limit_question_text(question, &details)
    }

    /// Who may take over a question's sessions now: whoever could take one of them.
    fn relays_of(&self, question: &LimitQuestion) -> Vec<Provider> {
        let able: Vec<Provider> = question.sessions.iter().filter_map(|id| self.get(id)).flat_map(|session| self.relays_for(&session.snapshot())).collect();
        let mut relays = self.providers_in_order();
        relays.retain(|each| able.contains(each));
        relays
    }

    /// The signed-in accounts on an API key (OpenRouter, DeepSeek…): offered at the limit, paid per use.
    fn key_accounts(&self) -> Vec<String> {
        let Some(accounts) = self.deps.accounts() else { return Vec::new() };
        accounts.ids().into_iter().filter(|id| accounts.on_key(id) && accounts.signed_in(id)).collect()
    }

    /// The accounts a limit question can offer: those on a key, and the subscriptions with room left.
    fn other_accounts(&self) -> Vec<String> {
        let Some(accounts) = self.deps.accounts() else { return Vec::new() };
        let mut others = vec![String::new()];
        others.extend(accounts.ids());
        others.retain(|id| !accounts.on_key(id) && accounts.signed_in(id) && !self.full_at(id, 1.0));
        others.extend(self.key_accounts());
        others.retain(|id| self.takes_over(&account_relay(id)));
        others
    }

    /// A paused session goes on now on this account, its conversation kept; one on an agent comes back to Claude on it.
    /// false: it cannot now.
    fn go_on_account(&self, id: &str, account: &str, by: Move) -> bool {
        let Some(session) = self.get(id) else { return false };
        let current = self.account_of(id);
        let moves = account != current;
        let named = |account: &str| Some(account.to_owned()).filter(|account| !account.is_empty());
        if moves {
            session.set_account(named(account), false);
        }
        let went = if session.get().info.provider.is_some() {
            self.switch_provider(id, "claude", SwitchReason::Limit, false).unwrap_or_default()
        } else {
            let note = self.goes_on_note(account);
            match by {
                Move::Automatic => session.resume_elsewhere(&note),
                Move::Chosen => session.resume_moved(&note),
            }
        };
        if !went && moves {
            session.set_account(named(&current), false);
        }
        went
    }

    /// What a limit question offers now, for the messengers, as each text and its choice: who can take over and the
    /// API-key accounts, or back and stay.
    pub fn limit_options(&self, question: &LimitQuestion, with_accounts: bool) -> Vec<(String, LimitChoice)> {
        let words = &st().messengers;
        if question.direction == LimitDirection::Back {
            let agent = question.agent.as_deref().unwrap_or("claude");
            return vec![((words.limit_back_yes)(&agent_label(agent)), agent.to_owned()), (words.limit_stay.to_owned(), "stay".to_owned())];
        }
        let mut options: Vec<(String, LimitChoice)> = self.relays_of(question).into_iter().map(|each| (agent_label(&each), each)).collect();
        if with_accounts && question.agent.is_none() {
            let accounts = self.deps.accounts();
            let name = |id: &str| accounts.as_ref().map_or_else(|| id.to_owned(), |accounts| accounts.name_of(id));
            let others = self.other_accounts().into_iter().filter(|id| *id != question.account);
            options.extend(others.map(|id| (name(&id), format!("account:{id}"))));
        }
        options.push((words.limit_wait.to_owned(), "wait".to_owned()));
        options
    }

    fn limit_questions_changed(&self) {
        let questions = self.open_limit_questions();
        self.tell(OwnMessage::LimitQuestions { questions });
        self.save();
    }

    /// A session no longer stopped by the limit (resumed, or moved by hand) is no longer one the limit's question moves.
    pub(super) fn leave_limit_question(&self, id: &str) {
        if !self.open_limit_questions().iter().any(|question| question.sessions.iter().any(|session| session == id)) {
            return;
        }
        self.state.borrow_mut().limit_questions.drop_session(id);
        self.limit_questions_changed();
    }
}
