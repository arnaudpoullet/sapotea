//! The browser's clock.

use leptos::web_sys::js_sys::Date;
use leptos::web_sys::js_sys::wasm_bindgen::JsValue;

const MS_PER_SECOND: f64 = 1000.0;
const DATE_LENGTH: usize = "2026-12-31".len();
const MINUTE_LENGTH: usize = "2026-12-31T14:05".len();

/// Unix time in seconds.
pub fn now() -> i64 {
    (Date::now() / MS_PER_SECOND) as i64
}

/// Reads what a `datetime-local` field holds, as UTC.
pub fn parse_minute(value: &str) -> Option<i64> {
    let milliseconds = Date::parse(&format!("{value}Z"));
    milliseconds.is_finite().then_some((milliseconds / MS_PER_SECOND) as i64)
}

fn iso_text(seconds: i64) -> String {
    Date::new(&JsValue::from_f64(seconds as f64 * MS_PER_SECOND)).to_iso_string().into()
}

/// `2026-12-31`, in UTC.
pub fn date_text(seconds: i64) -> String {
    iso_text(seconds).chars().take(DATE_LENGTH).collect()
}

/// `2026-12-31 14:05`, in UTC.
pub fn minute_text(seconds: i64) -> String {
    iso_text(seconds).chars().take(MINUTE_LENGTH).collect::<String>().replace('T', " ")
}
