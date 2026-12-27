//! The addresses of the iOS simulators: `/simulator/<session>/view`, `shot` and `film`, `live` by a WebSocket, and
//! `/simulator-app` for the files of an app dropped on one. None of them is a linked computer's: the simulators stay at
//! this computer, as the Mac's apps do.

use hyper::header::{ALLOW, CACHE_CONTROL, CONTENT_TYPE, RANGE, X_CONTENT_TYPE_OPTIONS};
use hyper::{Response, StatusCode};
use shared::lists::js::is_id;

use super::upgrade::accept;
use super::{Body, Call, Handled, Server, reply, served};
use crate::files::guard::uploads::MAX_UPLOAD_BYTES;
use crate::web::security::Principal;

/// Room for what a page says over the video's socket: nothing but its closing.
const PAGE_MESSAGE: usize = 1024;

fn not_found() -> Handled {
    Ok(reply::empty(StatusCode::NOT_FOUND))
}

/// "s1", or "s1.2" for a device beside the session's own: the session and the place, as `/simulator/` names them.
fn is_simulator(id: &str) -> bool {
    let (session, place) = id.split_once('.').map_or((id, None), |(session, place)| (session, Some(place)));
    is_id(session, 100) && place.is_none_or(|place| place.len() == 1 && place.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The simulator and what is asked of it, for `/simulator/<id>/<what>`.
fn address(path: &str) -> Option<(&str, &str)> {
    let (id, what) = path.strip_prefix("/simulator/")?.split_once('/')?;
    is_simulator(id).then_some((id, what))
}

impl Server {
    /// GET /simulator/<session>/view: its live screen as pictures, /shot: its screen now, to a page holding the session
    /// cookie; /film: its last film, to this computer's page or a phone with full access.
    pub(super) async fn simulator(&self, call: &Call) -> Handled {
        let asked = address(call.url().path()).filter(|(_, what)| ["view", "shot", "film"].contains(what));
        let (Some(simulators), Some((id, what)), "GET") = (self.options.simulators.clone(), asked, call.method()) else { return not_found() };
        let device = match self.principal(call) {
            None => return Ok(reply::empty(StatusCode::UNAUTHORIZED)),
            Some(caller) if self.is_computer(&caller) => return not_found(),
            Some(Principal::Device { device_id }) => Some(device_id),
            Some(Principal::Master) => None,
        };
        let id = id.to_owned();
        match what {
            "view" => {
                let Some((kind, pictures)) = simulators.watch(id, device).await.map_err(std::io::Error::other)? else { return not_found() };
                let answer = reply::with_body(StatusCode::OK, reply::stream(futures_util::StreamExt::map(pictures, Ok)));
                Ok(reply::headers(answer, &[(CONTENT_TYPE, &kind), (CACHE_CONTROL, "no-store"), (X_CONTENT_TYPE_OPTIONS, "nosniff")]))
            }
            "film" => {
                let full = self.permissions().is_some_and(|permissions| permissions.full);
                let Some(film) = simulators.film(&id).filter(|_| device.is_none() || full) else { return not_found() };
                let headers = vec![(CONTENT_TYPE, "video/mp4".to_owned()), (CACHE_CONTROL, "no-store".to_owned())];
                Ok(served::ranges(&film, call.header(RANGE).as_deref(), headers).await?)
            }
            _ => {
                let Some(picture) = simulators.capture(id).await else { return not_found() };
                let answer = reply::with_body(StatusCode::OK, reply::whole(picture));
                Ok(reply::headers(answer, &[(CONTENT_TYPE, "image/png"), (CACHE_CONTROL, "no-store"), (X_CONTENT_TYPE_OPTIONS, "nosniff")]))
            }
        }
    }

    /// POST /simulator-app?upload=<id>&name=<path>: a file of an app (.app) dropped on a simulator, from Snowkite's own page
    /// on this computer.
    pub(super) async fn simulator_app(&self, call: &mut Call) -> Handled {
        let mine = matches!(self.principal(call), Some(Principal::Master));
        let Some(simulators) = self.options.simulators.clone().filter(|_| mine) else { return not_found() };
        if call.method() != "POST" {
            return Ok(reply::headers(reply::empty(StatusCode::NOT_FOUND), &[(ALLOW, "POST")]));
        }
        if !self.origin_allowed(call) {
            return Ok(reply::empty(StatusCode::FORBIDDEN));
        }
        if call.declared().is_some_and(|declared| declared > MAX_UPLOAD_BYTES as u64) {
            return Ok(reply::empty(StatusCode::PAYLOAD_TOO_LARGE));
        }
        let (upload, name) = (call.query("upload").unwrap_or_default(), call.query("name").unwrap_or_default());
        let bytes = call.read(MAX_UPLOAD_BYTES).await?;
        Ok(reply::empty(if simulators.drop_app(upload, name, bytes).await? { StatusCode::NO_CONTENT } else { StatusCode::BAD_REQUEST }))
    }

    /// /simulator/<session>/live: the live screen as a video, under the rules of /ws (the app's own page, or a phone that
    /// proves itself); None for another address.
    pub(super) fn simulator_live(&self, call: &Call) -> Option<Response<Body>> {
        let (id, "live") = address(call.url.as_ref()?.path())? else { return None };
        let simulators = self.options.simulators.clone()?;
        let caller = self.upgrading(call).filter(|caller| !self.is_computer(caller));
        let Some(caller) = caller else { return Some(super::upgrade::refused(StatusCode::FORBIDDEN)) };
        let device = match caller {
            Principal::Device { device_id } => Some(device_id),
            Principal::Master => None,
        };
        let (id, quality) = (id.to_owned(), call.query("quality"));
        Some(accept(call, PAGE_MESSAGE, async move |socket| simulators.stream(id, device, socket, quality).await))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io;
    use std::path::PathBuf;
    use std::rc::Rc;

    use futures_util::future::{LocalBoxFuture, ready};
    use futures_util::{FutureExt, SinkExt, StreamExt};
    use serde_json::Value;
    use shared::types::{DeviceKind, DevicePermissions, DeviceVia};
    use tokio::task::LocalSet;
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;

    use crate::web::http::sides::{ClaimOutcome, ClientSocket, Devices, LinkOutcome, Pictures, Simulators};
    use crate::web::http::tests::{COOKIE, Site, site};

    /// What was asked of the simulators, in order.
    #[derive(Default)]
    struct Fake {
        asked: Rc<RefCell<Vec<String>>>,
        film: Option<PathBuf>,
    }

    impl Fake {
        fn note(&self, what: String) {
            self.asked.borrow_mut().push(what);
        }
    }

    impl Simulators for Fake {
        fn watch(&self, session_id: String, device_id: Option<String>) -> LocalBoxFuture<'static, Result<Option<(String, Pictures)>, String>> {
            self.note(format!("watch {session_id} {}", device_id.unwrap_or_default()));
            let pictures: Pictures = Box::pin(futures_util::stream::iter([bytes::Bytes::from_static(b"--frame\r\n")]));
            ready(Ok((session_id == "s1").then(|| ("multipart/x-mixed-replace; boundary=frame".to_owned(), pictures)))).boxed_local()
        }

        fn stream(&self, session_id: String, device_id: Option<String>, mut socket: ClientSocket, quality: Option<String>) -> LocalBoxFuture<'static, ()> {
            self.note(format!("stream {session_id} {} {}", device_id.unwrap_or_default(), quality.unwrap_or_default()));
            async move {
                let _ = socket.send(Message::text("live")).await;
            }
            .boxed_local()
        }

        fn capture(&self, session_id: String) -> LocalBoxFuture<'static, Option<Vec<u8>>> {
            ready((session_id == "s1" || session_id == "s1.2").then(|| b"png".to_vec())).boxed_local()
        }

        fn film(&self, session_id: &str) -> Option<PathBuf> {
            self.film.clone().filter(|_| session_id == "s1")
        }

        fn drop_app(&self, upload: String, name: String, bytes: Vec<u8>) -> LocalBoxFuture<'static, io::Result<bool>> {
            self.note(format!("drop {upload} {name} {}", String::from_utf8_lossy(&bytes)));
            ready(Ok(upload == "kept")).boxed_local()
        }
    }

    /// Two linked devices: a phone, whose proof is "signed", and another computer.
    struct Linked;

    impl Devices for Linked {
        fn authenticate(&self, cookie: &str, _: DeviceVia) -> Option<String> {
            cookie.strip_suffix("-cookie").map(str::to_owned)
        }
        fn computer(&self, device_id: &str) -> bool {
            device_id == "laptop"
        }
        fn proof_valid(&self, _: &str, proof: Option<&str>) -> bool {
            proof == Some("signed")
        }
        fn challenge(&self, _: &str) -> String {
            unimplemented!()
        }
        fn offer_open(&self, _: DeviceVia, _: DeviceKind) -> bool {
            unimplemented!()
        }
        fn link(&self, _: Value, _: DeviceVia, _: DeviceKind) -> LocalBoxFuture<'static, LinkOutcome> {
            unimplemented!()
        }
        fn claim(&self, _: &Value, _: DeviceVia) -> Option<ClaimOutcome> {
            unimplemented!()
        }
        fn trusted(&self, _: &str) -> bool {
            unimplemented!()
        }
        fn link_trusted(&self, _: &Value, _: DeviceVia) -> Option<ClaimOutcome> {
            unimplemented!()
        }
        fn deny(&self, _: &str, _: &str, _: &str, _: &str) -> bool {
            unimplemented!()
        }
        fn allow(&self, _: &str, _: &str, _: &str, _: &str) -> bool {
            unimplemented!()
        }
        fn resubscribe(&self, _: &str, _: &Value) -> bool {
            unimplemented!()
        }
    }

    const PHONE: [(&str, &str); 2] = [("Host", "box.example.ts.net"), ("Cookie", "os_device=phone-cookie")];
    const LAPTOP: [(&str, &str); 2] = [("Host", "box.example.ts.net"), ("Cookie", "os_device=laptop-cookie")];

    /// The server with these simulators; `full`: what the desktop gave the phones.
    async fn served(film: Option<PathBuf>, full: Rc<std::cell::Cell<bool>>) -> (Site, Rc<RefCell<Vec<String>>>) {
        let fake = Fake { film, ..Fake::default() };
        let asked = fake.asked.clone();
        let site = site(move |options, _, _| {
            options.simulators = Some(Rc::new(fake));
            options.devices = Some(Rc::new(Linked));
            options.device_permissions =
                Some(Box::new(move || DevicePermissions { notes: false, files: false, branches: false, triggers: false, preferences: false, full: full.get() }));
            crate::web::security::allow_phone(&mut options.policy.borrow_mut(), "box.example.ts.net");
        })
        .await;
        (site, asked)
    }

    #[tokio::test]
    async fn the_screen_is_watched_and_shot_by_who_holds_a_cookie_and_never_by_a_linked_computer() {
        LocalSet::new()
            .run_until(async {
                let (site, asked) = served(None, Rc::default()).await;
                for path in ["/simulator/s1/view", "/simulator/s1/shot", "/simulator/s1/film"] {
                    assert_eq!(site.get(path).await.status, 401, "{path}");
                    assert_eq!(site.get_with(path, &LAPTOP).await.status, 404, "{path}");
                }
                assert!(asked.borrow().is_empty());
                let view = site.get_with("/simulator/s1/view", &[COOKIE]).await;
                assert_eq!((view.status, view.text().as_str()), (200, "--frame\r\n"));
                assert_eq!(view.header("content-type"), "multipart/x-mixed-replace; boundary=frame");
                assert_eq!(view.header("cache-control"), "no-store");
                assert_eq!(site.get_with("/simulator/s1/view", &PHONE).await.status, 200);
                assert_eq!(*asked.borrow(), ["watch s1 ", "watch s1 phone"]);
                let shot = site.get_with("/simulator/s1.2/shot", &[COOKIE]).await;
                assert_eq!((shot.status, shot.header("content-type"), shot.text().as_str()), (200, "image/png", "png"));
                assert_eq!(shot.header("x-content-type-options"), "nosniff");
                for path in [
                    "/simulator/s2/view",
                    "/simulator/s2/shot",
                    "/simulator/s1/other",
                    "/simulator/s1/view/more",
                    "/simulator/s1.22/shot",
                    "/simulator/s%201/shot",
                    "/simulator/s1",
                ] {
                    assert_eq!(site.get_with(path, &[COOKIE]).await.status, 404, "{path}");
                }
                assert_eq!(site.post("/simulator/s1/view", &[COOKIE], "").await.status, 404);
            })
            .await;
    }

    #[tokio::test]
    async fn a_film_is_for_this_computers_page_or_a_phone_with_full_access() {
        LocalSet::new()
            .run_until(async {
                let kept = tempfile::tempdir().unwrap();
                let film = kept.path().join("film.mp4");
                std::fs::write(&film, "moving pictures").unwrap();
                let full = Rc::new(std::cell::Cell::new(false));
                let (site, _) = served(Some(film), full.clone()).await;
                let mine = site.get_with("/simulator/s1/film", &[COOKIE, ("Range", "bytes=0-5")]).await;
                assert_eq!((mine.status, mine.text().as_str(), mine.header("content-type")), (206, "moving", "video/mp4"));
                assert_eq!(site.get_with("/simulator/s1/film", &PHONE).await.status, 404);
                full.set(true);
                assert_eq!(site.get_with("/simulator/s1/film", &PHONE).await.status, 200);
                assert_eq!(site.get_with("/simulator/s2/film", &[COOKIE]).await.status, 404);
            })
            .await;
    }

    #[tokio::test]
    async fn the_video_opens_for_the_apps_own_page_and_for_a_phone_that_proves_itself() {
        LocalSet::new()
            .run_until(async {
                let (site, asked) = served(None, Rc::default()).await;
                let open = async |query: &str, headers: &[(&str, &str)]| {
                    let mut request = format!("ws://127.0.0.1:{}/simulator/s1/live{query}", site.port).into_client_request().unwrap();
                    for (name, value) in headers {
                        let name = tokio_tungstenite::tungstenite::http::HeaderName::from_bytes(name.as_bytes()).unwrap();
                        request.headers_mut().insert(name, value.parse().unwrap());
                    }
                    let stream = tokio::net::TcpStream::connect(("127.0.0.1", site.port)).await.unwrap();
                    let (mut socket, _) = tokio_tungstenite::client_async(request, stream).await.ok()?;
                    socket.next().await?.ok()?.into_text().ok().map(|text| text.to_string())
                };
                let origin = site.origin();
                let page = [COOKIE, ("Origin", origin.as_str())];
                assert_eq!(open("?quality=light", &page).await.as_deref(), Some("live"));
                // another site's page, no cookie, a computer, a phone without its proof
                assert_eq!(open("", &[COOKIE, ("Origin", "http://evil.example")]).await, None);
                assert_eq!(open("", &[("Origin", origin.as_str())]).await, None);
                let phone = [PHONE[0], PHONE[1], ("Origin", "https://box.example.ts.net")];
                assert_eq!(open("", &phone).await, None);
                assert_eq!(open("?proof=signed", &[LAPTOP[0], LAPTOP[1], phone[2]]).await, None);
                assert_eq!(open("?proof=signed", &phone).await.as_deref(), Some("live"));
                assert_eq!(*asked.borrow(), ["stream s1  light", "stream s1 phone "]);
            })
            .await;
    }

    #[tokio::test]
    async fn the_files_of_a_dropped_app_come_from_this_computers_own_page_only() {
        LocalSet::new()
            .run_until(async {
                let (site, asked) = served(None, Rc::new(std::cell::Cell::new(true))).await;
                let origin = site.origin();
                let page = [COOKIE, ("Origin", origin.as_str())];
                let to = |upload: &str| format!("/simulator-app?upload={upload}&name=Randos.app%2FInfo.plist");
                assert_eq!(site.post(&to("kept"), &page, "bytes").await.status, 204);
                assert_eq!(site.post(&to("refused"), &page, "bytes").await.status, 400);
                assert_eq!(site.post(&to("kept"), &[("Origin", origin.as_str())], "x").await.status, 404);
                assert_eq!(site.post(&to("kept"), &[PHONE[0], PHONE[1], ("Origin", "https://box.example.ts.net")], "x").await.status, 404);
                assert_eq!(site.post(&to("kept"), &[COOKIE, ("Origin", "http://evil.example")], "x").await.status, 403);
                assert_eq!(site.get_with(&to("kept"), &page).await.status, 404);
                assert_eq!(site.post(&to("kept"), &[COOKIE, ("Origin", origin.as_str()), ("Content-Length", "99999999999")], "").await.status, 413);
                assert_eq!(*asked.borrow(), ["drop kept Randos.app/Info.plist bytes", "drop refused Randos.app/Info.plist bytes"]);
            })
            .await;
    }
}
