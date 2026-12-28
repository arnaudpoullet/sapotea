use crate::parcels::ParcelSection;
use crate::session::error_text;
use common::client;
use common::format::{duration, money};
use common::model::enums::{DeliveryMode, DifferenceStatus, OfferStatus, ParcelStatus, PayoutStatus, RequestStatus, TransportMode};
use common::model::error::ErrorCode;
use common::model::money::parse;
use common::model::order::{AdminOrder, ItemPrice};
use common::model::places::EURO;
use common::model::request::{Address, AdminOffer, AdminRequest, AdminRequestDetail, Destination, FlagCount, RequestFlag};
use common::model::shopper::Suspension;
use common::routes::{ABS_REQUEST_FLAGS, ADMIN_MOUNT, abs_admin_request, abs_admin_requests, abs_order_price, abs_request_waiver, abs_suspension};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos_router::components::A;
use leptos_router::hooks::use_params_map;
use strum::IntoEnumIterator;
use ui::action::Action;
use ui::style::{BUTTON, INPUT, LINK};
use ui::time::now;
use uuid::Uuid;

const CARD: &str = "flex max-w-3xl flex-col gap-2 rounded border border-ink/30 p-4";

fn status_name(status: RequestStatus) -> &'static str {
    match status {
        RequestStatus::Open => "open",
        RequestStatus::Expired => "expired",
        RequestStatus::Cancelled => "cancelled",
        RequestStatus::Paid => "paid",
        RequestStatus::Confirmed => "available, not bought yet",
        RequestStatus::Ordered => "ordered",
        RequestStatus::Refunded => "refunded",
        RequestStatus::Closed => "delivered",
    }
}

fn flag_name(flag: RequestFlag) -> &'static str {
    match flag {
        RequestFlag::Problem => "Open problem",
        RequestFlag::Untracked => "Ordered without tracking",
        RequestFlag::DeliveryBlocked => "Delivery blocked",
        RequestFlag::SuspendedCustomer => "Suspended customer owes money",
    }
}

fn payout_name(status: PayoutStatus) -> &'static str {
    match status {
        PayoutStatus::Due => "to send",
        PayoutStatus::Sent => "sent",
        PayoutStatus::Cancelled => "cancelled",
    }
}

fn offer_status_name(status: OfferStatus) -> &'static str {
    match status {
        OfferStatus::Live => "live",
        OfferStatus::Reserved => "waiting for its payment to be checked",
        OfferStatus::Expired => "expired",
        OfferStatus::Withdrawn => "withdrawn",
        OfferStatus::Accepted => "accepted",
        OfferStatus::Closed => "not chosen",
        OfferStatus::Cancelled => "cancelled with the request",
    }
}

pub fn since(at: i64) -> String {
    duration(now() - at, "d")
}

#[component]
pub fn RequestsPage() -> impl IntoView {
    let action = Action::default();
    let status = RwSignal::new(None::<RequestStatus>);
    let flag = RwSignal::new(None::<RequestFlag>);
    let flags = RwSignal::new(None::<Vec<FlagCount>>);
    let page = RwSignal::new(0_i64);
    let list = RwSignal::new(None::<Vec<AdminRequest>>);
    Effect::new(move |_| {
        let path = abs_admin_requests(status.get(), flag.get(), page.get());
        action.load(async move { client::get(&path).await }, list);
    });
    Effect::new(move |_| action.load(client::get(ABS_REQUEST_FLAGS), flags));
    let statuses = RequestStatus::iter().map(|status| view! { <option value=status.as_ref().to_owned()>{status_name(status)}</option> });
    let choose = move |value: String| {
        page.set(0);
        status.set(value.parse().ok());
    };
    let flag_button = move |FlagCount { flag: name, count }: FlagCount| {
        let is_on = move || flag.get() == Some(name);
        let class = move || if is_on() { BUTTON } else { "rounded border border-ink/30 px-4 py-2" };
        let toggle = move |_| {
            page.set(0);
            flag.set((!is_on()).then_some(name));
        };
        view! { <button class=class aria-pressed=move || is_on().to_string() on:click=toggle>{flag_name(name)} " (" {count} ")"</button> }
    };
    let row = |request: AdminRequest| {
        view! {
            <li class=CARD>
                <A href=format!("{ADMIN_MOUNT}/requests/{}", request.id) attr:class=LINK>{request.reference} " - " {request.product}</A>
                <span>{status_name(request.status)} " for " {since(request.status_since)} " - " {request.live_offers} " live offers"</span>
                {request.flag.map(|flag| view! { <strong>{flag_name(flag)}</strong> })}
                <span>{request.customer} " - " {request.store} " to " {request.city}</span>
            </li>
        }
    };
    let is_empty = move || list.with(|list| list.as_ref().is_some_and(Vec::is_empty));
    view! {
        <h1 class="text-3xl">"Requests"</h1>
        <p role="alert">{move || action.error.get().map(error_text)}</p>
        <label class="my-4 flex items-center gap-4">"Status"
            <select class=INPUT on:change:target=move |event| choose(event.target().value())><option value="">"All"</option>{statuses.collect_view()}</select>
        </label>
        <div class="my-4 flex flex-wrap gap-4">{move || flags.get().unwrap_or_default().into_iter().map(flag_button).collect_view()}</div>
        <ul class="flex flex-col gap-4">{move || list.get().unwrap_or_default().into_iter().map(row).collect_view()}</ul>
        <Show when=is_empty><p>"No requests here."</p></Show>
        <div class="my-4 flex gap-4">
            <button class="underline disabled:opacity-50" disabled=move || page.get() == 0 on:click=move |_| page.update(|page| *page -= 1)>"Previous"</button>
            <button class="underline disabled:opacity-50" disabled=is_empty on:click=move |_| page.update(|page| *page += 1)>"Next"</button>
        </div>
    }
}

