//! The dates `Intl.DateTimeFormat` wrote, in the two languages of Snowkite.

use jiff::ZonedDateTime;

/// `new Intl.DateTimeFormat(locale, { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric', hour: '2-digit',
/// minute: '2-digit' })`, for the locales the server's texts name: `fr-FR`, and `en-GB` for any other.
pub fn long(locale: &str, at: &ZonedDateTime) -> String {
    let french = locale.starts_with("fr");
    let (days, months) = if french { (FRENCH_DAYS, FRENCH_MONTHS) } else { (ENGLISH_DAYS, ENGLISH_MONTHS) };
    let day = days[at.weekday().to_monday_zero_offset() as usize];
    let month = months[at.month() as usize - 1];
    let (number, year, hour, minute) = (at.day(), at.year(), at.hour(), at.minute());
    if french { format!("{day} {number} {month} {year} à {hour:02}:{minute:02}") } else { format!("{day}, {number} {month} {year} at {hour:02}:{minute:02}") }
}

const ENGLISH_DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const ENGLISH_MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const FRENCH_DAYS: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
const FRENCH_MONTHS: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::Timestamp;

    #[test]
    fn writes_a_date_in_both_languages() {
        // printed by node 24
        for (at, zone, english, french) in [
            ("2026-12-23T04:46:00Z", "Europe/Paris", "Wednesday, 23 December 2026 at 05:46", "mercredi 23 décembre 2026 à 05:46"),
            ("2026-01-01T00:05:00Z", "UTC", "Thursday, 1 January 2026 at 00:05", "jeudi 1 janvier 2026 à 00:05"),
            ("2026-03-01T12:00:00Z", "America/New_York", "Sunday, 1 March 2026 at 07:00", "dimanche 1 mars 2026 à 07:00"),
            ("2026-08-31T23:59:00Z", "Asia/Kolkata", "Tuesday, 1 September 2026 at 05:29", "mardi 1 septembre 2026 à 05:29"),
        ] {
            let at = at.parse::<Timestamp>().unwrap().in_tz(zone).unwrap();
            assert_eq!((long("en-GB", &at).as_str(), long("fr-FR", &at).as_str()), (english, french));
        }
    }
}
