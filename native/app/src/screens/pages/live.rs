//! What is known of a page of claude.ai, account by account: which one shows it, and when to ask again. Nothing is drawn
//! nor asked here.

use std::collections::BTreeMap;
use std::sync::mpsc::Receiver;

use serde_json::Value;

/// How often it is looked whether one is to be asked.
pub(super) const PACE: std::time::Duration = std::time::Duration::from_millis(500);
/// How often a page is asked what it shows, in seconds: until it said, then to hear of a sign-in or a sign-out in it.
const LOOK: f64 = 0.5;
const LOOK_AGAIN: f64 = 2.0;
/// An answer that is not there by then never comes: the page was on its way out.
const ANSWER: f64 = 3.0;
const LOOKS_BEFORE_UNKNOWN: u32 = 20;
/// A page that did not say a word is given up before `claude_pages` opens it in the browser: nobody sees that one.
const SILENCE: f64 = 12.0;

/// `src/command/PagesView.tsx` asks the same, and its title with it.
pub(super) const PROBE: &str = r"(() => {
  const org = (document.cookie.match(/(?:^|; )lastActiveOrg=([^;]*)/) || [])[1] || '';
  const state = (() => {
    if (location.hostname !== 'claude.ai') return 'away';
    if (!location.pathname.includes('artifact')) return ['/login', '/magic-link', '/sso', '/oauth'].some((start) => location.pathname.startsWith(start)) ? 'away' : 'home';
    if (document.querySelector('#frame-slot iframe')) return 'shown';
    const error = document.getElementById('err');
    if (error && error.getClientRects().length) return error.querySelector('[data-sign-in]') || !org ? 'signedOut' : 'denied';
    return 'loading';
  })();
  return { state, org: org.slice(0, 100), title: document.title.slice(0, 200) };
})()";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Seen {
    #[default]
    Loading,
    Shown,
    /// on a sign-in page
    Away,
    /// elsewhere on claude.ai, where a sign-in may end
    Home,
    SignedOut,
    Denied,
    /// signed in to claude.ai as someone else than the account says
    OtherAccount,
    /// it never told: shown as it is
    Unknown,
}

impl Seen {
    fn blocked(self) -> bool {
        matches!(self, Self::SignedOut | Self::Denied | Self::OtherAccount)
    }

    fn settled(self) -> bool {
        self.blocked() || self == Self::Unknown
    }
}

/// What a page answered.
#[derive(Debug, Default)]
pub(super) struct Said {
    pub state: Seen,
    pub org: String,
    pub title: String,
}

impl Said {
    fn read(words: &str) -> Option<Self> {
        let said: Value = serde_json::from_str(words).ok()?;
        let state = match said["state"].as_str()? {
            "loading" => Seen::Loading,
            "shown" => Seen::Shown,
            "away" => Seen::Away,
            "home" => Seen::Home,
            "signedOut" => Seen::SignedOut,
            "denied" => Seen::Denied,
            _ => return None,
        };
        let text = |key: &str| said[key].as_str().unwrap_or_default().to_owned();
        Some(Self { state, org: text("org"), title: text("title") })
    }
}

/// An account, as a page needs it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Who {
    pub id: String,
    pub name: String,
    pub email: String,
    pub org: String,
}

impl Who {
    /// Where its sign-in to claude.ai is kept: the same as the page's `partitionOf`.
    pub fn store(&self) -> String {
        let of = [&self.email, &self.id].into_iter().find(|one| !one.is_empty()).map_or("main", String::as_str);
        let kept = |letter: char| if letter.is_ascii_alphanumeric() || letter == '_' || letter == '-' { letter } else { '_' };
        // as many "_" as JavaScript counts
        format!("persist:claude-{}", of.to_lowercase().chars().flat_map(|letter| std::iter::repeat_n(kept(letter), letter.len_utf16())).collect::<String>())
    }
}

#[derive(Default)]
struct Watch {
    seen: Seen,
    since: Option<f64>,
    next: f64,
    looks: u32,
    asked: Option<(f64, Receiver<String>)>,
    signing_in: bool,
    returned: bool,
}

