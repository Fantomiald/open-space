use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio::task::spawn_local;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;

use crate::base::json;
use crate::keys::secrets::command::{Order, Said, Told, Word, allowed, run_with_keys};
use crate::keys::secrets::{SecretStore, SecretsDeps};
use crate::web::http::sides::ClientSocket;

const ORDER_TIMEOUT: Duration = Duration::from_secs(30);

pub async fn serve(store: &SecretStore, deps: &dyn SecretsDeps, session_id: &str, client: ClientSocket) {
    let (mut sink, mut stream) = client.split();
    let Ok(Some(Ok(Message::Text(order)))) = timeout(ORDER_TIMEOUT, stream.next()).await else { return };
    let Ok(order) = serde_json::from_str::<Order>(&order) else { return };
    let (tell, told) = mpsc::unbounded_channel();
    let (say, mut said) = mpsc::channel(16);
    let mut listening = spawn_local(async move {
        while let Some(Ok(message)) = stream.next().await {
            let word = match message {
                Message::Binary(bytes) if bytes.is_empty() => Told::InputEnd,
                Message::Binary(bytes) => Told::Input(bytes.to_vec()),
                Message::Text(_) => Told::Stop,
                Message::Close(_) => break,
                _ => continue,
            };
            if tell.send(word).is_err() {
                break;
            }
        }
    });
    let checked = tokio::select! {
        checked = allowed(store, deps, session_id, order) => checked,
        _ = &mut listening => return,
    };
    let order = match checked {
        Ok(order) => order,
        Err(why) => {
            let _ = sink.send(Message::text(json::stringify(&Word::Refused(why)))).await;
            let _ = sink.close().await;
            listening.abort();
            return;
        }
    };
    let answering = async move {
        while let Some(each) = said.recv().await {
            let message = match each {
                Said::Output(bytes) => Message::binary(bytes),
                Said::Word(word) => Message::text(json::stringify(&word)),
            };
            if sink.send(message).await.is_err() {
                return;
            }
        }
        let _ = sink.close().await;
    };
    tokio::join!(run_with_keys(store, session_id, order, told, say), answering);
    listening.abort();
}
