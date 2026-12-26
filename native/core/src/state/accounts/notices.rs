//! Which notice card shows, one at a time (notice-cards.ts).

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Notice {
    SignedOut,
    Limit,
    Update,
    Phone,
    Star,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NoticeFacts<'a> {
    /// Claude refused an account's sign-in: its sessions fail until the user signs in again, so it comes before all
    pub signed_out: bool,
    /// a usage limit stopped sessions and asks what they do: first, even over a waiting permission, and on a phone
    pub limit: bool,
    /// a session waits for a permission or the answer to a question: nothing else covers it
    pub blocked: bool,
    /// the version downloaded and ready
    pub ready: Option<&'a str>,
    pub update_dismissed: &'a str,
    pub can_restart: bool,
    pub phone_done: bool,
    pub phone_possible: bool,
    pub devices: usize,
    pub looked: bool,
    pub star_due: bool,
}

pub fn notice_shown(facts: &NoticeFacts) -> Option<Notice> {
    if facts.signed_out {
        return Some(Notice::SignedOut);
    }
    if facts.limit {
        return Some(Notice::Limit);
    }
    if facts.blocked {
        return None;
    }
    if facts.can_restart && facts.ready.is_some_and(|ready| !ready.is_empty() && ready != facts.update_dismissed) {
        return Some(Notice::Update);
    }
    if !facts.looked {
        return None;
    }
    if !facts.phone_done && facts.phone_possible && facts.devices == 0 {
        return Some(Notice::Phone);
    }
    facts.star_due.then_some(Notice::Star)
}
