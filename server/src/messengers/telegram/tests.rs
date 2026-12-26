use std::{cell::RefCell, collections::VecDeque};

use futures_util::future::LocalBoxFuture;
use serde_json::json;
use tokio::time::Instant;

use super::*;

const TOKEN: &str = "123456:made-up_token";

fn token() -> Secret {
    Secret::from(TOKEN.to_owned())
}

/// Telegram as a test answers it: what was asked, and the answers to give, the last one for good.
#[derive(Default)]
struct Fake {
    asked: RefCell<Vec<Request>>,
    answers: RefCell<VecDeque<Result<Response, String>>>,
}

impl Wire for Fake {
    fn fetch(&self, request: Request) -> LocalBoxFuture<'_, Result<Response, String>> {
        self.asked.borrow_mut().push(request);
        let mut answers = self.answers.borrow_mut();
        let answer = if answers.len() > 1 { answers.pop_front() } else { answers.front().cloned() };
        Box::pin(std::future::ready(answer.expect("an answer of the fake")))
    }
}

fn answered(status: u16, body: impl Into<Vec<u8>>) -> Result<Response, String> {
    Ok(Response { status, body: body.into() })
}

fn ok(result: Value) -> Result<Response, String> {
    answered(200, json!({ "ok": true, "result": result }).to_string())
}

fn refused(code: i64, description: &str, retry_after: Option<u64>) -> Result<Response, String> {
    let parameters = retry_after.map(|seconds| json!({ "retry_after": seconds }));
    answered(200, json!({ "ok": false, "error_code": code, "description": description, "parameters": parameters }).to_string())
}

fn fake(answers: impl IntoIterator<Item = Result<Response, String>>) -> (Rc<Fake>, Telegram) {
    let fake = Rc::new(Fake::default());
    fake.answers.borrow_mut().extend(answers);
    (fake.clone(), Telegram::new(fake))
}

fn body(request: &Request) -> String {
    String::from_utf8(request.body.to_vec()).unwrap()
}

