use crate::session::error_text;
use common::client;
use common::model::error::ErrorCode;
use common::model::settings::Settings;
use common::routes::ABS_ADMIN_SETTINGS;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;
use ui::style::{BUTTON, INPUT};

const BPS_PER_PERCENT: f64 = 100.0;

/// The text of each field, in the order of the form.
type Fields = [RwSignal<String>; 10];

const LABELS: [&str; 10] = [
    "Commission (%)",
    "Shopper advance, when the price is not verified (%)",
    "Accepted price difference (%)",
    "A request stays open (hours)",
    "Open requests per customer, at most",
    "An offer is valid (hours)",
    "Time to order after payment (hours)",
    "Digits in a delivery code",
    "Wrong delivery codes before it locks",
    "Failed home deliveries before a hold",
];
/// The first fields are rates, shown as percentages.
const RATES: usize = 3;

fn show(settings: &Settings, fields: &Fields) {
    for (index, ((_, value), field)) in settings.fields().into_iter().zip(fields).enumerate() {
        field.set(if index < RATES { (f64::from(value) / BPS_PER_PERCENT).to_string() } else { value.to_string() });
    }
}

fn read(fields: &Fields) -> Option<Settings> {
    let rate = |index: usize| {
        let percent: f64 = fields[index].get_untracked().trim().replace(',', ".").parse().ok()?;
        // Out of range values saturate, and are then refused.
        Some((percent * BPS_PER_PERCENT).round() as i32)
    };
    let number = |index: usize| fields[index].get_untracked().trim().parse().ok();
    Some(Settings {
        commission_bps: rate(0)?,
        advance_bps: rate(1)?,
        price_tolerance_bps: rate(2)?,
        request_open_hours: number(3)?,
        max_open_requests: number(4)?,
        offer_valid_hours: number(5)?,
        order_deadline_hours: number(6)?,
        delivery_code_digits: number(7)?,
        delivery_code_attempts: number(8)?,
        delivery_attempts: number(9)?,
    })
}

#[component]
pub fn SettingsPage() -> impl IntoView {
    let fields: Fields = std::array::from_fn(|_| RwSignal::new(String::new()));
    let error = RwSignal::new(None::<ErrorCode>);
    let (pending, saved) = (RwSignal::new(true), RwSignal::new(false));

    // The user may have left the page before an answer arrives, hence `try_set`.
    Effect::new(move |_| {
        spawn_local(async move {
            let result = client::get::<Settings>(ABS_ADMIN_SETTINGS).await;
            if pending.try_set(false).is_some() {
                return;
            }
            match result {
                Ok(settings) => show(&settings, &fields),
                Err(code) => error.set(Some(code)),
            }
        });
    });
    let save = move |event: SubmitEvent| {
        event.prevent_default();
        if pending.get_untracked() {
            return;
        }
        saved.set(false);
        error.set(None);
        let Some(settings) = read(&fields).filter(Settings::is_valid) else {
            error.set(Some(ErrorCode::InvalidValue));
            return;
        };
        pending.set(true);
        spawn_local(async move {
            let result = client::put_empty(ABS_ADMIN_SETTINGS, &settings).await;
            if pending.try_set(false).is_some() {
                return;
            }
            match result {
                Ok(()) => saved.set(true),
                Err(code) => error.set(Some(code)),
            }
        });
    };
    let rows = LABELS.into_iter().zip(fields).map(|(label, field)| {
        view! {
            <label class="flex flex-col gap-1">{label} <input class=INPUT inputmode="decimal" required bind:value=field/></label>
        }
    });
    view! {
        <h1 class="text-3xl">"Settings"</h1>
        <form class="my-4 flex max-w-xl flex-col gap-4" on:submit=save>
            {rows.collect_view()}
            <p>"The commission and the advance cannot exceed 100% together."</p>
            <button class=BUTTON disabled=move || pending.get()>"Save"</button>
            <p role="status">{move || saved.get().then_some("Saved.")}</p>
            <p role="alert">{move || error.get().map(error_text)}</p>
        </form>
    }
}
