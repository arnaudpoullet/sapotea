//! What a customer asks for, and the offers they get.

use crate::auth::{BUTTON, Field, Form, FormState, LINK, LoginLink, User, error_text};
use crate::i18n::{Locale, td_string};
use crate::paths::{Page, QUERY_FROM};
use common::client;
use common::format::{duration, money};
use common::model::auth::AuthUser;
use common::model::enums::{DeliveryMode, DifferenceStatus, InboundStatus, ParcelStatus, PaymentStatus, RequestStatus, ShippingStatus, TransportMode};
use common::model::error::ErrorCode;
use common::model::offer::{OfferOption, ReceivedOffer};
use common::model::parcel::{CustomerParcel, OwnDifference};
use common::model::payment::{Checkout, Declaration, OwnPayment, PaymentStarted, StartDifference, StartPayment};
use common::model::phone::Phone;
use common::model::request::{Address, Destination, DestinationOption, NewRequest, Position, Request, RequestHistory};
use common::model::store::Store;
use common::routes::{
    ABS_REQUESTS, ABS_STORES, abs_destinations, abs_difference_payments, abs_payment_declaration, abs_request, abs_request_cancellation, abs_request_offers, abs_request_payments,
    abs_request_resubmission, page_request,
};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::web_sys::js_sys::Date;
use leptos_meta::Title;
use leptos_router::components::A;
use leptos_router::hooks::{use_navigate, use_params_map, use_query_map};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use uuid::Uuid;

const INPUT: &str = "rounded border border-ink/30 bg-white p-2";
const LABEL: &str = "flex flex-col gap-1";
const CARD: &str = "flex flex-col gap-2 rounded border border-ink/30 p-4";
const MS_PER_SECOND: f64 = 1000.0;

/// Only in the browser.
fn now() -> i64 {
    (Date::now() / MS_PER_SECOND) as i64
}

fn left(locale: Locale, until: i64) -> String {
    duration(until - now(), td_string!(locale, requests.day))
}

fn status_name(locale: Locale, status: RequestStatus) -> &'static str {
    match status {
        RequestStatus::Open => td_string!(locale, requests.open),
        RequestStatus::Expired => td_string!(locale, requests.expired),
        RequestStatus::Cancelled => td_string!(locale, requests.cancelled),
        RequestStatus::Paid => td_string!(locale, requests.paid),
        RequestStatus::Confirmed => td_string!(locale, requests.confirmed),
        RequestStatus::Ordered => td_string!(locale, requests.ordered),
        RequestStatus::Refunded => td_string!(locale, requests.refunded),
        RequestStatus::Closed => td_string!(locale, requests.closed),
    }
}

/// Shows a page to signed-in users, and a link to the login form to the others.
fn for_user<V: IntoView + 'static>(page: impl Fn(AuthUser) -> V + Send + Sync + 'static) -> impl IntoView {
    let user = expect_context::<User>();
    move || match user.get() {
        Some(user) => page(user).into_any(),
        None => view! { <LoginLink/> }.into_any(),
    }
}

#[component]
fn Problem(state: FormState) -> impl IntoView {
    let locale = expect_context::<Locale>();
    view! { <p role="alert">{move || state.error.get().map(|code| error_text(locale, code))}</p> }
}

#[component]
pub fn Requests() -> impl IntoView {
    for_user(|_| view! { <RequestList/> })
}

#[component]
fn RequestList() -> impl IntoView {
    let locale = expect_context::<Locale>();
    let state = FormState::new();
    let list = RwSignal::new(None::<Vec<Request>>);
    Effect::new(move |_| state.run(client::get(ABS_REQUESTS), move |loaded| list.set(Some(loaded))));
    let row = move |request: Request| {
        let time = (request.status == RequestStatus::Open).then(|| format!(" - {} {}", td_string!(locale, requests.time_left), left(locale, request.open_until)));
        view! {
            <li class=CARD>
                <A href=page_request(locale.into(), request.id) attr:class=LINK>{request.details.product}</A>
                <span>{request.store} " - " {status_name(locale, request.status)} {time}</span>
            </li>
        }
    };
    view! {
        <Title text=td_string!(locale, requests.title)/>
        <div class="mx-auto flex max-w-2xl flex-col gap-4">
            <h1 class="text-3xl">{td_string!(locale, requests.title)}</h1>
            <a class=format!("{BUTTON} self-start") href=Page::NewRequest.path(locale)>{td_string!(locale, requests.new_request)}</a>
            <Problem state/>
            {move || list.get().map(|list| match list.is_empty() {
                true => view! { <p>{td_string!(locale, requests.none)}</p> }.into_any(),
                false => view! { <ul class="flex flex-col gap-4">{list.into_iter().map(row).collect_view()}</ul> }.into_any(),
            })}
        </div>
    }
}

