//! The parcel of an order: where it is, and what an admin can correct.

use crate::requests::since;
use crate::session::error_text;
use crate::shippings::{ProblemDecision, ShippingSection};
use crate::testing::TestTrackingArea;
use common::client;
use common::format::money;
use common::model::enums::{DifferenceStatus, InboundStatus, ParcelStatus, ProblemKind};
use common::model::error::ErrorCode;
use common::model::parcel::{AdminParcel, Inbound, Loss, is_valid_note};
use common::model::request::Address;
use common::model::tracking::{MAX_CARRIER_LENGTH, TrackingOverride};
use common::routes::{ABS_TRACKING_CARRIERS, abs_request_loss, abs_request_tracking};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use ui::action::Action;
use ui::style::{BUTTON, INPUT, LINK};
use uuid::Uuid;

const LABEL: &str = "flex flex-col gap-1";

fn status_name(status: ParcelStatus) -> &'static str {
    match status {
        ParcelStatus::Created => "bought, not sent yet",
        ParcelStatus::AwaitingReception => "on its way to the carrier",
        ParcelStatus::DeliveredToWarehouse => "at the carrier, not checked yet",
        ParcelStatus::Received => "received and checked",
    }
}

fn problem_name(kind: ProblemKind) -> &'static str {
    match kind {
        ProblemKind::WrongItem => "Wrong or incomplete item",
        ProblemKind::Damaged => "Damaged",
        ProblemKind::Lost => "Lost",
    }
}

#[component]
pub fn ParcelSection(request_id: Uuid, parcel: AdminParcel, address: Option<Address>, is_open: bool, action: Action, load: Callback<Uuid>) -> impl IntoView {
    let is_received = parcel.status == ParcelStatus::Received;
    let can_pretend = parcel.is_pretend && !is_received;
    let must_decide = is_open && is_received && parcel.problems.iter().any(|past| past.closed_at.is_none());
    let problems = parcel.problems.into_iter().map(|past| {
        let opened_at = past.problem.opened_at;
        let end = past.closed_at.map_or_else(|| "open".to_owned(), |at| format!("solved {} ago", since(at)));
        view! { <li class="whitespace-pre-line">{problem_name(past.problem.kind)} ": " {past.problem.note} {format!(" - {} ago, {end}", since(opened_at))}</li> }
    });
    let events = parcel
        .events
        .into_iter()
        .map(|event| view! { <li>{status_name(event.status)} {event.site.map(|site| format!(" ({site})"))} " - " {since(event.at)} " ago"</li> });
    let difference = parcel.difference.map(|difference| {
        let status = match difference.status {
            DifferenceStatus::Due => "to be paid by the customer",
            DifferenceStatus::Paid => "paid by the customer",
            DifferenceStatus::Absorbed => "paid from our commission",
            DifferenceStatus::Cancelled => "cancelled",
        };
        view! { <p>"Heavier parcel: " {money(difference.amount, &difference.currency)} ", " {status}</p> }
    });
    view! {
        <h2 class="mt-8 text-xl">"Parcel"</h2>
        <p>{status_name(parcel.status)} {parcel.weight_g.map(|grams| format!(", {grams} g"))}</p>
        {difference}
        <ul>{problems.collect_view()}</ul>
        {must_decide.then(|| view! { <ProblemDecision request_id action load/> })}
        <ul>{events.collect_view()}</ul>
        {can_pretend.then(|| view! { <TestTrackingArea request_id done=Callback::new(move |()| load.run(request_id))/> })}
        <TrackingSection request_id inbound=parcel.inbound can_change=!is_received action load/>
        {is_open.then(|| view! { <LossForm request_id action load/> })}
        {parcel.shipping.map(|shipping| view! { <ShippingSection request_id shipping address is_open action load/> })}
    }
}

