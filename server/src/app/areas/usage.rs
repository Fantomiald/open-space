//! Costs and absences.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use jiff::tz::TimeZone;
use shared::types::{AgentTurn, ClientMessage, CostReport, Hello, Num, OwnMessage};
use tokio::task::spawn_local;
use tokio::time::sleep;

use super::{Area, Asker};
use crate::agents::specs::agent_usage::AgentUsage;
use crate::app::hub::{Hub, Page};
use crate::base::now_ms;
use crate::usage::absence::AbsenceWatch;
use crate::usage::ledger::{UsageLedger, UsageOptions};

const AWAY_MS: f64 = 15.0 * 60_000.0;

fn log(hub: &Rc<Hub>) -> Box<dyn Fn(&str)> {
    let hub = hub.clone();
    Box::new(move |message| hub.log(message, None))
}

pub struct Usage {
    hub: Rc<Hub>,
    ledger: Rc<UsageLedger>,
    agents: RefCell<AgentUsage>,
    absence: RefCell<AbsenceWatch>,
}

impl Usage {
    pub fn new(hub: &Rc<Hub>) -> Self {
        let config = hub.config();
        let ledger = UsageLedger::new(UsageOptions {
            home: PathBuf::from(&hub.home),
            cache_file: config.data_dir.join("usage-cache.json"),
            log: log(hub),
            now: Box::new(now_ms),
            zone: TimeZone::system(),
        });
        let agents = AgentUsage::new(config.data_dir.join("agent-usage.json"), log(hub), Box::new(now_ms));
        let absence = AbsenceWatch::new(config.data_dir.join("absence.json"), log(hub), now_ms());
        Self { hub: hub.clone(), ledger, agents: RefCell::new(agents), absence: RefCell::new(absence) }
    }

    fn with_agents(&self, mut report: CostReport) -> CostReport {
        report.agents = Some(self.agents.borrow().all());
        report
    }

    /// A turn ended on another agent than Claude Code.
    pub fn agent_turn(&self, turn: AgentTurn) {
        self.agents.borrow_mut().record(&turn);
    }

    async fn write_results(&self, since: f64) {
        let (enabled, language) = {
            let settings = self.hub.settings.borrow();
            (settings.preferences.absence_recap, settings.preferences.language.clone().unwrap_or(shared::types::Language::Fr))
        };
        if !enabled {
            return;
        }
        if let Some(app) = self.hub.app() {
            app.sessions.manager.write_results(since, &language).await;
        }
    }

    /// The user touched a page.
    pub fn user_active(&self) {
        let absence = self.absence.borrow_mut().active(now_ms());
        let Some(absence) = absence else { return };
        self.hub.broadcast(OwnMessage::Absence { absence: absence.clone() });
        let hub = Rc::downgrade(&self.hub);
        spawn_local(async move {
            if let Some(app) = hub.upgrade().and_then(|hub| hub.app()) {
                app.usage.write_results(absence.from.0).await;
            }
        });
    }
}

impl Area for Usage {
    async fn start(&self) -> std::io::Result<()> {
        let hub = Rc::downgrade(&self.hub);
        spawn_local(async move {
            loop {
                sleep(Duration::from_secs(60)).await;
                let Some(hub) = hub.upgrade() else { return };
                if hub.stopping() {
                    return;
                }
                let Some(app) = hub.app() else { return };
                let active_at = app.usage.absence.borrow().active_at;
                if now_ms() as f64 - active_at >= AWAY_MS {
                    app.usage.write_results(active_at).await;
                }
            }
        });
        Ok(())
    }

    fn listening(&self) {
        let ledger = self.ledger.clone();
        spawn_local(async move {
            ledger.report(false).await;
        });
    }

    fn hello(&self, hello: &mut Hello, _page: &Page) -> Vec<OwnMessage> {
        hello.absence = Some(self.absence.borrow().absence.clone());
        hello.active_at = Some(Num(self.absence.borrow().active_at));
        Vec::new()
    }

    async fn shutdown(&self) {
        self.absence.borrow_mut().save(now_ms());
    }