/// What the form for a new request starts from. Stores that deliver nowhere are left out.
#[derive(Clone)]
struct Start {
    stores: Vec<Store>,
    /// By the country of the store.
    destinations: BTreeMap<String, Vec<DestinationOption>>,
    /// The customer's last home address.
    address: Option<Address>,
    /// The request to start from, when it could not be sent again as it was.
    model: Option<NewRequest>,
}

impl Start {
    fn sells(&self, model: &NewRequest) -> bool {
        self.stores.iter().any(|store| store.id == model.store_id && store.sells(&model.url))
    }

    /// Where the request to start from went, if its store still delivers there.
    fn place(&self) -> Option<&DestinationOption> {
        let model = self.model.as_ref()?;
        let store = self.stores.iter().find(|store| store.id == model.store_id)?;
        self.destinations.get(&store.country)?.iter().find(|option| option.serves(&model.destination))
    }
}

async fn load_start(from: Option<Uuid>) -> Result<Start, ErrorCode> {
    let stores: Vec<Store> = client::get(ABS_STORES).await?;
    let earlier: Vec<Request> = client::get(ABS_REQUESTS).await?;
    let model = earlier.iter().find(|request| Some(request.id) == from).map(|request| request.details.clone());
    // The one of the request to start from, or else the latest.
    let address = model.iter().chain(earlier.iter().map(|request| &request.details)).find_map(|details| match &details.destination {
        Destination::Home(address) => Some(address.clone()),
        Destination::PickupPoint(_) => None,
    });
    let mut destinations = BTreeMap::new();
    for store in stores.iter().filter(|store| store.active) {
        if !destinations.contains_key(&store.country) {
            destinations.insert(store.country.clone(), client::get(&abs_destinations(&store.country)).await?);
        }
    }
    destinations.retain(|_, options: &mut Vec<DestinationOption>| !options.is_empty());
    Ok(Start {
        stores: stores.into_iter().filter(|store| store.active && destinations.contains_key(&store.country)).collect(),
        destinations,
        address,
        model,
    })
}

#[component]
pub fn NewRequestPage() -> impl IntoView {
    let locale = expect_context::<Locale>();
    let state = FormState::new();
    let start = RwSignal::new(None::<Start>);
    let from = use_query_map().with_untracked(|query| query.get(QUERY_FROM)).and_then(|id| id.parse().ok());
    Effect::new(move |_| state.run(load_start(from), move |loaded| start.set(Some(loaded))));
    for_user(move |user| {
        let user = StoredValue::new(user);
        view! {
            <Title text=td_string!(locale, requests.new_request)/>
            {move || match start.get() {
                None => view! { <Problem state/> }.into_any(),
                Some(start) if start.stores.is_empty() => view! { <p>{td_string!(locale, requests.not_available)}</p> }.into_any(),
                Some(_) if user.with_value(|user| user.phone.is_none()) => view! {
                    <p class="mb-4">{td_string!(locale, auth.phone_missing)}</p>
                    <a class=BUTTON href=Page::Account.path(locale)>{td_string!(locale, auth.account_title)}</a>
                }.into_any(),
                Some(start) => view! { <RequestForm start user=user.get_value()/> }.into_any(),
            }}
        }
    })
}

/// Chooses by id. The list never changes while the form is open.
#[component]
fn IdSelect(label: &'static str, value: RwSignal<Option<Uuid>>, options: Vec<(Uuid, String)>) -> impl IntoView {
    let chosen = value.get_untracked();
    let options = options.into_iter().map(|(id, name)| view! { <option value=id.to_string() selected=chosen == Some(id)>{name}</option> });
    view! {
        <label class=LABEL>{label}
            <select class=INPUT required on:change:target=move |event| value.set(event.target().value().parse().ok())>{options.collect_view()}</select>
        </label>
    }
}