/// One page, and the accounts that try it.
#[derive(Default)]
pub(super) struct Live {
    pub url: String,
    pub current: String,
    /// picked by the user: no other account is tried
    pub chosen: bool,
    pub title: String,
    watches: BTreeMap<String, Watch>,
}

impl Live {
    pub fn new(url: &str, current: &str) -> Self {
        Self { url: url.to_owned(), current: current.to_owned(), ..Self::default() }
    }

    pub fn seen(&self, id: &str) -> Seen {
        self.watches.get(id).map(|watch| watch.seen).unwrap_or_default()
    }

    pub fn mine(&self) -> Seen {
        self.seen(&self.current)
    }

    fn others<'a>(&self, all: &'a [Who]) -> impl Iterator<Item = &'a Who> {
        all.iter().filter(|one| one.id != self.current)
    }

    /// Those that try it out of sight: until one shows it, or all have answered.
    pub fn trying<'a>(&self, all: &'a [Who]) -> Vec<&'a Who> {
        if !self.mine().blocked() || self.chosen {
            return vec![];
        }
        self.others(all).filter(|one| !self.seen(&one.id).settled()).collect()
    }

    /// No account opens it, and it can be said.
    pub fn all_blocked(&self, all: &[Who]) -> bool {
        self.mine().blocked() && (self.chosen || self.others(all).all(|one| self.seen(&one.id).blocked()))
    }

    pub fn any_denied(&self, all: &[Who]) -> bool {
        all.iter().any(|one| self.seen(&one.id) == Seen::Denied)
    }

    pub fn choose(&mut self, id: &str) {
        (self.current, self.chosen) = (id.to_owned(), true);
    }

    pub fn forget(&mut self, id: &str) {
        self.watches.remove(id);
    }

    /// The current one shows it, or one that tried it does and takes over. True when the account shown is another.
    pub fn settle(&mut self, all: &[Who]) -> bool {
        // one that is no longer there
        let gone = !all.iter().any(|one| one.id == self.current);
        let found = self.trying(all).into_iter().find(|one| self.seen(&one.id) == Seen::Shown).map(|one| one.id.clone());
        if let Some(id) = found.or(gone.then(|| all.first().map(|one| one.id.clone())).flatten()) {
            self.current = id;
            return true;
        }
        false
    }

    /// Whether the page of this account is to be asked now.
    pub fn due(&mut self, id: &str, now: f64) -> bool {
        let watch = self.watches.entry(id.to_owned()).or_default();
        watch.since.get_or_insert(now);
        watch.asked.is_none() && now >= watch.next
    }

    /// It was asked; with no `answer` to come, there is no page yet.
    pub fn asked(&mut self, id: &str, now: f64, answer: Option<Receiver<String>>) {
        if let Some(watch) = self.watches.get_mut(id) {
            watch.next = now + if matches!(watch.seen, Seen::Shown | Seen::Denied | Seen::OtherAccount | Seen::Unknown) { LOOK_AGAIN } else { LOOK };
            watch.asked = answer.map(|answer| (now, answer));
        }
    }

    /// What it answered, if it did. One that stays silent is given up.
    pub fn answer(&mut self, id: &str, now: f64) -> Option<Said> {
        let watch = self.watches.get_mut(id)?;
        if watch.seen == Seen::Loading && watch.looks == 0 && watch.since.is_some_and(|since| now - since > SILENCE) {
            watch.seen = Seen::Unknown;
        }
        let (at, answer) = watch.asked.as_ref()?;
        let words = match answer.try_recv() {
            Ok(words) => Some(words),
            // asked again in its turn
            Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
            Err(std::sync::mpsc::TryRecvError::Empty) if now - at > ANSWER => None,
            Err(std::sync::mpsc::TryRecvError::Empty) => return None,
        };
        watch.asked = None;
        Said::read(&words?)
    }

    /// Takes what the page of an account said. True when it must go back to its address, once a sign-in ended elsewhere.
    pub fn hear(&mut self, who: &Who, said: &Said) -> bool {
        let mut seen = said.state;
        if matches!(seen, Seen::Shown | Seen::Denied) && !who.org.is_empty() && !said.org.is_empty() && who.org != said.org {
            seen = Seen::OtherAccount;
        }
        let watch = self.watches.entry(who.id.clone()).or_default();
        if matches!(seen, Seen::Away | Seen::SignedOut) {
            watch.signing_in = true;
        }
        if seen == Seen::Home && watch.signing_in && !watch.returned {
            watch.returned = true;
            return true;
        }
        if seen == Seen::Loading {
            // it only changes what it shows
            if watch.seen == Seen::Shown {
                return false;
            }
            watch.looks += 1;
        } else {
            watch.looks = 0;
        }
        watch.seen = match seen {
            Seen::Loading if watch.looks >= LOOKS_BEFORE_UNKNOWN => Seen::Unknown,
            Seen::Home => Seen::Unknown,
            seen => seen,
        };
        if watch.seen == Seen::Shown && who.id == self.current {
            self.title = title(&said.title);
        }
        false
    }
}

