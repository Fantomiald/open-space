use shared::types::Secret;

use crate::base::json;

const MIN_HIDDEN: usize = 4;
const MIN_HIDDEN_LINE: usize = 8;
const MASK: &[u8] = b"[secret]";

struct Seen {
    value: Secret,
    name: String,
    at: i64,
}

#[derive(Default)]
pub(super) struct SeenKeys(Vec<Seen>);

impl SeenKeys {
    pub fn add(&mut self, name: &str, value: &Secret, at: i64) {
        if value.expose().encode_utf16().count() < MIN_HIDDEN {
            return;
        }
        match self.0.iter_mut().find(|seen| seen.value.expose() == value.expose()) {
            Some(seen) => {
                name.clone_into(&mut seen.name);
                seen.at = at;
            }
            None => {
                self.0.push(Seen { value: value.clone(), name: name.to_owned(), at });
                self.0.sort_by_key(|seen| std::cmp::Reverse(seen.value.expose().encode_utf16().count()));
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn forget_before(&mut self, at: i64) {
        self.0.retain(|seen| seen.at > at);
    }

    pub fn hide(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for Seen { value, name, .. } in &self.0 {
            let quoted = json::stringify(&value.expose());
            for form in [value.expose(), &quoted[1..quoted.len() - 1]] {
                out = out.replace(form, &format!("<secret>{name}</secret>"));
            }
        }
        out
    }
}

pub(super) struct Mask {
    hidden: Vec<Vec<u8>>,
    held: Vec<u8>,
}

fn opens_or_ends_a_key(line: &str) -> bool {
    line.strip_prefix("-----")
        .and_then(|line| line.strip_prefix("BEGIN ").or_else(|| line.strip_prefix("END ")))
        .and_then(|line| line.strip_suffix("-----"))
        .is_some_and(|label| !label.contains('-'))
}

impl Mask {
    pub fn of<'a>(values: impl IntoIterator<Item = &'a str>) -> Self {
        let mut hidden: Vec<Vec<u8>> = Vec::new();
        for value in values {
            if value.contains('\n') {
                let lines = value.lines().map(str::trim).filter(|line| line.len() >= MIN_HIDDEN_LINE && !opens_or_ends_a_key(line));
                hidden.extend(lines.map(|line| line.as_bytes().to_vec()));
            } else if value.len() >= MIN_HIDDEN {
                hidden.push(value.as_bytes().to_vec());
            }
        }
        hidden.sort_by_key(|value| std::cmp::Reverse(value.len()));
        Self { hidden, held: Vec::new() }
    }

    pub fn through(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.held.extend_from_slice(bytes);
        self.pass(false)
    }

    pub fn rest(&mut self) -> Vec<u8> {
        self.pass(true)
    }

    fn pass(&mut self, last: bool) -> Vec<u8> {
        let held = std::mem::take(&mut self.held);
        let mut out = Vec::with_capacity(held.len());
        let mut at = 0;
        'bytes: while at < held.len() {
            let rest = &held[at..];
            for value in &self.hidden {
                if rest.starts_with(value) {
                    out.extend_from_slice(MASK);
                    at += value.len();
                    continue 'bytes;
                }
                if !last && value.starts_with(rest) {
                    break 'bytes;
                }
            }
            out.push(held[at]);
            at += 1;
        }
        self.held = held[at..].to_vec();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn masked(values: &[&str], chunks: &[&str]) -> String {
        let mut mask = Mask::of(values.iter().copied());
        let mut out: Vec<u8> = chunks.iter().flat_map(|chunk| mask.through(chunk.as_bytes())).collect();
        out.extend(mask.rest());
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn masks_a_value_however_the_output_is_cut() {
        let text = "key=gm-secret-value, again gm-secret-value.";
        for cut in 0..=text.len() {
            assert_eq!(masked(&["gm-secret-value"], &[&text[..cut], &text[cut..]]), "key=[secret], again [secret].", "cut at {cut}");
        }
        assert_eq!(masked(&["gm-secret-value"], &["ends with gm-secret"]), "ends with gm-secret");
    }

    #[test]
    fn masks_the_longest_value_first() {
        assert_eq!(masked(&["token", "token-long"], &["token", "-long token"]), "[secret] [secret]");
        assert_eq!(masked(&["abc", ""], &["abc"]), "abc", "too short: found by chance anywhere");
    }

    #[test]
    fn says_at_once_what_cannot_be_a_key() {
        let mut mask = Mask::of(["gm-secret-value"]);
        assert_eq!(mask.through(b"Continue? "), b"Continue? ");
        assert_eq!(mask.through(b"yes gm-"), b"yes ");
        assert_eq!(mask.through(b"x"), b"gm-x");
    }

    #[test]
    fn masks_each_line_of_a_value_of_several() {
        let key = "-----BEGIN PRIVATE KEY-----\r\n  MIGTAgEAMBMG\nshort\n-----END PRIVATE KEY-----";
        assert_eq!(masked(&[key], &[key]), "-----BEGIN PRIVATE KEY-----\r\n  [secret]\nshort\n-----END PRIVATE KEY-----");
    }
}