#[component]
fn RequestForm(start: Start, user: AuthUser) -> impl IntoView {
    let locale = expect_context::<Locale>();
    // Says why the earlier request could not be sent again.
    let problem = start.model.as_ref().and_then(|model| match (start.sells(model), start.place()) {
        (false, _) => Some(td_string!(locale, requests.store_gone)),
        (true, None) => Some(td_string!(locale, requests.place_gone)),
        (true, Some(_)) => None,
    });
    let earlier_city = start.place().map(|option| option.city.id);
    let Start { stores, destinations, address, model } = start;
    let model = model.as_ref();
    let text = |value: Option<&str>| RwSignal::new(value.unwrap_or_default().to_owned());
    let kept_store = stores.iter().find(|store| model.is_some_and(|model| model.store_id == store.id));
    let store = RwSignal::new(kept_store.or(stores.first()).map(|store| store.id));
    let (product, url) = (text(model.map(|model| model.product.as_str())), text(model.map(|model| model.url.as_str())));
    let (variant, quantity) = (text(model.map(|model| model.variant.as_str())), RwSignal::new(model.map_or(1, |model| model.quantity).to_string()));
    let origins: BTreeMap<Uuid, String> = stores.iter().map(|store| (store.id, store.country.clone())).collect();
    let options = Memo::new(move |_| {
        let origin = store.get().and_then(|id| origins.get(&id));
        origin.and_then(|origin| destinations.get(origin)).cloned().unwrap_or_default()
    });
    // Another store may deliver to other cities.
    let served = move |id: Option<Uuid>| {
        options.with(|options| {
            options
                .iter()
                .map(|option| option.city.id)
                .find(|city| Some(*city) == id)
                .or(options.first().map(|option| option.city.id))
        })
    };
    let city = RwSignal::new(untrack(|| served(earlier_city.or(address.as_ref().map(|address| address.city_id)))));
    Effect::new(move |_| {
        let kept = served(city.get_untracked());
        if kept != city.get_untracked() {
            city.set(kept);
        }
    });
    let district = text(address.as_ref().map(|address| address.district.as_str()));
    let description = text(address.as_ref().map(|address| address.description.as_str()));
    let landmarks = text(address.as_ref().map(|address| address.landmarks.as_str()));
    let position = RwSignal::new(address.as_ref().and_then(|address| address.position));
    let phone = text(address.as_ref().map(|address| &address.phone).or(user.phone.as_ref()).map(Phone::as_str));
    let cities = move || {
        let names = options.with(|options| options.iter().map(|option| (option.city.id, option.city.name.clone())).collect::<Vec<_>>());
        view! { <IdSelect label=td_string!(locale, requests.city) value=city options=names/> }
    };
    let option = Memo::new(move |_| options.with(|options| options.iter().find(|option| Some(option.city.id) == city.get()).cloned()));
    let earlier_point = model.and_then(|model| match model.destination {
        Destination::PickupPoint(id) => Some(id),
        Destination::Home(_) => None,
    });
    let wanted_mode = RwSignal::new(if earlier_point.is_some() { DeliveryMode::PickupPoint } else { DeliveryMode::Home });
    // A city may offer only one of the two.
    let mode = Memo::new(move |_| {
        option.with(|option| match option {
            Some(option) if !option.home => DeliveryMode::PickupPoint,
            Some(option) if option.pickup_points.is_empty() => DeliveryMode::Home,
            _ => wanted_mode.get(),
        })
    });
    let point = RwSignal::new(None::<Uuid>);
    Effect::new(move |_| {
        let points = option.with(|option| option.iter().flat_map(|option| &option.pickup_points).map(|point| point.id).collect::<Vec<_>>());
        point.set(earlier_point.filter(|earlier| points.contains(earlier)).or(points.first().copied()));
    });
    let state = FormState::new();
    let navigate = use_navigate();
    let read = move || -> Result<NewRequest, ErrorCode> {
        let destination = match mode.get_untracked() {
            DeliveryMode::PickupPoint => Destination::PickupPoint(point.get_untracked().ok_or(ErrorCode::InvalidValue)?),
            DeliveryMode::Home => Destination::Home(Address {
                city_id: city.get_untracked().ok_or(ErrorCode::InvalidValue)?,
                district: district.get_untracked(),
                description: description.get_untracked(),
                landmarks: landmarks.get_untracked(),
                position: position.get_untracked(),
                phone: Phone::parse(&phone.get_untracked()).ok_or(ErrorCode::InvalidPhone)?,
            }),
        };
        let request = NewRequest {
            store_id: store.get_untracked().ok_or(ErrorCode::InvalidValue)?,
            url: url.get_untracked().trim().to_owned(),
            product: product.get_untracked(),
            variant: variant.get_untracked(),
            quantity: quantity.get_untracked().trim().parse().map_err(|_| ErrorCode::InvalidValue)?,
            destination,
        };
        if request.is_valid() { Ok(request) } else { Err(ErrorCode::InvalidValue) }
    };
    let shops = StoredValue::new(stores.clone());
    let on_submit = move |()| {
        let navigate = navigate.clone();
        let request = read();
        let is_ours = request
            .as_ref()
            .is_ok_and(|request| shops.with_value(|shops| shops.iter().any(|shop| shop.id == request.store_id && shop.sells(&request.url))));
        if request.is_ok() && !is_ours {
            state.error.set(Some(ErrorCode::InvalidUrl));
            return;
        }
        let call = async move { client::post::<Uuid>(ABS_REQUESTS, &request?).await };
        state.run(call, move |id| navigate(&page_request(locale.into(), id), Default::default()));
    };
    let mode_choice = move |choice: DeliveryMode, label: &'static str| {
        view! { <label><input type="radio" name="mode" prop:checked=move || mode.get() == choice on:change=move |_| wanted_mode.set(choice)/> " " {label}</label> }
    };
    let both = move || option.with(|option| option.as_ref().is_some_and(|option| option.home && !option.pickup_points.is_empty()));
    let home_fields = move || {
        view! {
            <Field label=td_string!(locale, requests.district).to_owned() kind="text" autocomplete="address-level3" value=district/>
            <label class=LABEL>{td_string!(locale, requests.description)} <textarea class=INPUT required rows="2" bind:value=description></textarea></label>
            <label class=LABEL>{td_string!(locale, requests.landmarks)} <textarea class=INPUT rows="2" bind:value=landmarks></textarea></label>
            <Locate position/>
            <Field label=td_string!(locale, requests.phone).to_owned() hint=td_string!(locale, auth.phone_hint).to_owned() kind="tel" autocomplete="tel" value=phone/>
        }
    };
    let point_fields = move || {
        let points = option.with(|option| option.as_ref().map(|option| option.pickup_points.clone())).unwrap_or_default();
        let names = points.into_iter().map(|point| (point.id, format!("{} - {}", point.name, point.address))).collect::<Vec<_>>();
        view! { <IdSelect label=td_string!(locale, requests.pickup_point) value=point options=names/> }
    };
    view! {
        <Form title=td_string!(locale, requests.new_request).to_owned() submit=td_string!(locale, requests.send).to_owned() state on_submit>
            {problem.map(|problem| view! { <p role="alert">{problem}</p> })}
            <Show when=move || state.error.get() == Some(ErrorCode::PhoneRequired)>
                <a class=LINK href=Page::Account.path(locale)>{td_string!(locale, auth.account_title)}</a>
            </Show>
            <IdSelect label=td_string!(locale, requests.store) value=store options=stores.into_iter().map(|store| (store.id, format!("{} ({})", store.name, store.country))).collect()/>
            <Field label=td_string!(locale, requests.product).to_owned() kind="text" autocomplete="off" value=product/>
            <Field label=td_string!(locale, requests.link).to_owned() hint=td_string!(locale, requests.link_hint).to_owned() kind="url" autocomplete="off" value=url/>
            <label class=LABEL>{td_string!(locale, requests.variant)} <textarea class=INPUT rows="2" bind:value=variant></textarea></label>
            <label class=LABEL>{td_string!(locale, requests.quantity)} <input class=INPUT type="number" min="1" max="99" required bind:value=quantity/></label>
            {cities}
            <Show when=both>
                <fieldset class="flex flex-wrap gap-4">
                    {mode_choice(DeliveryMode::Home, td_string!(locale, requests.home))}
                    {mode_choice(DeliveryMode::PickupPoint, td_string!(locale, requests.pickup_point))}
                </fieldset>
            </Show>
            {move || match mode.get() {
                DeliveryMode::Home => home_fields().into_any(),
                DeliveryMode::PickupPoint => point_fields().into_any(),
            }}
        </Form>
    }
}