#[component]
pub fn RequestPage() -> impl IntoView {
    let parameters = use_params_map();
    let action = Action::default();
    let detail = RwSignal::new(None::<AdminRequestDetail>);
    let load = Callback::new(move |id: Uuid| action.load(async move { client::get(&abs_admin_request(id)).await }, detail));
    Effect::new(move |_| {
        let id = parameters.with(|parameters| parameters.get("request_id")).and_then(|id| id.parse::<Uuid>().ok());
        if let Some(id) = id {
            load.run(id);
        }
    });
    view! {
        <A href=format!("{ADMIN_MOUNT}/requests") attr:class=LINK>"All requests"</A>
        <p role="alert">{move || action.error.get().map(error_text)}</p>
        {move || detail.get().map(|detail| view! { <Detail detail action load/> })}
    }
}

/// Nobody can pay for the heavier parcel, so it waits until an admin decides.
#[component]
fn SuspendedDebt(request_id: Uuid, customer_id: Uuid, action: Action, load: Callback<Uuid>) -> impl IntoView {
    let done = move |()| load.run(request_id);
    let waive = move |_| {
        if window()
            .confirm_with_message("Sapotea pays the carrier for the extra weight, and the customer owes nothing. Continue?")
            .unwrap_or(false)
        {
            action.run(async move { client::post_empty(&abs_request_waiver(request_id), &()).await }, done);
        }
    };
    let restore = move |_| {
        if window().confirm_with_message("This person will be able to log in again, and to pay. Continue?").unwrap_or(false) {
            action.run(async move { client::put_empty(&abs_suspension(customer_id), &Suspension { suspended: false }).await }, done);
        }
    };
    view! {
        <section class="my-4 flex max-w-3xl flex-wrap gap-4 rounded border border-ink/30 p-4">
            <p class="w-full">"The parcel is heavier than announced. This customer is suspended, so they can't pay the extra, and the parcel waits."</p>
            <button class=BUTTON disabled=move || action.pending.get() on:click=waive>"Pay it from our commission"</button>
            <button class="underline" disabled=move || action.pending.get() on:click=restore>"Restore this account"</button>
        </section>
    }
}

