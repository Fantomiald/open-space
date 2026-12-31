use std::net::SocketAddr;

pub const PROOF_PATH: &str = "/proof";
pub const PROOF_HEADER: &str = "x-snowkite-proof";
/// The client's end as the server saw it: the localhost relay of WSL opens a connection of its own.
pub const PROOF_CLIENT_HEADER: &str = "x-snowkite-client";
pub const LONGEST_PROOF_ANSWER: usize = 4 << 10;

pub fn is_nonce(text: &str) -> bool {
    text.len() == 43 && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

pub fn proof_message(nonce: &str, client: SocketAddr, server: SocketAddr) -> String {
    format!("proof:{nonce}:{client}:{server}")
}

pub fn proof_request(nonce: &str, port: u16) -> String {
    format!("GET {PROOF_PATH}?nonce={nonce} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n")
}

pub fn proof_of_answer(answer: &str) -> Option<&str> {
    said_in(answer, PROOF_HEADER)
}

pub fn client_of_answer(answer: &str) -> Option<SocketAddr> {
    said_in(answer, PROOF_CLIENT_HEADER)?.parse().ok()
}

fn said_in<'a>(answer: &'a str, header: &str) -> Option<&'a str> {
    let (status, headers) = answer.strip_suffix("\r\n\r\n")?.split_once("\r\n")?;
    if headers.contains("\r\n\r\n") || status.split(' ').nth(1) != Some("204") {
        return None;
    }
    headers.split("\r\n").find_map(|line| line.split_once(':').filter(|(name, _)| name.eq_ignore_ascii_case(header)).map(|(_, value)| value.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nonce_is_32_bytes_in_base64url() {
        assert!(is_nonce(&"aZ0-_".repeat(9)[..43]));
        for wrong in ["", "short", &"a".repeat(42), &"a".repeat(44), &format!("{}:", "a".repeat(42)), &format!("{}é", "a".repeat(41))] {
            assert!(!is_nonce(wrong), "{wrong}");
        }
    }

    #[test]
    fn the_message_names_the_nonce_and_both_ends() {
        let (client, server) = ("127.0.0.1:5001".parse().unwrap(), "127.0.0.1:4848".parse().unwrap());
        assert_eq!(proof_message("n", client, server), "proof:n:127.0.0.1:5001:127.0.0.1:4848");
    }

    #[test]
    fn the_client_the_server_saw_is_read_beside_the_proof() {
        let answer = |client: &str| format!("HTTP/1.1 204 No Content\r\nx-snowkite-proof: abc\r\nX-Snowkite-Client: {client}\r\n\r\n");
        assert_eq!(client_of_answer(&answer("127.0.0.1:46644")), Some("127.0.0.1:46644".parse().unwrap()));
        assert_eq!(client_of_answer(&answer("elsewhere")), None);
        assert_eq!(client_of_answer("HTTP/1.1 204 No Content\r\nx-snowkite-proof: abc\r\n\r\n"), None);
    }

    #[test]
    fn only_a_whole_204_with_its_proof_and_nothing_after_is_read() {
        assert_eq!(proof_of_answer("HTTP/1.1 204 No Content\r\nX-Snowkite-Proof: abc\r\ndate: x\r\n\r\n"), Some("abc"));
        for wrong in [
            "",
            "HTTP/1.1 204 No Content\r\n\r\n",
            "HTTP/1.1 200 OK\r\nx-snowkite-proof: abc\r\n\r\n",
            "HTTP/1.1 204 No Content\r\nx-snowkite-proof: abc\r\n",
            "HTTP/1.1 204 No Content\r\nx-snowkite-proof: abc\r\n\r\nmore",
            "HTTP/1.1 204 No Content\r\nx-snowkite-proof: abc\r\n\r\nmore\r\n\r\n",
        ] {
            assert_eq!(proof_of_answer(wrong), None, "{wrong}");
        }
    }
}