/// Fills in the position from the device, if the customer agrees.
#[component]
fn Locate(position: RwSignal<Option<Position>>) -> impl IntoView {
    let locale = expect_context::<Locale>();
    let failed = RwSignal::new(false);
    let locate = move |_| {
        failed.set(false);
        crate::locate::locate(move |found| match found {
            Some(found) => drop(position.try_set(Some(found))),
            None => drop(failed.try_set(true)),
        });
    };
    view! {
        <div class="flex flex-wrap items-center gap-4">
            <button type="button" class=LINK on:click=locate>{td_string!(locale, requests.locate)}</button>
            <Show when=move || position.get().is_some()>
                <span role="status">"✓ " {td_string!(locale, requests.located)}</span>
                <button type="button" on:click=move |_| position.set(None)>{td_string!(locale, requests.forget_position)}</button>
            </Show>
            <Show when=move || failed.get()><span role="alert">{td_string!(locale, requests.not_located)}</span></Show>
        </div>
    }
}

#[component]
pub fn RequestPage() -> impl IntoView {
    let parameters = use_params_map();
    let id = Memo::new(move |_| parameters.with(|parameters| parameters.get("id")).and_then(|id| id.parse::<Uuid>().ok()));
    for_user(move |user| {
        let phone = user.phone.map(|phone| phone.as_str().to_owned()).unwrap_or_default();
        move || match id.get() {
            Some(id) => view! { <RequestDetail id phone=phone.clone()/> }.into_any(),
            None => view! { <crate::NotFound/> }.into_any(),
        }
    })
}

async fn load_request(id: Uuid) -> Result<(RequestHistory, Vec<ReceivedOffer>), ErrorCode> {
    Ok((client::get(&abs_request(id)).await?, client::get(&abs_request_offers(id)).await?))
}

