use serde_json::{Value, json};
use shared::types::OfficeEvent;

use super::*;

fn lifecycle(id: &str, state: &str) -> Value {
    json!({ "type": "command_lifecycle", "command_uuid": id, "state": state })
}

fn working() -> Context {
    let context = Context::sent("one");
    context.process(0).emit(init("c1"));
    context.process(0).emit(lifecycle("first", "started"));
    context.process(0).emit(text_message("on it"));
    context
}

fn steer(context: &Context, text: &str) -> String {
    context.session.steer(text, Vec::new(), Vec::new()).unwrap();
    context.process(0).steered.borrow().last().expect("it left at once").0.clone()
}

fn starts(context: &Context) -> Vec<(String, bool)> {
    context.events().into_iter().filter_map(|ev| if let OfficeEvent::Start { text, steered, .. } = ev { Some((text, steered)) } else { None }).collect()
}

fn told(list: &[(&str, bool)]) -> Vec<(String, bool)> {
    list.iter().map(|(text, steered)| ((*text).to_owned(), *steered)).collect()
}

#[tokio::test(start_paused = true)]
async fn is_read_in_the_middle_of_the_turn() {
    local(async {
        let context = working();
        let id = steer(&context, "two");
        let queued = context.info().queued.unwrap();
        assert_eq!((queued[0].id.as_str(), queued[0].steering), (id.as_str(), true));
        assert_eq!(starts(&context), told(&[("one", false)]));
        context.process(0).emit(lifecycle(&id, "started"));
        assert!(context.info().queued.is_none());
        assert_eq!(starts(&context), told(&[("one", false), ("two", true)]));
        assert_eq!((context.state().as_str(), context.process(0).interrupts.get()), ("work", 0));
        context.process(0).emit(result("done"));
        assert_eq!((context.state().as_str(), context.process(0).sent()), ("wait", vec!["one".to_owned()]));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn read_after_the_turn_it_opens_the_next() {
    local(async {
        let context = working();
        let id = steer(&context, "two");
        context.process(0).emit(result("done"));
        assert_eq!(context.state(), "work");
        context.process(0).emit(lifecycle(&id, "started"));
        assert_eq!(starts(&context), told(&[("one", false), ("two", false)]));
        context.process(0).emit(result("done too"));
        assert_eq!((context.state().as_str(), context.process(0).sent()), ("wait", vec!["one".to_owned()]));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn is_taken_back_unless_it_was_read() {
    local(async {
        let context = working();
        let (two, three) = (steer(&context, "two"), steer(&context, "three"));
        context.session.unqueue(&two);
        context.session.unqueue(&three);
        assert_eq!(*context.process(0).unsteered.borrow(), [two.clone(), three.clone()]);
        assert_eq!(context.queued(), ["two", "three"]);
        context.process(0).emit(lifecycle(&two, "cancelled"));
        context.process(0).emit(lifecycle(&three, "started"));
        assert!(context.info().queued.is_none());
        assert_eq!(starts(&context), told(&[("one", false), ("three", true)]));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_cut_takes_back_what_was_not_read() {
    local(async {
        let context = working();
        let id = steer(&context, "two");
        context.session.cut_in("three", Vec::new(), Vec::new()).unwrap();
        assert_eq!(*context.process(0).unsteered.borrow(), std::slice::from_ref(&id));
        assert_eq!(context.process(0).interrupts.get(), 1);
        context.process(0).emit(lifecycle(&id, "cancelled"));
        context.process(0).emit(json!({ "type": "result", "subtype": "error_during_execution", "is_error": true, "duration_ms": 900 }));
        wait(10).await;
        assert_eq!(context.process(0).last_sent(), "two\n\nthree");
        assert!(context.info().queued.is_none());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn waits_in_the_queue_when_it_cannot_be_read() {
    local(async {
        let context = Context::sent("one");
        context.process(0).emit(init("c1"));
        context.session.steer("two", Vec::new(), Vec::new()).unwrap();
        assert!(context.process(0).steered.borrow().is_empty());
        assert_eq!(context.queued(), ["two"]);
        context.process(0).emit(result("done"));
        assert_eq!(context.process(0).last_sent(), "two");
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_command_waits_for_the_end_of_the_turn() {
    local(async {
        let context = working();
        context.session.steer("/compact", Vec::new(), Vec::new()).unwrap();
        assert!(context.process(0).steered.borrow().is_empty());
        assert_eq!(context.queued(), ["/compact"]);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_process_gone_leaves_what_it_had_not_read() {
    local(async {
        let context = working();
        steer(&context, "two");
        context.process(0).exit(Some(1), None, "boom");
        let queued = context.info().queued.unwrap();
        assert_eq!((queued.len(), queued[0].text.as_str(), queued[0].steering), (1, "two", false));
    })
    .await;
}
