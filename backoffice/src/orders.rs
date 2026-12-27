//! What a shopper has to buy, once customers have paid.

use crate::i18n::{t, td_string, use_i18n};
use crate::organisations::organisation_page;
use crate::session::error_text;
use crate::shopper::euros;
use common::client;
use common::format::{duration, money};
use common::model::enums::{PayoutStatus, RequestStatus, ShopperStatus};
use common::model::error::ErrorCode;
use common::model::order::{Advance, ItemPrice, Order, Purchase};
use common::model::places::EURO;
use common::routes::{abs_order_confirmation, abs_order_purchase, abs_order_unavailability, abs_orders, page_shopping};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos_router::components::A;
use ui::action::Action;
use ui::style::{BUTTON, INPUT, LINK};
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
            {match status {
                RequestStatus::Paid => view! { <ConfirmForm request_id work/> }.into_any(),
                RequestStatus::Confirmed => view! { <PurchaseForm request_id work/> }.into_any(),
                _ => ().into_any(),
            }}
        </li>
    }
}

#[component]
fn AdvanceLine(advance: Advance, status: RequestStatus) -> impl IntoView {
    let i18n = use_i18n();
    let amount = money(advance.euros, EURO);
    match (advance.status, status) {
        (PayoutStatus::Due, _) => view! { <p>{t!(i18n, shopper.advance_due)} " " {amount} ". " {t!(i18n, shopper.advance_hint)}</p> }.into_any(),
        (PayoutStatus::Sent, RequestStatus::Refunded) => view! { <p class="font-bold">{t!(i18n, shopper.advance_owed)} " " {amount}</p> }.into_any(),
        (PayoutStatus::Sent, _) => view! { <p>{t!(i18n, shopper.advance_sent)} " " {amount}</p> }.into_any(),
        (PayoutStatus::Cancelled, _) => ().into_any(),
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