#[component]
fn RequestDetail(id: Uuid, phone: String) -> impl IntoView {
    let locale = expect_context::<Locale>();
    let state = FormState::new();
    let loaded = RwSignal::new(None::<(RequestHistory, Vec<ReceivedOffer>)>);
    let started = RwSignal::new(None::<PaymentStarted>);
    let payer_phone = RwSignal::new(phone);
    let refresh = move || {
        state.run(load_request(id), move |fresh| {
            started.set(None);
            loaded.set(Some(fresh));
        });
    };
    Effect::new(move |_| refresh());
    let navigate = use_navigate();
    let cancel = move |_| {
        // They may have sent the money already.
        let last = loaded.with_untracked(|loaded| loaded.as_ref().and_then(|(history, _)| history.payment.as_ref().map(|payment| payment.status)));
        let question = match last {
            Some(PaymentStatus::Declared) => td_string!(locale, requests.confirm_cancel_checking),
            None if started.with_untracked(Option::is_none) => td_string!(locale, requests.confirm_cancel),
            _ => td_string!(locale, requests.confirm_cancel_paid),
        };
        if window().confirm_with_message(question).unwrap_or(false) {
            state.run(async move { client::post_empty(&abs_request_cancellation(id), &()).await }, move |()| refresh());
        }
    };
    let again = Callback::new(move |()| {
        let navigate = navigate.clone();
        let call = async move {
            match client::post::<Uuid>(&abs_request_resubmission(id), &()).await {
                Ok(id) => Ok(page_request(locale.into(), id)),
                // The store or the place is gone: the form says which, and lets them choose another.
                Err(ErrorCode::InvalidValue | ErrorCode::InvalidUrl) => Ok(Page::new_request_from(id, locale)),
                Err(code) => Err(code),
            }
        };
        state.run(call, move |path| navigate(&path, Default::default()));
    });
    let proceed = move |payment: PaymentStarted| match &payment.checkout {
        Checkout::Redirect(url) => drop(window().location().set_href(url)),
        Checkout::Transfer(_) => started.set(Some(payment)),
    };
    let pay = Callback::new(move |option_id: Uuid| {
        let call = async move { client::post::<PaymentStarted>(&abs_request_payments(id), &StartPayment { option_id, locale: locale.into() }).await };
        state.run(call, proceed);
    });
    let pay_difference = Callback::new(move |()| {
        let call = async move { client::post::<PaymentStarted>(&abs_difference_payments(id), &StartDifference { locale: locale.into() }).await };
        state.run(call, proceed);
    });
    let declare = Callback::new(move |payment_id: Uuid| match Phone::parse(&payer_phone.get_untracked()) {
        None => state.error.set(Some(ErrorCode::InvalidPhone)),
        Some(payer_phone) => state.run(
            async move { client::post_empty(&abs_payment_declaration(id, payment_id), &Declaration { payer_phone }).await },
            move |()| refresh(),
        ),
    });
    let content = move || {
        let (
            RequestHistory {
                request, payment, parcel, difference, ..
            },
            offers,
        ) = loaded.get()?;
        let details = request.details;
        let status = request.status;
        let checking = payment.as_ref().is_some_and(|payment| payment.status == PaymentStatus::Declared);
        let place = request.pickup_point.unwrap_or_else(|| match &details.destination {
            Destination::Home(address) => address.district.clone(),
            Destination::PickupPoint(_) => String::new(),
        });
        let text = payment_text(locale, status, payment.as_ref()).map(|text| view! { <p role="status">{text}</p> });
        let already_paid = payment
            .filter(|payment| payment.declarable)
            .map(|payment| view! { <Show when=move || started.with(Option::is_none)><AlreadyPaid id=payment.id payer_phone state declare/></Show> }.into_any());
        Some(view! {
            <Title text=details.product.clone()/>
            <h1 class="text-3xl">{details.product}</h1>
            <p>
                <strong>{status_name(locale, status)}</strong>
                {(status == RequestStatus::Open).then(|| format!(" - {} {}", td_string!(locale, requests.time_left), left(locale, request.open_until)))}
            </p>
            <p>
                {request.store} " - " {td_string!(locale, requests.quantity)} " " {details.quantity} " - "
                <a class=LINK href=details.url target="_blank" rel="noopener noreferrer external">{td_string!(locale, requests.see_product)}</a>
            </p>
            {(!details.variant.is_empty()).then(|| view! { <p>{details.variant}</p> })}
            <p>{request.city} ", " {place}</p>
            {text}
            {already_paid}
            {match status {
                RequestStatus::Open if checking => view! { <Chosen offers/> }.into_any(),
                RequestStatus::Open => {
                    let reference = request.reference.clone();
                    let choose = move || match started.get() {
                        Some(payment) => view! { <Transfer payment reference=reference.clone() payer_phone state declare back=Callback::new(move |()| started.set(None))/> }.into_any(),
                        None => view! { <Offers offers=offers.clone() state pay/> }.into_any(),
                    };
                    choose.into_any()
                }
                RequestStatus::Paid | RequestStatus::Confirmed | RequestStatus::Ordered | RequestStatus::Closed => view! {
                    <Progress parcel/>
                    {difference.map(|owed| view! { <ExtraCost owed reference=request.reference.clone() started payer_phone state pay=pay_difference declare/> })}
                    <Chosen offers/>
                }.into_any(),
                RequestStatus::Expired | RequestStatus::Refunded if request.resubmitted_as.is_some() => view! {
                    <p><a class=LINK href=request.resubmitted_as.map(|id| page_request(locale.into(), id))>{td_string!(locale, requests.resubmitted)}</a></p>
                }.into_any(),
                RequestStatus::Expired | RequestStatus::Refunded => view! { <button class=format!("{BUTTON} self-start") on:click=move |_| again.run(())>{td_string!(locale, requests.again)}</button> }.into_any(),
                RequestStatus::Cancelled => ().into_any(),
            }}
            {(status == RequestStatus::Open)
                .then(|| view! { <button class="self-start underline" on:click=cancel>{td_string!(locale, requests.cancel)}</button> })}
        })
    };
    view! {
        <div class="mx-auto flex max-w-2xl flex-col gap-4">
            <a class=LINK href=Page::Requests.path(locale)>{td_string!(locale, requests.title)}</a>
            <Problem state/>
            {content}
        </div>
    }
}

