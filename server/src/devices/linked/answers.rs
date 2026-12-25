//! The HTTP answers under way to linked devices (a browser's live picture, a long video): cut when the device is
//! unlinked, where closing its WebSocket would leave them running.

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use bytes::Bytes;
use hyper::body::{Frame, SizeHint};
use tokio::sync::watch;

use crate::web::http::Body;

/// One channel for each device, never written to: dropping it is what its answers wait for.
#[derive(Default)]
pub struct DeviceAnswers(RefCell<HashMap<String, watch::Sender<()>>>);

/// What an answer to one device is held by, taken before it is worked out: unlinked meanwhile, nothing of it goes.
pub struct Held(watch::Receiver<()>);

impl DeviceAnswers {
    pub fn hold(&self, device_id: &str) -> Held {
        Held(self.0.borrow_mut().entry(device_id.to_owned()).or_insert_with(|| watch::channel(()).0).subscribe())
    }

    pub fn cut(&self, device_ids: &[String]) {
        for id in device_ids {
            self.0.borrow_mut().remove(id);
        }
    }
}

impl Held {
    /// `body` until the device is unlinked, then an error, which cuts the connection.
    pub fn wrap(mut self, body: Body) -> Body {
        Box::pin(Cut {
            body,
            gone: Box::pin(async move {
                let _ = self.0.changed().await;
            }),
        })
    }
}

struct Cut {
    body: Body,
    gone: Pin<Box<dyn Future<Output = ()>>>,
}

impl hyper::body::Body for Cut {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, io::Error>>> {
        if self.gone.as_mut().poll(context).is_ready() {
            // not polled again once it is over
            self.gone = Box::pin(std::future::ready(()));
            return Poll::Ready(Some(Err(io::Error::other("the device was unlinked"))));
        }
        self.body.as_mut().poll_frame(context)
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}
