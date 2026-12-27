//! How amounts and durations are written, the same way on every page.

use rust_decimal::Decimal;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const GROUP: usize = 3;
const CENTS: u32 = 2;

/// The two largest units, such as `3 d 4 h` or `12 min`. The letter for days depends on the language.
pub fn duration(seconds: i64, day: &str) -> String {
    let seconds = seconds.max(0);
    let (days, hours, minutes) = (seconds / DAY, seconds % DAY / HOUR, seconds % HOUR / MINUTE);
    match (days, hours) {
        (0, 0) => format!("{minutes} min"),
        (0, _) => format!("{hours} h {minutes} min"),
        _ => format!("{days} {day} {hours} h"),
    }
}

/// `65 596 XOF` or `1 234.50 EUR`, with spaces that never end a line. Whole amounts have no decimals.
pub fn money(amount: Decimal, currency: &str) -> String {
    let amount = amount.normalize();
    let text = if amount.scale() == 0 {
        amount.to_string()
    } else {
        format!("{amount:.*}", amount.scale().max(CENTS) as usize)
    };
    let (whole, decimals) = text.split_once('.').map_or((text.as_str(), None), |(whole, decimals)| (whole, Some(decimals)));
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(GROUP) {
            grouped.push('\u{a0}');
        }
        grouped.push(digit);
    }
    let decimals = decimals.map(|decimals| format!(".{decimals}")).unwrap_or_default();
    format!("{grouped}{decimals}\u{a0}{currency}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::dec;

    #[test]
    fn writes_amounts_and_durations() {
        for (amount, currency, expected) in [
            (dec!(65596.000), "XOF", "65 596 XOF"),
            (dec!(1234567.5), "EUR", "1 234 567.50 EUR"),
            (dec!(80.00), "EUR", "80 EUR"),
            (dec!(999), "EUR", "999 EUR"),
        ] {
            assert_eq!(money(amount, currency).replace('\u{a0}', " "), expected);
        }
        let durations = [59, 12 * MINUTE, 5 * HOUR + 60, 3 * DAY + 4 * HOUR + 59, -5].map(|seconds| duration(seconds, "d"));
        assert_eq!(durations, ["0 min", "12 min", "5 h 1 min", "3 d 4 h", "0 min"]);
    }
}