fn transport(locale: Locale, mode: TransportMode) -> &'static str {
    match mode {
        TransportMode::Air => td_string!(locale, requests.air),
        TransportMode::Sea => td_string!(locale, requests.sea),
    }
}

/// Air or sea, the carrier, the price and the delay.
#[component]
fn OptionLine(option: OfferOption) -> impl IntoView {
    let locale = expect_context::<Locale>();
    view! {
        <span class="w-full sm:w-auto sm:grow">
            <strong>{transport(locale, option.mode)}</strong> " - " {option.carrier} {option.preferred.then(|| format!(" ({})", td_string!(locale, requests.preferred)))}
            <br/>
            {format!("{} - {} {}", option.lead_days_min, option.lead_days_max, td_string!(locale, requests.days))}
        </span>
        <strong class="grow text-xl sm:grow-0">{money(option.total, &option.currency)}</strong>
    }
}

#[component]
fn Offers(offers: Vec<ReceivedOffer>, state: FormState, pay: Callback<Uuid>) -> impl IntoView {
    let locale = expect_context::<Locale>();
    let chosen = RwSignal::new(None::<Uuid>);
    let choice = move |option: OfferOption| {
        let id = option.id;
        let is_chosen = move || chosen.get() == Some(id);
        view! {
            <li class="flex flex-wrap items-center gap-4 border-t border-ink/30 pt-2">
                <OptionLine option/>
                <Show when=is_chosen fallback=move || view! { <button class=BUTTON on:click=move |_| chosen.set(Some(id))>{td_string!(locale, requests.choose)}</button> }>
                    <span class="flex w-full flex-col gap-2">
                        {td_string!(locale, requests.confirm_hint)}
                        <span class="flex gap-4">
                            <button class=BUTTON disabled=move || state.pending.get() on:click=move |_| pay.run(id)>{td_string!(locale, requests.confirm)}</button>
                            <button on:click=move |_| chosen.set(None)>{td_string!(locale, requests.back)}</button>
                        </span>
                    </span>
                </Show>
            </li>
        }
    };
    let offer = move |offer: ReceivedOffer| {
        view! {
            <li class=CARD>
                <h3 class="font-bold">{offer.shopper}</h3>
                <p>{td_string!(locale, requests.offer_ends)} " " {left(locale, offer.expires_at)}</p>
                <ul class="flex flex-col gap-2">{offer.options.into_iter().map(choice).collect_view()}</ul>
            </li>
        }
    };
    view! {
        <h2 class="text-xl">{td_string!(locale, requests.offers)}</h2>
        {match offers.is_empty() {
            true => view! { <p>{td_string!(locale, requests.no_offer)}</p> }.into_any(),
            false => view! {
                <p>{td_string!(locale, requests.days_hint)}</p>
                <ul class="flex flex-col gap-4">{offers.into_iter().map(offer).collect_view()}</ul>
            }.into_any(),
        }}
    }
}

/// What became of the money, in the customer's words.
fn payment_text(locale: Locale, status: RequestStatus, payment: Option<&OwnPayment>) -> Option<&'static str> {
    let payment = payment?;
    let refund = if payment.refund_sent {
        td_string!(locale, requests.refund_sent)
    } else {
        td_string!(locale, requests.refund_due)
    };
    match (payment.status, status) {
        (PaymentStatus::Started, _) => None,
        (PaymentStatus::Declared, _) => Some(td_string!(locale, requests.checking)),
        (PaymentStatus::Rejected, _) => Some(td_string!(locale, requests.missing)),
        (PaymentStatus::Cancelled, _) if payment.declarable => None,
        (PaymentStatus::Cancelled, _) => Some(td_string!(locale, requests.lost)),
        (PaymentStatus::Accepted, RequestStatus::Refunded) | (PaymentStatus::Refunded, _) => Some(refund),
        // The parcel says more.
        (PaymentStatus::Accepted, RequestStatus::Ordered | RequestStatus::Closed) => None,
        (PaymentStatus::Accepted, _) => Some(td_string!(locale, requests.pay_hint)),
    }
}