    async fn handle(&self, message: ClientMessage, from: &Asker) -> Result<Option<ClientMessage>, String> {
        let ClientMessage::Costs { fresh } = message else { return Ok(Some(message)) };
        let fresh = fresh == Some(true);
        if self.ledger.needs_scan(fresh)
            && let Some(report) = self.ledger.current()
        {
            self.hub.send(&from.page, OwnMessage::Costs { report: self.with_agents(CostReport { scanning: true, ..report }) });
        }
        if let Some(report) = self.ledger.report(fresh).await {
            self.hub.send(&from.page, OwnMessage::Costs { report: self.with_agents(report) });
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use futures_util::StreamExt;
    use serde_json::Value;
    use shared::types::{ClientMessage, Num};
    use tokio::io::duplex;
    use tokio::task::LocalSet;
    use tokio_tungstenite::WebSocketStream;
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::protocol::Role;

    use super::*;
    use crate::app::areas::Asker;
    use crate::web::http::socket;
    use crate::web::security::Principal;

    /// the page asking for costs gets a report
    #[tokio::test]
    async fn costs_are_sent_to_the_page_that_asks() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                let (near, far) = duplex(1 << 20);
                let (client, _) = socket::open(WebSocketStream::from_raw_socket(socket::Metered::new(near), Role::Server, None).await);
                let page = app.hub.join(client, &Principal::Master, false, "127.0.0.1".to_owned());
                let from = Asker { page, from_device: false };
                app.usage.agent_turn(AgentTurn {
                    at: Num(now_ms() as f64),
                    provider: "codex".to_owned(),
                    model: "fake-small".to_owned(),
                    project: "/work/app".to_owned(),
                    tokens: None,
                    cost_usd: None,
                });
                let left = app.usage.handle(ClientMessage::Costs { fresh: Some(false) }, &from).await.unwrap();
                assert!(left.is_none(), "the costs message was not taken");
                let mut screen = WebSocketStream::from_raw_socket(far, Role::Client, None).await;
                let answer = screen.next().await.expect("an answer").expect("connected");
                let Message::Text(text) = answer else { panic!("not a text answer") };
                let answer: Value = serde_json::from_str(&text).unwrap();
                assert_eq!(answer["t"], "costs");
                assert!(answer["report"]["generatedAt"].is_number(), "{answer}");
                assert_eq!(answer["report"]["agents"][0]["provider"], "codex", "{answer}");
                assert!(folder.path().join("agent-usage.json").exists(), "the turn was not saved");
            })
            .await;
    }

    /// activity after a long absence is saved with the absence that ended
    #[tokio::test]
    async fn activity_saves_the_absence_that_ended() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                std::fs::write(folder.path().join("absence.json"), r#"{"activeAt":1,"absence":null}"#).unwrap();
                let app = crate::app::tests::app(folder.path());
                app.usage.user_active();
                let saved: Value = serde_json::from_str(&std::fs::read_to_string(folder.path().join("absence.json")).unwrap()).unwrap();
                assert!(saved["activeAt"].as_f64().is_some_and(|at| at > 1.0), "{saved}");
                assert_eq!(saved["absence"]["from"], 1, "{saved}");
            })
            .await;
    }

    /// the last activity is saved when the server stops
    #[tokio::test]
    async fn shutdown_saves_the_last_activity() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                app.usage.shutdown().await;
                assert!(folder.path().join("absence.json").exists(), "the last activity was not saved");
            })
            .await;
    }

    /// the figures sent while the transcripts are read again say so
    #[tokio::test]
    async fn a_report_sent_before_the_reading_is_over_says_it_is_still_reading() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let app = crate::app::tests::app(folder.path());
                let (near, far) = duplex(1 << 20);
                let (client, _) = socket::open(WebSocketStream::from_raw_socket(socket::Metered::new(near), Role::Server, None).await);
                let page = app.hub.join(client, &Principal::Master, false, "127.0.0.1".to_owned());
                let from = Asker { page, from_device: false };
                app.usage.ledger.report(false).await;
                app.usage.handle(ClientMessage::Costs { fresh: Some(true) }, &from).await.unwrap();
                let mut screen = WebSocketStream::from_raw_socket(far, Role::Client, None).await;
                let mut said = Vec::new();
                for _ in 0..2 {
                    let Message::Text(text) = screen.next().await.expect("an answer").expect("connected") else { panic!("not a text answer") };
                    said.push(serde_json::from_str::<Value>(&text).unwrap()["report"]["scanning"].clone());
                }
                assert_eq!(said, [Value::Bool(true), Value::Bool(false)]);
            })
            .await;
    }
}