#[component]
fn TrackingSection(request_id: Uuid, inbound: Option<Inbound>, can_change: bool, action: Action, load: Callback<Uuid>) -> impl IntoView {
    let followed = inbound.as_ref().is_some_and(|inbound| inbound.followed);
    let (url, number) = inbound.as_ref().map(|inbound| (inbound.url.clone(), inbound.number.clone())).unwrap_or_default();
    let (url, number, carrier) = (
        RwSignal::new(url.unwrap_or_default()),
        RwSignal::new(number.unwrap_or_default()),
        RwSignal::new(inbound.as_ref().and_then(|inbound| inbound.carrier.clone()).unwrap_or_default()),
    );
    let carriers = RwSignal::new(None::<Vec<String>>);
    let suggest = move |_| {
        let number = number.get_untracked();
        carriers.set(None);
        action.load(async move { client::post(ABS_TRACKING_CARRIERS, &number).await }, carriers);
    };
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let filled = |field: RwSignal<String>| Some(field.get_untracked()).filter(|text| !text.trim().is_empty());
        let correction = TrackingOverride {
            url: filled(url),
            number: filled(number),
            carrier: filled(carrier),
        };
        action.run(async move { client::put_empty(&abs_request_tracking(request_id), &correction).await }, move |()| load.run(request_id));
    };
    let stop = move |_| {
        if window().confirm_with_message("Stop following this parcel? The link stays.").unwrap_or(false) {
            action.run(async move { client::delete(&abs_request_tracking(request_id)).await }, move |()| load.run(request_id));
        }
    };
    let options = move || {
        let option = |name: String| {
            let chosen = name.clone();
            view! { <button type="button" class="rounded border border-ink/30 px-4 py-2" on:click=move |_| carrier.set(chosen.clone())>{name}</button> }
        };
        carriers.get().unwrap_or_default().into_iter().map(option).collect_view()
    };
    let current = inbound.map(|inbound| {
        let status = match (inbound.followed, inbound.status) {
            (false, _) => "nobody follows it",
            (true, InboundStatus::Waiting) => "no news yet",
            (true, InboundStatus::Moving) => "moving",
            (true, InboundStatus::Delivered) => "delivered",
            (true, InboundStatus::Problem) => "the delivery company has a problem",
        };
        let link = inbound
            .url
            .map(|url| view! { " - " <a class=LINK href=url target="_blank" rel="noopener noreferrer external">"open the link"</a> });
        view! { <p>"Tracking: " {inbound.carrier.map(|carrier| format!("{carrier}, "))} {inbound.number.unwrap_or_else(|| "no number".into())} ", " {status} {link}</p> }
    });
    view! {
        {current}
        {can_change.then(|| view! {
            <details>
                <summary>"Correct the tracking"</summary>
                <form class="my-4 flex max-w-3xl flex-wrap items-end gap-4" on:submit=submit>
                    <label class=format!("{LABEL} w-full")>"Link" <input class=INPUT type="url" placeholder="https://" bind:value=url/></label>
                    <label class=LABEL>"Number" <input class=INPUT maxlength="60" bind:value=number/></label>
                    <button type="button" class="underline" on:click=suggest>"Find the companies for this number"</button>
                    <label class=LABEL>"Delivery company" <input class=INPUT maxlength=MAX_CARRIER_LENGTH.to_string() placeholder="Detect it" bind:value=carrier/></label>
                    <div class="flex w-full flex-wrap gap-2">{options}</div>
                    <Show when=move || carriers.with(|list| list.as_ref().is_some_and(Vec::is_empty))><p>"No company found for this number."</p></Show>
                    <button class=BUTTON disabled=move || action.pending.get()>"Save"</button>
                    {followed.then(|| view! { <button type="button" class="underline" disabled=move || action.pending.get() on:click=stop>"Stop following it"</button> })}
                </form>
            </details>
        })}
    }
}

#[component]
fn LossForm(request_id: Uuid, action: Action, load: Callback<Uuid>) -> impl IntoView {
    let note = RwSignal::new(String::new());
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let loss = Some(note.get_untracked()).filter(|note| is_valid_note(note)).map(|note| Loss { note }).ok_or(ErrorCode::InvalidValue);
        action.run(async move { client::post_empty(&abs_request_loss(request_id), &loss?).await }, move |()| load.run(request_id));
    };
    view! {
        <details>
            <summary>"The parcel is lost"</summary>
            <form class="my-4 flex max-w-3xl flex-col gap-4" on:submit=submit>
                <label class=LABEL>"What happened? The shopper will read this." <textarea class=INPUT required maxlength="500" rows="3" bind:value=note></textarea></label>
                <p role="alert">{move || action.error.get().map(error_text)}</p>
                <button class=format!("{BUTTON} self-start") disabled=move || action.pending.get()>"Report it as lost"</button>
            </form>
        </details>
    }
}