/// The three steps to the customer, and what is happening in the current one.
#[component]
fn Progress(parcel: Option<CustomerParcel>) -> impl IntoView {
    let locale = expect_context::<Locale>();
    let shipping = parcel.as_ref().and_then(|parcel| parcel.shipping.clone());
    let current = match &shipping {
        Some(shipping) if shipping.status == ShippingStatus::Delivered => 3,
        Some(shipping) if shipping.status >= ShippingStatus::Arrived => 2,
        _ => usize::from(parcel.as_ref().is_some_and(|parcel| parcel.status == ParcelStatus::Received)),
    };
    let steps = [td_string!(locale, requests.preparation), td_string!(locale, requests.transport), td_string!(locale, requests.delivery)];
    let step = |(index, name): (usize, &'static str)| {
        let (bar, text) = match index.cmp(&current) {
            Ordering::Less => ("bg-brand", ""),
            Ordering::Equal => ("bg-brand", "font-bold"),
            Ordering::Greater => ("bg-ink/20", "opacity-70"),
        };
        view! {
            <li class=format!("flex flex-1 flex-col gap-1 {text}") aria-current=(index == current).then_some("step")>
                <span class=format!("h-2 rounded {bar}")></span>
                {name}
            </li>
        }
    };
    let details = parcel.map(|parcel| {
        let moved = parcel.shipping.as_ref().and_then(|shipping| match shipping.status {
            ShippingStatus::Packing => None,
            ShippingStatus::Shipped => Some(td_string!(locale, requests.shipped)),
            ShippingStatus::Arrived => Some(td_string!(locale, requests.arrived)),
            ShippingStatus::Delivering => Some(td_string!(locale, requests.delivering)),
            ShippingStatus::Ready => Some(td_string!(locale, requests.ready)),
            ShippingStatus::Delivered => Some(td_string!(locale, requests.delivered)),
        });
        let received = match (parcel.status, parcel.inbound) {
            (ParcelStatus::Created, _) => td_string!(locale, requests.parcel_created),
            (ParcelStatus::AwaitingReception, Some(InboundStatus::Moving)) => td_string!(locale, requests.parcel_moving),
            (ParcelStatus::AwaitingReception, _) => td_string!(locale, requests.parcel_sent),
            (ParcelStatus::DeliveredToWarehouse, _) => td_string!(locale, requests.parcel_arrived),
            (ParcelStatus::Received, _) => td_string!(locale, requests.parcel_received),
        };
        view! {
            <p role="status">{moved.unwrap_or(received)}</p>
            {parcel.shipping.and_then(|shipping| shipping.code).map(|code| view! { <Code code/> })}
            {parcel.has_problem.then(|| view! { <p role="status">{td_string!(locale, requests.parcel_problem)}</p> })}
            {parcel.tracking_url.map(|url| view! { <a class=format!("{LINK} self-start") href=url target="_blank" rel="noopener noreferrer external">{td_string!(locale, requests.track)}</a> })}
        }
    });
    view! {
        <ol class="flex gap-2">{steps.into_iter().enumerate().map(step).collect_view()}</ol>
        {details}
    }
}

/// What the customer gives against their parcel. Large, to be read out at the door.
#[component]
fn Code(code: String) -> impl IntoView {
    let locale = expect_context::<Locale>();
    view! {
        <section class=CARD>
            <h2>{td_string!(locale, requests.code)}</h2>
            <strong class="font-mono text-4xl tracking-widest">{code}</strong>
            <p>{td_string!(locale, requests.code_hint)}</p>
        </section>
    }
}