/// The title of a page without the name of the site; "" when there is nothing else.
fn title(whole: &str) -> String {
    let name = whole.trim_end().strip_suffix("Claude").map(str::trim_end).and_then(|start| start.strip_suffix(['-', '–', '|']));
    let own = name.unwrap_or(whole).trim();
    if own == "Claude" {
        return String::new();
    }
    // a page writes what it wants there: one line, that does not turn over the words around it
    let odd = |letter: &char| letter.is_control() || matches!(letter, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    own.chars().filter(|letter| !odd(letter)).take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::{Live, Said, Seen, Who, title};

    fn who(id: &str, email: &str, org: &str) -> Who {
        Who { id: id.into(), name: String::new(), email: email.into(), org: org.into() }
    }

    #[test]
    fn a_sign_in_is_kept_where_the_page_kept_it() {
        assert_eq!(who("work", "Me.Too@Example.com", "").store(), "persist:claude-me_too_example_com");
        assert_eq!(who("work-2", "", "").store(), "persist:claude-work-2");
        assert_eq!(who("", "", "").store(), "persist:claude-main");
        assert_eq!(who("", "é𝄞@x", "").store(), "persist:claude-____x");
    }

    #[test]
    fn the_name_of_the_site_is_no_title() {
        for (whole, own) in [
            ("Sales - Claude", "Sales"),
            ("Sales | Claude", "Sales"),
            ("Claude", ""),
            (" ", ""),
            ("About Claude", "About Claude"),
            ("A - B – Claude", "A - B"),
            ("Two\nlines\u{202e}", "Twolines"),
        ] {
            assert_eq!(title(whole), own, "{whole}");
        }
    }

    #[test]
    fn a_title_is_no_longer_than_a_line_can_be() {
        assert_eq!(title(&"é".repeat(5000)).chars().count(), 200);
    }

    #[test]
    fn a_page_that_moves_on_after_it_showed_is_still_shown() {
        let mut live = Live::new("u", "");
        let me = who("", "", "");
        let said = |state| Said { state, ..Said::default() };
        live.hear(&me, &said(Seen::Shown));
        live.hear(&me, &said(Seen::Loading));
        assert_eq!(live.mine(), Seen::Shown);
        // signed out since, then in again: it loads
        live.hear(&me, &said(Seen::SignedOut));
        live.hear(&me, &said(Seen::Loading));
        assert_eq!(live.mine(), Seen::Loading);
    }

    #[test]
    fn an_answer_that_makes_no_sense_changes_nothing() {
        let mut live = Live::new("u", "");
        for words in ["", "null", "{\"state\":\"otherAccount\"}", "[1", "{\"state\":3}"] {
            let (send, answer) = std::sync::mpsc::channel();
            assert!(live.due("", 100.0));
            live.asked("", 0.0, Some(answer));
            send.send(words.to_owned()).unwrap();
            assert!(live.answer("", 100.0 - 95.0).is_none(), "{words}");
            live.forget("");
        }
    }
}
