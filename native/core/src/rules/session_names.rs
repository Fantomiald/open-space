//! shared/session-names.ts

/// The title of a session when it has one, else its name.
pub fn display_name<'a>(name: &'a str, title: Option<&'a str>) -> &'a str {
    title.filter(|title| !title.is_empty()).unwrap_or(name)
}

/// "Session 12": a name given by number, not chosen.
pub fn is_numbered_name(name: &str) -> bool {
    name.strip_prefix("Session ").is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_the_title_else_the_name() {
        assert_eq!(display_name("Ada", Some("Export")), "Export");
        assert_eq!(display_name("Ada", Some("")), "Ada");
        assert_eq!(display_name("Ada", None), "Ada");
        assert!(is_numbered_name("Session 12"));
        assert!(!is_numbered_name("Session ") && !is_numbered_name("Session 1b") && !is_numbered_name("My Session 1"));
    }
}