/// What a heavier parcel adds to the price, and how to pay it.
#[component]
fn ExtraCost(
    owed: OwnDifference,
    reference: String,
    started: RwSignal<Option<PaymentStarted>>,
    payer_phone: RwSignal<String>,
    state: FormState,
    pay: Callback<()>,
    declare: Callback<Uuid>,
) -> impl IntoView {
    let locale = expect_context::<Locale>();
    let OwnDifference { difference, payment } = owed;
    let amount = money(difference.amount, &difference.currency);
    if difference.status == DifferenceStatus::Paid {
        return view! { <p>{td_string!(locale, requests.extra_paid)} " " {amount}</p> }.into_any();
    }
    let status = payment.as_ref().map(|payment| payment.status);
    let is_over = difference.status == DifferenceStatus::Cancelled;
    let is_declarable = payment.as_ref().is_some_and(|payment| payment.declarable);
    let news = match status {
        // The customer said they paid it.
        Some(PaymentStatus::Cancelled) if is_over && !is_declarable => Some(td_string!(locale, requests.checking_old_extra)),
        Some(PaymentStatus::Declared) => Some(td_string!(locale, requests.checking_extra)),
        Some(PaymentStatus::Rejected) => Some(td_string!(locale, requests.missing)),
        Some(PaymentStatus::Refunded) => Some(td_string!(locale, requests.extra_refunded)),
        _ => None,
    };
    let is_checking = status == Some(PaymentStatus::Declared);
    let already_paid = payment.filter(|payment| payment.declarable).map(|payment| payment.id);
    if is_over {
        return view! {
            <section class=CARD>
                <p>{td_string!(locale, requests.extra_over)} " " {amount}</p>
                {news.map(|news| view! { <p role="status">{news}</p> })}
                {already_paid.map(|id| view! { <AlreadyPaid id payer_phone state declare/> })}
            </section>
        }
        .into_any();
    }
    let block = move || match started.get() {
        Some(payment) => view! { <Transfer payment reference=reference.clone() payer_phone state declare back=Callback::new(move |()| started.set(None))/> }.into_any(),
        None => view! {
            <button class=format!("{BUTTON} self-start") disabled=move || state.pending.get() on:click=move |_| pay.run(())>{td_string!(locale, requests.pay)}</button>
            {already_paid.map(|id| view! { <AlreadyPaid id payer_phone state declare/> })}
        }
        .into_any(),
    };
    view! {
        <section class=CARD>
            <h2 class="text-xl">{td_string!(locale, requests.extra)} " " {amount}</h2>
            <p>{td_string!(locale, requests.extra_hint)}</p>
            {news.map(|news| view! { <p role="status">{news}</p> })}
            {(!is_checking).then_some(block)}
        </section>
    }
    .into_any()
}

/// Where to send the money, and "I have paid".
#[component]
fn Transfer(payment: PaymentStarted, reference: String, payer_phone: RwSignal<String>, state: FormState, declare: Callback<Uuid>, back: Callback<()>) -> impl IntoView {
    let locale = expect_context::<Locale>();
    let id = payment.payment_id;
    let Checkout::Transfer(accounts) = payment.checkout else { return ().into_any() };
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        declare.run(id);
    };
    view! {
        <form method="post" class=CARD on:submit=submit>
            <h2 class="text-xl">{td_string!(locale, requests.pay)}</h2>
            <strong class="text-2xl">{money(payment.total, &payment.currency)}</strong>
            <p>{td_string!(locale, requests.transfer_hint)}</p>
            <ul>{accounts.into_iter().map(|account| view! { <li>{account.name} ": " <strong>{account.number.as_str().to_owned()}</strong></li> }).collect_view()}</ul>
            <p>{td_string!(locale, requests.reference)} " " <strong>{reference}</strong></p>
            <p>{td_string!(locale, requests.exact_hint)}</p>
            <Field label=td_string!(locale, requests.payer_phone).to_owned() kind="tel" autocomplete="tel" value=payer_phone/>
            <div class="flex gap-4">
                <button class=BUTTON disabled=move || state.pending.get()>{td_string!(locale, requests.i_paid)}</button>
                <button type="button" on:click=move |_| back.run(())>{td_string!(locale, requests.back)}</button>
            </div>
        </form>
    }
    .into_any()
}

/// "I have paid", for someone who left the page, or whose payment was not found. The offer may be gone.
#[component]
fn AlreadyPaid(id: Uuid, payer_phone: RwSignal<String>, state: FormState, declare: Callback<Uuid>) -> impl IntoView {
    let locale = expect_context::<Locale>();
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        declare.run(id);
    };
    view! {
        <details>
            <summary>{td_string!(locale, requests.already_paid)}</summary>
            <form method="post" class=CARD on:submit=submit>
                <p>{td_string!(locale, requests.already_paid_hint)}</p>
                <Field label=td_string!(locale, requests.payer_phone).to_owned() kind="tel" autocomplete="tel" value=payer_phone/>
                <button class=format!("{BUTTON} self-start") disabled=move || state.pending.get()>{td_string!(locale, requests.i_paid)}</button>
            </form>
        </details>
    }
}

/// The option that the customer paid, or says they did.
#[component]
fn Chosen(offers: Vec<ReceivedOffer>) -> impl IntoView {
    let option = offers
        .into_iter()
        .find_map(|offer| offer.options.into_iter().find(|option| Some(option.id) == offer.accepted_option_id));
    option.map(|option| view! { <div class="flex flex-wrap items-center gap-4 rounded border border-ink/30 p-4"><OptionLine option/></div> })
}
