//! The tests of main's mod services (server/mod-*.test.ts, ticket-fields.test.ts), against made-up services.

mod account;
mod dispatch;
mod fields;
mod jira;
mod sentry;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use serde_json::Value;

use super::*;
use crate::tools::calls::{Reason, ToolCallError};

pub(super) type Answering = Rc<dyn Fn(&str, &Value) -> Result<Value, ToolCallError>>;

/// A connected tool: the names it lists, what it answers, and the calls it got (through a gateway, the tool asked).
#[derive(Clone)]
pub(super) struct Fake {
    names: Vec<String>,
    answers: Answering,
    takes: Rc<dyn Fn(&str) -> bool>,
    pub calls: Rc<RefCell<Vec<(String, Value)>>>,
}

impl Fake {
    pub fn new(names: &[&str], answers: impl Fn(&str, &Value) -> Result<Value, ToolCallError> + 'static) -> Self {
        Self { names: names.iter().map(|&name| name.to_owned()).collect(), answers: Rc::new(answers), takes: Rc::new(|_| true), calls: Rc::default() }
    }

    pub fn taking(mut self, takes: impl Fn(&str) -> bool + 'static) -> Self {
        self.takes = Rc::new(takes);
        self
    }

    /// The last call, `without` some of its arguments.
    pub fn last(&self) -> (String, Value) {
        self.calls.borrow().last().cloned().unwrap_or_default()
    }

    pub fn asked(&self, name: &str) -> Vec<Value> {
        self.calls.borrow().iter().filter(|(asked, _)| asked == name).map(|(_, args)| args.clone()).collect()
    }
}

impl ToolAccess for Fake {
    async fn names(&self) -> Result<Vec<String>, ToolCallError> {
        Ok(self.names.clone())
    }

    async fn takes(&self, _name: &str, argument: &str) -> Result<bool, ToolCallError> {
        Ok((self.takes)(argument))
    }

    async fn call(&self, name: &str, args: Value) -> Result<Value, ToolCallError> {
        let through = name.starts_with("execute") && args.get("inputs").is_some();
        let (asked, sent) = if through { (args["name"].as_str().unwrap_or_default().to_owned(), args["inputs"].clone()) } else { (name.to_owned(), args.clone()) };
        self.calls.borrow_mut().push((asked.clone(), sent));
        (self.answers)(&asked, &args)
    }

    async fn act(&self, name: &str, args: Value) -> Result<Value, ToolCallError> {
        self.call(name, args).await
    }

    fn forget(&self) {}
}

pub(super) fn table(answers: Value) -> impl Fn(&str, &Value) -> Result<Value, ToolCallError> {
    move |name, _| Ok(answers.get(name).cloned().unwrap_or_else(|| serde_json::json!({})))
}

pub(super) fn failing(answers: Value, fails: &[(&str, Reason, &str)]) -> impl Fn(&str, &Value) -> Result<Value, ToolCallError> + 'static {
    let fails: HashMap<String, ToolCallError> = fails.iter().map(|&(name, reason, message)| (name.to_owned(), ToolCallError { reason, message: message.to_owned() })).collect();
    let answers = table(answers);
    move |name, args| fails.get(name).map_or_else(|| answers(name, args), |failure| Err(failure.clone()))
}

pub(super) fn refused<T: std::fmt::Debug>(answer: Result<T, ServiceError>) -> ServiceError {
    answer.expect_err("went through")
}
