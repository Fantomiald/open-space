//! Text read from a child or a socket in pieces: a character cut between two of them is put back together, and a byte
//! that is no UTF-8 reads as U+FFFD, as Node did.

use std::io;

use tokio::io::{AsyncBufRead, AsyncBufReadExt};

/// The lines of a stream. They end at `\n` alone (a `\r` before it goes too): U+2028, which `node:readline` also cut at,
/// is a character a JSON line may hold.
pub struct Lines<R> {
    reader: R,
    /// the line being read
    line: Vec<u8>,
}

impl<R: AsyncBufRead + Unpin> Lines<R> {
    pub fn new(reader: R) -> Self {
        Self { reader, line: Vec::new() }
    }

    /// The next line, without its end; the last one even with none; None at the end. Safe in `select!`: what was read of a
    /// line stays for the next call.
    pub async fn next(&mut self) -> io::Result<Option<String>> {
        // read_until leaves what it read in `line` when the call is dropped
        if self.reader.read_until(b'\n', &mut self.line).await? == 0 && self.line.is_empty() {
            return Ok(None);
        }
        let mut line = std::mem::take(&mut self.line);
        if line.pop_if(|end| *end == b'\n').is_some() {
            line.pop_if(|end| *end == b'\r');
        }
        Ok(Some(String::from_utf8_lossy(&line).into_owned()))
    }
}

/// `setEncoding('utf8')` of a Node stream: the text of each piece of bytes.
#[derive(Default)]
pub struct Utf8Pieces {
    /// the start of a character whose end is still to come
    held: Vec<u8>,
}

impl Utf8Pieces {
    pub fn push(&mut self, bytes: &[u8]) -> String {
        self.held.extend_from_slice(bytes);
        let mut said = String::new();
        let mut rest = self.held.as_slice();
        loop {
            match std::str::from_utf8(rest) {
                Ok(text) => {
                    said.push_str(text);
                    rest = &[];
                    break;
                }
                Err(error) => {
                    let (whole, after) = rest.split_at(error.valid_up_to());
                    said.push_str(std::str::from_utf8(whole).expect("checked up to there"));
                    rest = after;
                    // no length: a character that is only unfinished
                    let Some(length) = error.error_len() else { break };
                    said.push(char::REPLACEMENT_CHARACTER);
                    rest = &rest[length..];
                }
            }
        }
        self.held.drain(..self.held.len() - rest.len());
        said
    }

    /// What was left unfinished when the stream ended.
    pub fn finish(&mut self) -> String {
        String::from_utf8_lossy(&std::mem::take(&mut self.held)).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::io::{AsyncWriteExt, BufReader};
    use tokio::time::timeout;

    async fn all(bytes: &[u8]) -> Vec<String> {
        // a buffer of one byte: every character arrives cut
        let mut lines = Lines::new(BufReader::with_capacity(1, bytes));
        let mut read = Vec::new();
        while let Some(line) = lines.next().await.unwrap() {
            read.push(line);
        }
        read
    }

    #[tokio::test]
    async fn gives_the_lines_whole() {
        assert_eq!(all("é 😀\r\n\n{\"a\":\"\u{2028}\"}\nlast".as_bytes()).await, ["é 😀", "", "{\"a\":\"\u{2028}\"}", "last"]);
        assert_eq!(all(b"a\xffb\n\xe2\x82").await, ["a\u{fffd}b", "\u{fffd}"]);
        assert!(all(b"").await.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn loses_nothing_when_a_read_is_given_up() {
        let (mut child, server) = tokio::io::duplex(64);
        let mut lines = Lines::new(BufReader::new(server));
        child.write_all(b"half a \xc3").await.unwrap();
        assert!(timeout(Duration::from_secs(1), lines.next()).await.is_err());
        child.write_all(b"\xa9 line\n").await.unwrap();
        assert_eq!(lines.next().await.unwrap().as_deref(), Some("half a é line"));
        drop(child);
        assert_eq!(lines.next().await.unwrap(), None);
    }

    #[test]
    fn puts_a_cut_character_back_together() {
        let mut pieces = Utf8Pieces::default();
        let said: Vec<String> = "é😀".bytes().map(|byte| pieces.push(&[byte])).collect();
        assert_eq!(said, ["", "é", "", "", "", "😀"]);
        assert_eq!(pieces.push(b"a\xffb\xf0\x9f"), "a\u{fffd}b");
        assert_eq!(pieces.push(b"c"), "\u{fffd}c");
        assert_eq!(pieces.push(b"\xc3"), "");
        assert_eq!((pieces.finish().as_str(), pieces.finish().as_str()), ("\u{fffd}", ""));
    }
}
