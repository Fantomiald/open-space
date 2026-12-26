//! Asking a connected tool, with its refusals told as the services tell them (server/tool-answers.ts `asker`).

use serde_json::Value;

use super::{ServiceError, ToolAccess, one_line, start};
use crate::i18n::st;
use crate::tools::answers::refusal_in;
use crate::tools::calls::{Reason, ToolCallError};

const MAX_SAID: usize = 300;

/// The tools that reach, by name, those the server does not list itself.
pub(super) struct Gateway {
    pub reads: &'static str,
    pub writes: &'static str,
    pub wrap: fn(&str, Value) -> Value,
}

pub(super) struct Asker<'a, T: ToolAccess> {
    pub service: &'static str,
    pub tool: &'a T,
    /// what a write is refused with when the connection only reads
    pub only_reads: &'static str,
    pub gateway: Option<Gateway>,
}

impl<T: ToolAccess> Asker<'_, T> {
    fn told(&self, error: ToolCallError) -> ServiceError {
        if error.reason == Reason::SignedOut {
            return ServiceError::disconnected();
        }
        let (words, named) = refusal_in(&error.message);
        let words = one_line(&words);
        let words = start(&words, MAX_SAID);
        let message = if error.reason == Reason::Refused && !words.is_empty() { (st().mods.services.said)(self.service, words) } else { st().mods.services.unreachable.to_owned() };
        ServiceError { named, ..ServiceError::failed(message) }
    }

    async fn ask(&self, name: &str, args: Value, writes: bool) -> Result<Value, ServiceError> {
        let names = self.tool.names().await.map_err(|error| self.told(error))?;
        let has = |name: &str| names.iter().any(|known| known == name);
        let through = self.gateway.as_ref().map(|gateway| (if writes { gateway.writes } else { gateway.reads }, gateway.wrap));
        let (name, args) = match through {
            _ if has(name) => (name, args),
            Some((through, wrap)) if has(through) => (through, wrap(name, args)),
            _ => return Err(ServiceError::failed(if writes { self.only_reads.to_owned() } else { (st().mods.services.missing)(self.service) })),
        };
        let answer = if writes { self.tool.act(name, args).await } else { self.tool.call(name, args).await };
        answer.map_err(|error| self.told(error))
    }

    pub async fn read(&self, name: &str, args: Value) -> Result<Value, ServiceError> {
        self.ask(name, args, false).await
    }

    pub async fn write(&self, name: &str, args: Value) -> Result<Value, ServiceError> {
        self.ask(name, args, true).await
    }
}

/// What a read that is only nice to have gives, `otherwise` when it fails; a lost connection still says so.
pub(super) async fn unless_disconnected<T>(asked: impl Future<Output = Result<T, ServiceError>>, otherwise: T) -> Result<T, ServiceError> {
    match asked.await {
        Err(error) if error.reason == shared::types::ModRefusal::Disconnected => Err(error),
        other => Ok(other.unwrap_or(otherwise)),
    }
}
