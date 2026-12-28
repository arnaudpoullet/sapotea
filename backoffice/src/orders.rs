//! What a shopper has to buy, once customers have paid.

use crate::i18n::{t, td_string, use_i18n};
use crate::organisations::organisation_page;
use crate::parcels::{InboundLine, ProblemLine, status_name};
use crate::session::error_text;
use crate::shopper::euros;
use common::client;
use common::format::{duration, money};
use common::model::enums::{ParcelStatus, PayoutStatus, RequestStatus, ShopperStatus};
use common::model::error::ErrorCode;
use common::model::order::{ItemPrice, Order, Purchase, ShopperPayout};
use common::model::parcel::ShopperParcel;
use common::model::places::EURO;
use common::model::tracking::{MAX_CARRIER_LENGTH, TrackingLink, clean_number, number_in};
use common::routes::{abs_order_confirmation, abs_order_purchase, abs_order_tracking, abs_order_unavailability, abs_orders, abs_shopper_tracking_carriers, page_shopping};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos_router::components::A;
use rust_decimal::Decimal;
use ui::action::Action;
use ui::style::{BUTTON, INPUT, LINK, TEST_AREA, TEST_TITLE};
use ui::time::now;
use uuid::Uuid;

const LABEL: &str = "flex flex-col gap-1";

#[derive(Clone, Copy)]
struct Work {
    organisation_id: Uuid,
    action: Action,
    orders: RwSignal<Option<Vec<Order>>>,
}

impl Work {
    fn reload(self) {
        self.action.load(async move { client::get(&abs_orders(self.organisation_id)).await }, self.orders);
    }
}

#[component]
pub fn OrdersPage() -> impl IntoView {
    organisation_page(|membership| match membership.shopper {
        Some(ShopperStatus::Approved) => view! { <Orders organisation_id=membership.organisation_id/> }.into_any(),
        _ => view! { <crate::NotFound/> }.into_any(),
    })
}

