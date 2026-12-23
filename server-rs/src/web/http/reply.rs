//! The answers the server writes.

use std::io;

use bytes::Bytes;
use futures_util::StreamExt;
use futures_util::stream::Stream;
use http_body_util::{BodyExt, Full, StreamBody};
use hyper::body::Frame;
use hyper::header::{CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE, HeaderName, HeaderValue};
use hyper::{Response, StatusCode};
use serde_json::Value;

use super::Body;
use crate::base::json;

/// A whole body.
pub fn whole(bytes: impl Into<Bytes>) -> Body {
    Box::pin(Full::new(bytes.into()).map_err(|never| match never {}))
}

/// A body sent part after part; an error cuts the connection, so that half an answer is never taken for a whole one.
pub fn stream(parts: impl Stream<Item = io::Result<Bytes>> + 'static) -> Body {
    Box::pin(StreamBody::new(parts.map(|part| part.map(Frame::data))))
}

pub fn empty(status: StatusCode) -> Response<Body> {
    with_body(status, whole(Bytes::new()))
}

pub fn with_body(status: StatusCode, body: Body) -> Response<Body> {
    let mut response = Response::new(body);
    *response.status_mut() = status;
    response
}

/// Sets a header. A text that no header may carry (a line break) is left out, never sent.
pub fn set(response: &mut Response<Body>, name: HeaderName, value: &str) {
    if let Ok(value) = HeaderValue::from_bytes(value.as_bytes()) {
        response.headers_mut().insert(name, value);
    }
}

pub fn headers(mut response: Response<Body>, pairs: &[(HeaderName, &str)]) -> Response<Body> {
    for (name, value) in pairs {
        set(&mut response, name.clone(), value);
    }
    response
}

pub fn text(status: StatusCode, message: impl Into<Bytes>) -> Response<Body> {
    with_body(status, whole(message))
}

pub fn json(status: StatusCode, value: &Value) -> Response<Body> {
    let payload = json::stringify(value);
    let length = payload.len().to_string();
    headers(text(status, payload), &[(CONTENT_TYPE, "application/json"), (CONTENT_LENGTH, &length), (CACHE_CONTROL, "no-store")])
}