#[component]
fn Detail(detail: AdminRequestDetail, action: Action, load: Callback<Uuid>) -> impl IntoView {
    let AdminRequestDetail {
        request,
        customer,
        customer_email,
        customer_phone,
        customer_id,
        customer_suspended,
        events,
        offers,
        accepted_option_id,
        order,
    } = detail;
    let request_id = request.id;
    let difference = order.as_ref().and_then(|order| order.parcel.as_ref()).and_then(|parcel| parcel.difference.as_ref());
    let owes = customer_suspended && difference.is_some_and(|difference| difference.status == DifferenceStatus::Due);
    let details = request.details;
    let mode = match details.destination.mode() {
        DeliveryMode::Home => "home delivery",
        DeliveryMode::PickupPoint => "pickup point",
    };
    let address = match &details.destination {
        Destination::Home(address) => Some(address.clone()),
        Destination::PickupPoint(_) => None,
    };
    let is_open = request.status == RequestStatus::Ordered;
    let place = match details.destination {
        Destination::Home(address) => {
            let position = address
                .position
                .map(|position| format!(" - {:.6}, {:.6}", f64::from(position.latitude_e6) / 1e6, f64::from(position.longitude_e6) / 1e6));
            format!(
                "{}, {} {} - {}{}",
                address.district,
                address.description,
                address.landmarks,
                address.phone.as_str(),
                position.unwrap_or_default()
            )
        }
        Destination::PickupPoint(_) => request.pickup_point.unwrap_or_default(),
    };
    view! {
        <h1 class="my-4 text-3xl">{request.reference} " - " {details.product}</h1>
        <p>{status_name(request.status)} " for " {since(request.status_since)}</p>
        <p>{request.store} " - " {details.quantity} " × " <a class=LINK href=details.url target="_blank" rel="noopener noreferrer external">"see the product"</a> " " {details.variant}</p>
        <p>{customer} " - " {customer_email} " - " {customer_phone.map(|phone| phone.as_str().to_owned())} {customer_suspended.then_some(" - suspended")}</p>
        {owes.then(|| view! { <SuspendedDebt request_id customer_id action load/> })}
        <p>{request.city} " - " {mode} " - " {place}</p>
        {order.map(|order| view! { <OrderSection request_id order address is_open action load/> })}
        <h2 class="mt-8 text-xl">"History"</h2>
        <ul>{events.into_iter().map(|event| view! { <li>{status_name(event.status)} " - " {since(event.at)} " ago"</li> }).collect_view()}</ul>
        <h2 class="my-4 text-xl">"Offers"</h2>
        <ul class="flex flex-col gap-4">{offers.into_iter().map(|offer| view! { <Offer offer accepted=accepted_option_id/> }).collect_view()}</ul>
    }
}

/// What the shopper did, and the check of the item's price that raises their advance.
#[component]
fn OrderSection(request_id: Uuid, order: AdminOrder, address: Option<Address>, is_open: bool, action: Action, load: Callback<Uuid>) -> impl IntoView {
    let price = RwSignal::new(String::new());
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let seen = parse(&price.get_untracked())
            .map(|price| ItemPrice { price })
            .filter(ItemPrice::is_valid)
            .ok_or(ErrorCode::InvalidValue);
        action.run(async move { client::post_empty(&abs_order_price(request_id), &seen?).await }, move |()| load.run(request_id));
    };
    let due = order.advance.as_ref().is_some_and(|advance| advance.status == PayoutStatus::Due);
    let left = order.deadline - now();
    // The advance and the balance no longer change.
    let is_received = order.parcel.as_ref().is_some_and(|parcel| parcel.status == ParcelStatus::Received);
    view! {
        <h2 class="mt-8 text-xl">"Order"</h2>
        {order.store_reference.is_none().then(|| view! { <p>{if left > 0 { format!("{} left to buy", duration(left, "d")) } else { "Out of time".into() }}</p> })}
        {order.store_reference.map(|reference| view! { <p>"Order number: " {reference}</p> })}
        {order.item_price.map(|price| view! { <p>"Item price found by the shopper: " {money(price, EURO)}</p> })}
        {order.verified_price.map(|price| view! { <p>"Item price that we checked: " {money(price, EURO)}</p> })}
        {order.advance.map(|advance| view! { <p>"Advance: " {money(advance.euros, EURO)} ", " {payout_name(advance.status)}</p> })}
        {order.balance.map(|balance| view! { <p>"Balance: " {money(balance.euros, EURO)} ", " {payout_name(balance.status)}</p> })}
        {(due && !is_received).then(|| view! {
            <form class="flex flex-wrap items-end gap-4" on:submit=submit>
                <label class="flex flex-col gap-1">"Price of one item in the shop, in euros" <input class=INPUT required inputmode="decimal" bind:value=price/></label>
                <button class=BUTTON disabled=move || action.pending.get()>"Check the price"</button>
            </form>
        })}
        {order.parcel.map(|parcel| view! { <ParcelSection request_id parcel address is_open action load/> })}
    }
}

#[component]
fn Offer(offer: AdminOffer, accepted: Option<Uuid>) -> impl IntoView {
    let options = offer.options.into_iter().map(|option| {
        let mode = match option.mode {
            TransportMode::Air => "air",
            TransportMode::Sea => "sea",
        };
        view! {
            <li>
                {option.carrier} " by " {mode} ": " {money(option.total_euros, EURO)} " = " {money(option.total, &option.currency)}
                {format!(", {} to {} days", option.lead_days_min, option.lead_days_max)} {(accepted == Some(option.id)).then_some(" - chosen")}
            </li>
        }
    });
    view! {
        <li class=CARD>
            <h3 class="font-bold">{offer.shopper} " (" {offer.made_by} ") - " {offer_status_name(offer.status)}</h3>
            <p>{money(offer.price, EURO)} ", item " {money(offer.item_price, EURO)} ", " {offer.weight_g} " g"</p>
            <ul>{options.collect_view()}</ul>
        </li>
    }
}
