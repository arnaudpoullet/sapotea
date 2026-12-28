//! What an admin does when a checked parcel can't reach its customer by itself.

use crate::requests::since;
use common::client;
use common::model::enums::{AttemptReason, ShippingStatus};
use common::model::error::ErrorCode;
use common::model::parcel::is_valid_note;
use common::model::phone::Phone;
use common::model::request::Address;
use common::model::shipping::{AdminShipping, Override, Retry};
use common::routes::{abs_request_code, abs_request_delivery, abs_request_loss_refund, abs_request_problem_end, abs_request_retry};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use ui::action::Action;
use ui::style::{BUTTON, INPUT};
use uuid::Uuid;

const LABEL: &str = "flex flex-col gap-1";

fn status_name(status: ShippingStatus) -> &'static str {
    match status {
        ShippingStatus::Packing => "waiting for its expedition",
        ShippingStatus::Shipped => "shipped",
        ShippingStatus::Arrived => "in the destination country",
        ShippingStatus::Delivering => "out for delivery",
        ShippingStatus::Ready => "at the pickup point",
        ShippingStatus::Delivered => "delivered",
    }
}

fn reason_name(reason: AttemptReason) -> &'static str {
    match reason {
        AttemptReason::Absent => "nobody was home",
        AttemptReason::Unreachable => "the customer could not be reached",
        AttemptReason::WrongAddress => "the address was not found",
    }
}

/// The two ways to end a problem once the carrier has checked the parcel.
#[component]
pub fn ProblemDecision(request_id: Uuid, action: Action, load: Callback<Uuid>) -> impl IntoView {
    let send = move |path: String, question: &str| {
        if window().confirm_with_message(question).unwrap_or(false) {
            action.run(async move { client::post_empty(&path, &()).await }, move |()| load.run(request_id));
        }
    };
    let go_on = move |_| send(abs_request_problem_end(request_id), "The parcel goes on as it is. Did the customer agree?");
    let refund = move |_| {
        send(
            abs_request_loss_refund(request_id),
            "The customer gets everything back, the shopper keeps their money, and the carrier earns nothing for this parcel. This can't be undone. Continue?",
        );
    };
    view! {
        <section class="my-4 flex max-w-3xl flex-wrap gap-4 rounded border border-ink/30 p-4">
            <p class="w-full">"The parcel waits for your decision."</p>
            <button class=BUTTON disabled=move || action.pending.get() on:click=go_on>"Deliver it anyway"</button>
            <button class="underline" disabled=move || action.pending.get() on:click=refund>"Refund the customer"</button>
        </section>
    }
}

/// `address` is where a courier brings it. A pickup point has none.
#[component]
pub fn ShippingSection(request_id: Uuid, shipping: AdminShipping, address: Option<Address>, is_open: bool, action: Action, load: Callback<Uuid>) -> impl IntoView {
    let AdminShipping { status, is_held, is_locked, .. } = shipping;
    let reason = RwSignal::new(String::new());
    let renew = move |_| {
        if window()
            .confirm_with_message("The customer receives another code, and the old one stops working. Continue?")
            .unwrap_or(false)
        {
            action.run(async move { client::post_empty(&abs_request_code(request_id), &()).await }, move |()| load.run(request_id));
        }
    };
    let deliver = move |event: SubmitEvent| {
        event.prevent_default();
        let delivered = Some(reason.get_untracked())
            .filter(|reason| is_valid_note(reason))
            .map(|reason| Override { reason })
            .ok_or(ErrorCode::InvalidValue);
        action.run(async move { client::post_empty(&abs_request_delivery(request_id), &delivered?).await }, move |()| load.run(request_id));
    };
    let has_code = is_open && (status == ShippingStatus::Ready || (status == ShippingStatus::Delivering && address.is_some()));
    let in_country = is_open && status >= ShippingStatus::Arrived;
    let failures = shipping.failures.into_iter().map(|failure| {
        view! { <li class="whitespace-pre-line">"Not delivered: " {reason_name(failure.reason)} {failure.courier.map(|courier| format!(" ({courier})"))} " - " {since(failure.at)} " ago" {(!failure.note.is_empty()).then(|| format!(" - {}", failure.note))}</li> }
    });
    let events = shipping.events.into_iter().map(|event| view! { <li>{status_name(event.status)} " - " {since(event.at)} " ago"</li> });
    view! {
        <h2 class="mt-8 text-xl">"Transport"</h2>
        <p>{status_name(status)} {shipping.expedition.map(|reference| format!(", expedition {reference}"))} {shipping.courier.map(|courier| format!(", courier: {courier}"))}</p>
        <ul>{events.collect_view()}</ul>
        <ul>{failures.collect_view()}</ul>
        {(is_open && is_held).then(|| view! { <RetryForm request_id address action load/> })}
        {(is_open && is_locked).then(|| view! { <p class="font-bold">"Too many wrong codes: nobody can deliver this parcel until you send another code."</p> })}
        {has_code.then(|| view! { <button class=format!("{BUTTON} my-4") disabled=move || action.pending.get() on:click=renew>"Send another code"</button> })}
        {in_country.then(|| view! {
            <details>
                <summary>"The customer has it, but without the code"</summary>
                <form class="my-4 flex max-w-3xl flex-col gap-4" on:submit=deliver>
                    <label class=LABEL>"How do you know?" <textarea class=INPUT required maxlength="500" rows="2" bind:value=reason></textarea></label>
                    <button class=format!("{BUTTON} self-start") disabled=move || action.pending.get()>"It was delivered"</button>
                </form>
            </details>
        })}
    }
}

/// Too many deliveries failed. The address may be the reason.
#[component]
fn RetryForm(request_id: Uuid, address: Option<Address>, action: Action, load: Callback<Uuid>) -> impl IntoView {
    let Some(address) = address else { return ().into_any() };
    let district = RwSignal::new(address.district.clone());
    let description = RwSignal::new(address.description.clone());
    let landmarks = RwSignal::new(address.landmarks.clone());
    let phone = RwSignal::new(address.phone.as_str().to_owned());
    let address = StoredValue::new(address);
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let retry = Phone::parse(&phone.get_untracked()).ok_or(ErrorCode::InvalidPhone).map(|phone| {
            let before = address.get_value();
            let after = Address {
                district: district.get_untracked(),
                description: description.get_untracked(),
                landmarks: landmarks.get_untracked(),
                phone,
                ..before.clone()
            };
            Retry {
                address: (after != before).then_some(after),
            }
        });
        action.run(async move { client::post_empty(&abs_request_retry(request_id), &retry?).await }, move |()| load.run(request_id));
    };
    view! {
        <form class="my-4 flex max-w-3xl flex-wrap items-end gap-4 rounded border border-ink/30 p-4" on:submit=submit>
            <p class="w-full">"Too many deliveries failed. Call the customer, correct the address if needed, then let the courier try again."</p>
            <label class=LABEL>"District" <input class=INPUT required bind:value=district/></label>
            <label class=LABEL>"Address" <input class=INPUT required bind:value=description/></label>
            <label class=LABEL>"Landmarks" <input class=INPUT bind:value=landmarks/></label>
            <label class=LABEL>"Phone" <input class=INPUT required type="tel" bind:value=phone/></label>
            <button class=BUTTON disabled=move || action.pending.get()>"Try again"</button>
        </form>
    }
    .into_any()
}
