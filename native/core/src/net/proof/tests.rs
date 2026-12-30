use std::net::TcpListener;
use std::sync::Mutex;

use super::super::link::Trouble;
use super::*;

const SECRET: &str = "made-up-secret-of-43-characters-for-a-test_";
const PAIRED: &str = "HTTP/1.1 303 See Other\r\nSet-Cookie: poste_session=k\r\nContent-Length: 0\r\n\r\n";

fn listening() -> (TcpListener, Link) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let link = Link::own(&format!("http://127.0.0.1:{}/pair?secret={SECRET}", listener.local_addr().unwrap().port())).unwrap();
    (listener, link)
}

fn head(stream: &mut TcpStream) -> String {
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|read| read == 1) {
        head.push(byte[0]);
    }
    String::from_utf8(head).unwrap()
}

fn proof(asked: &str, secret: &str, client: SocketAddr, server: SocketAddr) -> String {
    let nonce = asked.split_once("nonce=").unwrap().1.split(' ').next().unwrap();
    let proof = BASE64URL.encode(keyed(secret, nonce, client, server).finalize().into_bytes());
    format!("HTTP/1.1 204 No Content\r\nx-snowkite-proof: {proof}\r\n\r\n")
}

fn serving(listener: TcpListener, answer: impl Fn(&str, &TcpStream) -> String + Send + 'static) -> Arc<Mutex<Vec<String>>> {
    let heard = Arc::new(Mutex::new(vec![]));
    let kept = heard.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            loop {
                let asked = head(&mut stream);
                if asked.is_empty() {
                    break;
                }
                kept.lock().unwrap().push(asked.clone());
                if stream.write_all(answer(&asked, &stream).as_bytes()).is_err() {
                    break;
                }
            }
        }
    });
    heard
}

fn honest(asked: &str, stream: &TcpStream) -> String {
    match asked.split(' ').nth(1).unwrap() {
        path if path.starts_with("/proof?") => proof(asked, SECRET, stream.peer_addr().unwrap(), stream.local_addr().unwrap()),
        path if path.starts_with("/pair?") => PAIRED.to_owned(),
        _ => "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi".to_owned(),
    }
}

#[test]
fn the_proof_is_the_one_the_server_gives() {
    let mac = keyed(SECRET, "made-up-nonce-of-43-characters-for-a-test__", "127.0.0.1:5001".parse().unwrap(), "127.0.0.1:4848".parse().unwrap());
    assert_eq!(BASE64URL.encode(mac.finalize().into_bytes()), "XWVVNduponocHC86a2-EZKDlR_j1rmWNWuuo_0LgOis");
}

#[test]
fn each_connection_asks_for_a_new_proof_before_anything_else() {
    let (listener, link) = listening();
    let heard = serving(listener, honest);
    assert_eq!(link.cookie(), Ok("poste_session=k".to_owned()));
    assert_eq!(futures::executor::block_on(link.fetch("/sounds/a.wav".to_owned())), Ok(Ok(b"hi".to_vec())));
    let heard = heard.lock().unwrap().clone();
    let asked: Vec<&str> = heard.iter().map(|head| head.split([' ', '?']).nth(1).unwrap()).collect();
    assert_eq!(asked, ["/proof", "/pair", "/proof", "/pair", "/proof", "/sounds/a.wav"]);
    assert!(heard[0] != heard[2] && heard[2] != heard[4], "the same nonce twice");
}

#[test]
fn a_program_without_the_right_proof_hears_no_secret() {
    let answers: [fn(&str, &TcpStream) -> String; 5] = [
        |_, _| PAIRED.to_owned(),
        |_, _| "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_owned(),
        |_, _| "HTTP/1.1 204 No Content\r\nx-snowkite-proof: AAAA\r\n\r\n".to_owned(),
        |asked, stream| proof(asked, "another-secret", stream.peer_addr().unwrap(), stream.local_addr().unwrap()),
        |asked, stream| proof(asked, SECRET, "127.0.0.1:1".parse().unwrap(), stream.local_addr().unwrap()),
    ];
    for (number, answer) in answers.into_iter().enumerate() {
        let (listener, link) = listening();
        let heard = serving(listener, answer);
        assert_eq!(link.cookie(), Err(Trouble::Stranger), "{number}");
        assert!(link.upgrade("poste_session=made-up", "/ws").is_none(), "{number}");
        assert!(link.agent(Agent::config_builder().build()).get(link.url("/uploads/a")).header("Cookie", "poste_session=made-up").call().is_err(), "{number}");
        let heard = heard.lock().unwrap().join("");
        assert!(heard.contains("GET /proof?nonce=") && !heard.contains(SECRET) && !heard.contains("made-up") && !heard.contains("/pair"), "{number}: {heard}");
    }
}

#[test]
fn a_proof_asked_of_the_real_server_by_a_program_in_between_is_not_taken() {
    let (real, _) = listening();
    let behind = real.local_addr().unwrap();
    serving(real, honest);
    let (listener, link) = listening();
    let heard = serving(listener, move |asked, _| {
        let mut onward = TcpStream::connect(behind).unwrap();
        onward.write_all(asked.as_bytes()).unwrap();
        head(&mut onward)
    });
    assert_eq!(link.cookie(), Err(Trouble::Stranger));
    assert!(!heard.lock().unwrap().join("").contains(SECRET));
}

#[test]
fn a_program_that_says_nothing_or_too_little_at_a_time_is_left() {
    let (listener, _) = listening();
    let mut stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    stream.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
    let mut slow = listener.accept().unwrap().0;
    std::thread::spawn(move || {
        while slow.write_all(b"H").is_ok() {
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    let began = Instant::now();
    assert!(proves(&mut stream, SECRET, Duration::from_millis(300)).is_err());
    assert!(began.elapsed() < Duration::from_secs(5));
}