#[component]
fn Orders(organisation_id: Uuid) -> impl IntoView {
    let i18n = use_i18n();
    let work = Work {
        organisation_id,
        action: Action::default(),
        orders: RwSignal::new(None),
    };
    Effect::new(move |_| work.reload());
    let list = move || {
        work.orders.get().map(|orders| match orders.is_empty() {
            true => view! { <p>{t!(i18n, shopper.no_order)}</p> }.into_any(),
            false => view! { <ul class="flex flex-col gap-4">{orders.into_iter().map(|order| view! { <OrderCard order work/> }).collect_view()}</ul> }.into_any(),
        })
    };
    view! {
        <p><A href=page_shopping(organisation_id) attr:class=LINK>{t!(i18n, shopper.requests)}</A></p>
        <h2 class="my-4 text-xl">{t!(i18n, shopper.orders)}</h2>
        <p role="alert">{move || work.action.error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
        {list}
    }
}

#[component]
fn OrderCard(order: Order, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let Order {
        request_id,
        status,
        deadline,
        ship_to,
        ..
    } = order;
    let is_open = matches!(status, RequestStatus::Paid | RequestStatus::Confirmed);
    let name = move || {
        let locale = i18n.get_locale();
        match status {
            RequestStatus::Paid => td_string!(locale, shopper.to_confirm),
            RequestStatus::Confirmed => td_string!(locale, shopper.to_buy),
            RequestStatus::Refunded => td_string!(locale, shopper.refunded),
            _ => td_string!(locale, shopper.bought),
        }
    };
    let time_left = move || duration(deadline - now(), td_string!(i18n.get_locale(), shopper.day));
    let places = match ship_to.is_empty() {
        true => view! { <p>{t!(i18n, shopper.no_ship_to)}</p> }.into_any(),
        false => {
            let place = |place: common::model::order::ShipTo| view! { <li>{[place.name, place.address, place.landmarks, place.city].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ")}</li> };
            view! { <p>{t!(i18n, shopper.ship_to)} " " {order.carrier}</p> <ul>{ship_to.into_iter().map(place).collect_view()}</ul> }.into_any()
        }
    };
    view! {
        <li class="flex max-w-3xl flex-col gap-2 rounded border border-ink/30 p-4">
            <h3 class="font-bold">{order.product} " × " {order.quantity} " - " {name}</h3>
            {is_open.then(|| view! { <p><strong>{t!(i18n, shopper.time_left)} " " {time_left}</strong> " - " {t!(i18n, shopper.deadline_hint)}</p> })}
            <p>{order.store} " - " {money(order.price, EURO)} " - " <a class=LINK href=order.url target="_blank" rel="noopener noreferrer external">{t!(i18n, shopper.see_product)}</a></p>
            {(!order.variant.is_empty()).then(|| view! { <p>{order.variant}</p> })}
            {(status != RequestStatus::Refunded).then(|| view! {
                <p>{t!(i18n, shopper.reference)} " " <strong>{order.reference}</strong></p>
                {places}
            })}
            {order.store_reference.map(|reference| view! { <p>{t!(i18n, shopper.store_reference)} ": " {reference}</p> })}
            {order.advance.map(|advance| view! { <AdvanceLine advance status/> })}
            {matches!(status, RequestStatus::Ordered | RequestStatus::Closed).then(|| view! { <BalanceLine balance=order.balance expected=order.expected_balance/> })}
            {order.parcel.map(|parcel| view! { <ParcelSection request_id parcel test_number=order.test_number work/> })}
            {match status {
                RequestStatus::Paid => view! { <ConfirmForm request_id work/> }.into_any(),
                RequestStatus::Confirmed => view! { <PurchaseForm request_id work/> }.into_any(),
                _ => ().into_any(),
            }}
        </li>
    }
}

#[component]
fn AdvanceLine(advance: ShopperPayout, status: RequestStatus) -> impl IntoView {
    let i18n = use_i18n();
    let amount = money(advance.euros, EURO);
    match (advance.status, status) {
        (PayoutStatus::Due, RequestStatus::Ordered | RequestStatus::Closed) => view! { <p>{t!(i18n, shopper.advance_due)} " " {amount}</p> }.into_any(),
        (PayoutStatus::Due, _) => view! { <p>{t!(i18n, shopper.advance_due)} " " {amount} ". " {t!(i18n, shopper.advance_hint)}</p> }.into_any(),
        (PayoutStatus::Sent, RequestStatus::Refunded) => view! { <p class="font-bold">{t!(i18n, shopper.advance_owed)} " " {amount}</p> }.into_any(),
        (PayoutStatus::Sent, _) => view! { <p>{t!(i18n, shopper.advance_sent)} " " {amount}</p> }.into_any(),
        (PayoutStatus::Cancelled, _) => ().into_any(),
    }
}

/// The rest of the money, which the carrier's check releases.
#[component]
fn BalanceLine(balance: Option<ShopperPayout>, expected: Option<Decimal>) -> impl IntoView {
    let i18n = use_i18n();
    match (balance, expected.filter(|expected| *expected > Decimal::ZERO)) {
        (Some(balance), _) => {
            let is_sent = balance.status == PayoutStatus::Sent;
            let text = move || {
                if is_sent {
                    td_string!(i18n.get_locale(), parcels.balance_sent)
                } else {
                    td_string!(i18n.get_locale(), parcels.balance_due)
                }
            };
            view! { <p>{text} " " {money(balance.euros, EURO)}</p> }.into_any()
        }
        (None, Some(expected)) => view! { <p>{t!(i18n, parcels.balance_expected)} " " {money(expected, EURO)}</p> }.into_any(),
        (None, None) => ().into_any(),
    }
}

/// Where the parcel is, and the link that lets everyone follow it.
#[component]
fn ParcelSection(request_id: Uuid, parcel: ShopperParcel, test_number: Option<String>, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let ShopperParcel { status, inbound, problem } = parcel;
    // Once. Afterwards, an admin corrects it.
    let form = (inbound.is_none() && status != ParcelStatus::Received).then(|| view! { <TrackingForm request_id test_number work/> });
    view! {
        <p><strong>{move || status_name(i18n.get_locale(), status)}</strong></p>
        {problem.map(|problem| view! { <ProblemLine problem/> <p>{if status == ParcelStatus::Received { t!(i18n, transport.problem_handled).into_any() } else { t!(i18n, parcels.problem_hint).into_any() }}</p> })}
        {inbound.map(|inbound| view! { <InboundLine inbound/> })}
        {form}
    }
}

#[component]
fn TrackingForm(request_id: Uuid, test_number: Option<String>, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let is_test = test_number.is_some();
    let (link, number, carrier) = (RwSignal::new(String::new()), RwSignal::new(test_number.clone().unwrap_or_default()), RwSignal::new(String::new()));
    // Until the shopper types a number of their own.
    let read = StoredValue::new(test_number.clone());
    let test_number = StoredValue::new(test_number);
    let fill = move |_| {
        let is_ours = number.with_untracked(String::is_empty) || read.with_value(|read| read.as_ref() == Some(&number.get_untracked()));
        if is_ours {
            let found = link.with_untracked(|link| number_in(link)).or_else(|| test_number.get_value());
            number.set(found.clone().unwrap_or_default());
            read.set_value(found);
        }
    };
    // The companies that may carry a number, with that number.
    let suggested = RwSignal::new(None::<(String, Vec<String>)>);
    let suggest = move |_| {
        let asked = number.get_untracked();
        if clean_number(&asked).is_none() || suggested.with_untracked(|suggested| suggested.as_ref().is_some_and(|(number, _)| *number == asked)) {
            return;
        }
        // Without suggestions, the shopper types the name.
        let call = async move {
            let names: Vec<String> = client::post(&abs_shopper_tracking_carriers(work.organisation_id), &asked).await.unwrap_or_default();
            Ok((asked, names))
        };
        work.action.load(call, suggested);
    };
    let names = Memo::new(move |_| {
        let suggested = suggested.get().filter(|(asked, _)| *asked == number.get());
        suggested.map(|(_, names)| names).unwrap_or_default()
    });
    let suggestion = move |name: String| {
        let chosen = name.clone();
        view! { <button type="button" class="rounded border border-ink/30 px-4 py-2" on:click=move |_| carrier.set(chosen.clone())>{name}</button> }
    };
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let tracking = TrackingLink {
            url: link.get_untracked(),
            number: Some(number.get_untracked()).filter(|number| !number.trim().is_empty()),
            carrier: carrier.get_untracked(),
        };
        let call = async move { client::put_empty(&abs_order_tracking(work.organisation_id, request_id), &tracking).await };
        work.action.run(call, move |()| work.reload());
    };
    view! {
        <form class="flex flex-wrap items-end gap-4" on:submit=submit>
            <label class=format!("{LABEL} w-full")>{t!(i18n, parcels.link)} <input class=INPUT type="url" required placeholder="https://" bind:value=link on:input=fill on:change=suggest/></label>
            <label class=LABEL>{t!(i18n, parcels.number)} <input class=INPUT maxlength="60" bind:value=number on:change=suggest/></label>
            <label class=LABEL>{t!(i18n, parcels.company)} <input class=INPUT required maxlength=MAX_CARRIER_LENGTH.to_string() bind:value=carrier/></label>
            {is_test.then(|| view! { <p class=format!("{TEST_AREA} {TEST_TITLE} w-full")>{t!(i18n, parcels.test_number)}</p> })}
            <Show when=move || names.with(|names| !names.is_empty())>
                <div class="flex w-full flex-wrap items-center gap-2">{t!(i18n, parcels.suggestions)} {move || names.get().into_iter().map(suggestion).collect_view()}</div>
            </Show>
            <small class="w-full">{t!(i18n, parcels.tracking_hint)}</small>
            <button class=BUTTON disabled=move || work.action.pending.get()>{t!(i18n, parcels.save_tracking)}</button>
        </form>
    }
}

/// Ends the order. The customer gets everything back.
#[component]
fn Unavailable(request_id: Uuid, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let give_up = move |_| {
        let question = td_string!(i18n.get_locale_untracked(), shopper.confirm_unavailable);
        if window().confirm_with_message(question).unwrap_or(false) {
            let call = async move { client::post_empty(&abs_order_unavailability(work.organisation_id, request_id), &()).await };
            work.action.run(call, move |()| work.reload());
        }
    };
    view! { <button type="button" class="underline" disabled=move || work.action.pending.get() on:click=give_up>{t!(i18n, shopper.unavailable)}</button> }
}

#[component]
fn ConfirmForm(request_id: Uuid, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let price = RwSignal::new(String::new());
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let found = euros(&price.get_untracked())
            .map(|price| ItemPrice { price })
            .filter(ItemPrice::is_valid)
            .ok_or(ErrorCode::InvalidValue);
        let call = async move { client::post_empty(&abs_order_confirmation(work.organisation_id, request_id), &found?).await };
        work.action.run(call, move |()| work.reload());
    };
    view! {
        <form class="flex flex-wrap items-end gap-4" on:submit=submit>
            <label class=LABEL>{t!(i18n, shopper.found_price)} <input class=INPUT required inputmode="decimal" bind:value=price/></label>
            <button class=BUTTON disabled=move || work.action.pending.get()>{t!(i18n, shopper.confirm_order)}</button>
            <Unavailable request_id work/>
        </form>
    }
}

#[component]
fn PurchaseForm(request_id: Uuid, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let reference = RwSignal::new(String::new());
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let order = Purchase {
            store_reference: reference.get_untracked(),
        };
        let call = async move { client::post_empty(&abs_order_purchase(work.organisation_id, request_id), &order).await };
        work.action.run(call, move |()| work.reload());
    };
    view! {
        <form class="flex flex-wrap items-end gap-4" on:submit=submit>
            <label class=LABEL>{t!(i18n, shopper.store_reference)} <input class=INPUT required maxlength="100" bind:value=reference/></label>
            <button class=BUTTON disabled=move || work.action.pending.get()>{t!(i18n, shopper.buy)}</button>
            <Unavailable request_id work/>
        </form>
    }
}