#[tokio::test]
async fn posts_a_method_as_json_and_gives_its_result() {
    let (fake, telegram) = fake([ok(json!({ "message_id": 7 }))]);
    assert_eq!(telegram.call(&token(), "sendMessage", &json!({ "chat_id": 42, "text": "é" })).await, Ok(json!({ "message_id": 7 })));
    let asked = fake.asked.borrow();
    assert_eq!((asked[0].post, asked[0].path.expose()), (true, "/bot123456:made-up_token/sendMessage"));
    assert_eq!(asked[0].content_type.as_deref(), Some("application/json"));
    assert_eq!(body(&asked[0]), r#"{"chat_id":42,"text":"é"}"#);
    assert!(!format!("{:?}", asked[0]).contains(TOKEN), "the token in a debug line");
}

/// waits for retry_after and tries again when Telegram says too many requests
#[tokio::test(start_paused = true)]
async fn waits_for_retry_after_and_tries_again() {
    let many = || refused(429, "Too Many Requests: retry after 5", Some(5));
    let (fake, telegram) = fake([many(), many(), ok(json!({ "message_id": 7 }))]);
    let start = Instant::now();
    assert_eq!(telegram.call(&token(), "sendMessage", &json!({ "text": "hi" })).await, Ok(json!({ "message_id": 7 })));
    assert_eq!((fake.asked.borrow().len(), start.elapsed().as_secs()), (3, 10));
}

/// gives up after a few tries, or at once on another error
#[tokio::test(start_paused = true)]
async fn gives_up_after_a_few_tries_or_at_once_on_another_error() {
    let (many, telegram) = fake([refused(429, "Too Many Requests", Some(0))]);
    let error = telegram.call(&token(), "sendMessage", &json!({})).await.unwrap_err();
    assert_eq!((error.code, error.retry_after, many.asked.borrow().len()), (429, Some(0.0), 4));
    let (bad, telegram) = fake([refused(400, "Bad Request", None)]);
    let error = telegram.call(&token(), "sendMessage", &json!({})).await.unwrap_err();
    assert_eq!((error, bad.asked.borrow().len()), (TelegramError::new(400, "Bad Request"), 1));
}

/// does not wait longer than a minute
#[tokio::test(start_paused = true)]
async fn does_not_wait_longer_than_a_minute() {
    let (fake, telegram) = fake([refused(429, "Too Many Requests", Some(3600))]);
    assert!(telegram.call(&token(), "sendMessage", &json!({})).await.is_err());
    assert_eq!(fake.asked.borrow().len(), 1);
}

#[tokio::test]
async fn says_why_when_the_answer_is_not_telegram_s_or_never_comes() {
    let (_, telegram) = fake([answered(502, "<html>")]);
    assert_eq!(telegram.call(&token(), "getMe", &json!({})).await, Err(TelegramError::new(502, "Bad Gateway")));
    let (_, telegram) = fake([Err("connection refused".to_owned())]);
    assert_eq!(telegram.call(&token(), "getMe", &json!({})).await, Err(TelegramError::new(0, "connection refused")));
}

/// sends a file with its caption as it is
#[tokio::test]
async fn sends_a_file_with_its_caption_as_it_is() {
    let (fake, telegram) = fake([ok(json!({ "message_id": 7, "chat": { "id": 1 } }))]);
    let caption = "c".repeat(2000);
    let message = telegram.send_text(&token(), 1, "request.txt", "whole", &caption, None).await.unwrap();
    assert_eq!(message.message_id, 7);
    let asked = fake.asked.borrow();
    assert_eq!(asked[0].path.expose(), "/bot123456:made-up_token/sendDocument");
    assert!(body(&asked[0]).contains(&format!("\r\n\r\n{caption}\r\n")), "Telegram refuses a caption too long rather than the bot cutting it");
}

#[tokio::test]
async fn writes_the_form_of_an_upload_as_node_does() {
    let (fake, telegram) = fake([ok(json!({ "message_id": 7, "chat": { "id": 42 } }))]);
    telegram.send_text(&token(), 42, "re \"q\"\né\\.txt", "x\ny", "a\nb\r\nc\rd \"q\" é", Some(7)).await.unwrap();
    let asked = fake.asked.borrow();
    let boundary = asked[0].content_type.as_deref().unwrap().strip_prefix("multipart/form-data; boundary=").unwrap().to_owned();
    // printed by node 24, its boundary taken out
    let node = [
        "--B\r\nContent-Disposition: form-data; name=\"chat_id\"\r\n\r\n42\r\n",
        "--B\r\nContent-Disposition: form-data; name=\"caption\"\r\n\r\na\r\nb\r\nc\r\nd \"q\" é\r\n",
        "--B\r\nContent-Disposition: form-data; name=\"reply_parameters\"\r\n\r\n{\"message_id\":7,\"allow_sending_without_reply\":true}\r\n",
        "--B\r\nContent-Disposition: form-data; name=\"document\"; filename=\"re %22q%22%0Aé\\.txt\"\r\nContent-Type: application/octet-stream\r\n\r\nx\ny\r\n",
        "--B--\r\n",
    ]
    .concat();
    assert_eq!(body(&asked[0]).replace(&boundary, "B"), node);
}

#[tokio::test]
async fn sends_a_file_of_the_disk_as_what_it_is() {
    let folder = tempfile::tempdir().unwrap();
    let photo = folder.path().join("Shot.PNG");
    std::fs::write(&photo, b"png bytes").unwrap();
    let (fake, telegram) = fake([ok(json!({ "message_id": 7, "chat": { "id": 42 } }))]);
    telegram.send_file(&token(), 42, &photo, "", None).await.unwrap();
    {
        let asked = fake.asked.borrow();
        assert_eq!(asked[0].path.expose(), "/bot123456:made-up_token/sendPhoto");
        assert!(body(&asked[0]).contains("name=\"photo\"; filename=\"Shot.PNG\""));
        assert!(!body(&asked[0]).contains("name=\"caption\""));
    }
    let huge = folder.path().join("huge.bin");
    std::fs::File::create(&huge).unwrap().set_len(MAX_SEND + 1).unwrap();
    assert_eq!(telegram.send_file(&token(), 42, &huge, "", None).await, Err(TelegramError::new(413, "file too large")));
    let gone = telegram.send_file(&token(), 42, &folder.path().join("gone.txt"), "", None).await.unwrap_err();
    assert_eq!(gone.code, 0);
    assert_eq!(fake.asked.borrow().len(), 1, "neither was sent");
}

#[test]
fn shows_a_photo_and_a_video_and_sends_the_rest_as_a_document() {
    for (file, method) in [
        ("a.JPG", "sendPhoto"),
        ("a.jpeg", "sendPhoto"),
        ("a.webp", "sendPhoto"),
        ("x.MOV", "sendVideo"),
        ("a.tar.webm", "sendVideo"),
        ("b.gif", "sendDocument"),
        (".png", "sendDocument"),
        ("c", "sendDocument"),
    ] {
        assert_eq!(send_method(Path::new(file)).0, method, "{file}");
    }
}

#[test]
fn finds_the_file_a_message_carries() {
    let found = |message: Value| attached_file(&serde_json::from_value(message).unwrap()).map(|found| (found.file.file_id, found.name));
    let message = |extra: Value| {
        let mut message = json!({ "message_id": 9, "chat": { "id": 42 } });
        message.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        message
    };
    let pair = |id: &str, name: &str| Some((id.to_owned(), name.to_owned()));
    assert_eq!(found(message(json!({ "photo": [{ "file_id": "small" }, { "file_id": "large" }] }))), pair("large", "photo-9.jpg"));
    assert_eq!(found(message(json!({ "photo": [], "document": { "file_id": "d", "file_name": "a.pdf" } }))), pair("d", "a.pdf"));
    assert_eq!(found(message(json!({ "video": { "file_id": "v", "file_name": "" } }))), pair("v", "file-9"));
    assert_eq!(found(message(json!({ "audio": { "file_id": "a" } }))), pair("a", "file-9"));
    assert_eq!(found(message(json!({ "voice": { "file_id": "o" } }))), pair("o", "voice-9.ogg"));
    assert_eq!(found(message(json!({ "text": "hi" }))), None);
}

#[tokio::test]
async fn downloads_a_file_sent_to_the_bot() {
    let (got, telegram) = fake([ok(json!({ "file_path": "voice/file 1.oga", "file_size": 3 })), answered(200, *b"ogg")]);
    assert_eq!(telegram.download(&token(), "f1").await, Ok(b"ogg".to_vec()));
    {
        let asked = got.asked.borrow();
        assert_eq!(body(&asked[0]), r#"{"file_id":"f1"}"#);
        assert_eq!((asked[1].post, asked[1].path.expose()), (false, "/file/bot123456:made-up_token/voice/file 1.oga"));
    }
    for found in [json!({}), json!({ "file_path": "" }), json!({ "file_path": "a", "file_size": MAX_DOWNLOAD + 1 })] {
        let (big, telegram) = fake([ok(found)]);
        assert_eq!(telegram.download(&token(), "f").await, Err(TelegramError::new(413, "file too large")));
        assert_eq!(big.asked.borrow().len(), 1);
    }
    let (_, telegram) = fake([ok(json!({ "file_path": "a" })), answered(404, "no")]);
    assert_eq!(telegram.download(&token(), "f").await, Err(TelegramError::new(404, "Not Found")));
}

// not carried: media requests reuse a process and preserve rapid command order and Unicode
// because: nothing starts a media worker since its only caller, the Windows music player, was removed in 1.43.0
// not carried: crashes reject queued commands without replay, and the next request restarts
// because: nothing starts a media worker since its only caller, the Windows music player, was removed in 1.43.0
// not carried: a hung request times out; queued work is bounded and never replayed
// because: nothing starts a media worker since its only caller, the Windows music player, was removed in 1.43.0
// not carried: idle workers stop and restart lazily
// because: nothing starts a media worker since its only caller, the Windows music player, was removed in 1.43.0
