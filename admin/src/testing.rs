//! What an admin can pretend, in a test environment. Always inside a border that no other page uses, so
//! that nobody takes it for the real thing.

use crate::session::error_text;
use common::client;
use common::model::enums::InboundStatus;
use common::model::error::ErrorCode;
use common::model::money::parse;
use common::model::testing::{TestPayment, Testing};
use common::routes::{ABS_TESTING, abs_test_payment, abs_test_tracking};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use rust_decimal::Decimal;
use ui::action::Action;
use ui::style::{INPUT, TEST_AREA, TEST_TITLE};
use uuid::Uuid;

const TEST_BUTTON: &str = "rounded bg-fuchsia-700 px-4 py-2 text-white disabled:opacity-50";

#[derive(Clone, Copy)]
struct Tools(RwSignal<Testing>);

/// Call once, above the pages.
pub fn provide_tools() {
    provide_context(Tools(RwSignal::new(Testing::default())));
}

fn tools() -> Testing {
    expect_context::<Tools>().0.get()
}

/// Asks what can be pretended here, and says that this is not production.
#[component]
pub fn TestBanner() -> impl IntoView {
    let Tools(tools) = expect_context();
    let loaded = RwSignal::new(None::<Testing>);
    Effect::new(move |_| Action::default().load(client::get(ABS_TESTING), loaded));
    Effect::new(move |_| {
        if let Some(loaded) = loaded.get() {
            tools.set(loaded);
        }
    });
    view! {
        <Show when=move || tools.get().payments>
            <p class=format!("{TEST_AREA} {TEST_TITLE}")>"Test environment. In areas with this border, you can pretend that something happened. Tracking numbers that start with TEST, such as TEST123456, are followed here. Others go to the real tracking service."</p>
        </Show>
    }
}

/// Pretends that money arrived for a payment.
#[component]
pub fn TestPaymentArea(payment_id: Uuid, total: Decimal, currency: String, done: Callback<()>) -> impl IntoView {
    let action = Action::default();
    let amount = RwSignal::new(total.normalize().to_string());
    let currency = StoredValue::new(currency);
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let payment = parse(&amount.get_untracked()).map(|amount| TestPayment { amount }).ok_or(ErrorCode::InvalidValue);
        action.run(async move { client::post_empty(&abs_test_payment(payment_id), &payment?).await }, move |()| done.run(()));
    };
    view! {
        <Show when=|| tools().payments>
            <form class=TEST_AREA on:submit=submit>
                <p class=TEST_TITLE>"Test only: pretend that money arrived now"</p>
                <div class="flex flex-wrap items-end gap-4">
                    <label class="flex flex-col gap-1">{move || format!("Amount, in {}", currency.get_value())} <input class=INPUT required inputmode="decimal" bind:value=amount/></label>
                    <button class=TEST_BUTTON disabled=move || action.pending.get()>"Money arrived"</button>
                </div>
                <small>"The amount to pay is filled in. Another one is refunded, like a second payment."</small>
                <p role="alert">{move || action.error.get().map(error_text)}</p>
            </form>
        </Show>
    }
}

/// Pretends to be the delivery company. Only for a parcel that is followed.
#[component]
pub fn TestTrackingArea(request_id: Uuid, done: Callback<()>) -> impl IntoView {
    let action = Action::default();
    let button = move |status: InboundStatus, label: &'static str| {
        let pretend = move |_| action.run(async move { client::post_empty(&abs_test_tracking(request_id), &status).await }, move |()| done.run(()));
        view! { <button type="button" class=TEST_BUTTON disabled=move || action.pending.get() on:click=pretend>{label}</button> }
    };
    view! {
        <Show when=|| tools().tracking>
            <div class=TEST_AREA>
                <p class=TEST_TITLE>"Test only: pretend that the delivery company says"</p>
                <div class="flex flex-wrap gap-4">
                    {button(InboundStatus::Moving, "On its way")}
                    {button(InboundStatus::Problem, "There is a problem")}
                    {button(InboundStatus::Delivered, "Delivered to the carrier")}
                </div>
                <small>"Once delivered, the parcel stays delivered."</small>
                <p role="alert">{move || action.error.get().map(error_text)}</p>
            </div>
        </Show>
    }
}
