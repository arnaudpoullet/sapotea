//! For shoppers: applying, finding requests, and making offers.

use crate::i18n::{Locale, t, td_string, use_i18n};
use crate::organisations::organisation_page;
use crate::session::error_text;
use crate::zones::mode_name;
use common::client;
use common::format::{duration, money};
use common::model::enums::{OfferStatus, ShopperStatus};
use common::model::error::ErrorCode;
use common::model::money::{is_valid_amount, parse};
use common::model::offer::{NewOffer, OwnOffer, payout};
use common::model::organisation::{BackofficeMe, Membership};
use common::model::places::{Country, EURO, Places};
use common::model::pricing::Catalogue;
use common::model::request::OpenRequest;
use common::model::settings::Settings;
use common::model::shopper::ShopperApplication;
use common::model::store::Store;
use common::routes::{
    ABS_CATALOGUE, ABS_PLACES, ABS_SHOPPER_APPLICATION, ABS_STORES, PAGE_ACCOUNT_EN, PAGE_ACCOUNT_FR, abs_own_offers, abs_shopper_offer, abs_shopper_offers, abs_shopper_requests, abs_shopper_terms,
    page_orders, page_shopping,
};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos_router::components::A;
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use ui::action::Action;
use ui::session::{Session, reload};
use ui::style::{BUTTON, INPUT, LINK};
use ui::time::now;
use uuid::Uuid;

const LABEL: &str = "flex flex-col gap-1";
const CARD: &str = "flex max-w-3xl flex-col gap-2 rounded border border-ink/30 p-4";
const GRAMS_PER_KG: i64 = 1000;
const EURO_DECIMALS: u32 = 2;

fn country_name(locale: Locale, country: &Country) -> String {
    match locale {
        Locale::fr => country.name_fr.clone(),
        Locale::en => country.name_en.clone(),
    }
}

fn status_name(locale: Locale, status: OfferStatus) -> &'static str {
    match status {
        OfferStatus::Live => td_string!(locale, shopper.live),
        OfferStatus::Reserved => td_string!(locale, shopper.reserved),
        OfferStatus::Expired => td_string!(locale, shopper.expired),
        OfferStatus::Withdrawn => td_string!(locale, shopper.withdrawn),
        OfferStatus::Accepted => td_string!(locale, shopper.accepted),
        OfferStatus::Closed => td_string!(locale, shopper.closed),
        OfferStatus::Cancelled => td_string!(locale, shopper.cancelled),
    }
}

/// An amount that someone typed. Larger ones would overflow the calculation.
pub fn euros(input: &str) -> Option<Decimal> {
    parse(input).filter(|amount| is_valid_amount(*amount, EURO_DECIMALS))
}

/// Whole grams, from kilograms that someone typed.
fn grams(input: &str) -> Option<i32> {
    let grams = parse(input)?.checked_mul(Decimal::from(GRAMS_PER_KG))?;
    if grams.is_integer() { grams.to_i32() } else { None }
}

/// The way into a shopper organisation's work, or why there is none.
#[component]
fn Standing(membership: Membership) -> impl IntoView {
    let i18n = use_i18n();
    let name = membership.organisation_name;
    match membership.shopper {
        Some(ShopperStatus::Approved) => view! { <p class="flex flex-wrap gap-4">
                <A href=page_shopping(membership.organisation_id) attr:class=LINK>{name} " - " {t!(i18n, shopper.title)}</A>
                <A href=page_orders(membership.organisation_id) attr:class=LINK>{t!(i18n, shopper.orders)}</A>
            </p>
        }
        .into_any(),
        Some(ShopperStatus::Pending) => view! { <p>{t!(i18n, shopper.pending)}</p> }.into_any(),
        Some(ShopperStatus::Suspended) => view! { <p>{t!(i18n, shopper.suspended)}</p> }.into_any(),
        Some(ShopperStatus::Rejected) | None => ().into_any(),
    }
}

/// On the home page: the user's shopper organisations, and the form to apply for their own.
#[component]
pub fn ShopperSection() -> impl IntoView {
    let i18n = use_i18n();
    let me: BackofficeMe = expect_context();
    let own = me.own_shopper().and_then(|membership| membership.shopper);
    let is_newcomer = me.memberships.is_empty();
    let phone = me.user.phone.clone();
    let account = move || match i18n.get_locale() {
        Locale::fr => PAGE_ACCOUNT_FR,
        Locale::en => PAGE_ACCOUNT_EN,
    };
    let form = move |hint| {
        let next = match phone {
            Some(_) => view! { <ApplicationForm/> }.into_any(),
            // Asked first, because leaving the form would lose what they typed.
            None => view! { <p>{t!(i18n, shopper.phone_required)} " " <a class=LINK rel="external" href=account>{t!(i18n, shopper.account)}</a></p> }.into_any(),
        };
        // Folded for people who came for something else.
        view! { <details open=is_newcomer || own == Some(ShopperStatus::Rejected)><summary>{hint}</summary> <div class="mt-4">{next}</div></details> }
    };
    let organisations = me.memberships.into_iter().filter(|membership| membership.shopper.is_some());
    view! {
        {organisations.map(|membership| view! { <Standing membership/> }).collect_view()}
        {match own {
            None => form(t!(i18n, shopper.apply_hint).into_any()).into_any(),
            Some(ShopperStatus::Rejected) => form(t!(i18n, shopper.rejected).into_any()).into_any(),
            Some(_) => ().into_any(),
        }}
    }
}

#[component]
fn ApplicationForm() -> impl IntoView {
    let i18n = use_i18n();
    let session = expect_context::<RwSignal<Session<BackofficeMe>>>();
    let action = Action::default();
    let places = RwSignal::new(None::<Places>);
    let country = RwSignal::new(String::new());
    let presentation = RwSignal::new(String::new());
    Effect::new(move |_| action.load(client::get(ABS_PLACES), places));
    let countries = move || {
        let origins = places.get().map(|places| places.countries).unwrap_or_default().into_iter().filter(|country| country.origin);
        origins
            .map(|country| view! { <option value=country.code.clone()>{country_name(i18n.get_locale(), &country)}</option> })
            .collect_view()
    };
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let application = ShopperApplication {
            country: country.get_untracked(),
            presentation: presentation.get_untracked(),
        };
        action.run(async move { client::post_empty(ABS_SHOPPER_APPLICATION, &application).await }, move |()| reload(session));
    };
    view! {
        <form class="flex max-w-xl flex-col gap-4" on:submit=submit>
            <h2 class="text-xl">{t!(i18n, shopper.apply)}</h2>
            <label class=LABEL>{t!(i18n, shopper.country)}
                <select class=INPUT required bind:value=country><option value="">"-"</option>{countries}</select>
            </label>
            <label class=LABEL>{t!(i18n, shopper.presentation)} <textarea class=INPUT required rows="4" bind:value=presentation></textarea></label>
            <p role="alert">{move || action.error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
            <button class=format!("{BUTTON} self-start") disabled=move || action.pending.get()>{t!(i18n, shopper.send)}</button>
        </form>
    }
}

/// Everything that the page about requests shows.
#[derive(Clone, Copy)]
struct Work {
    organisation_id: Uuid,
    action: Action,
    requests: RwSignal<Option<Vec<OpenRequest>>>,
    offers: RwSignal<Option<Vec<OwnOffer>>>,
    catalogue: RwSignal<Option<Catalogue>>,
    terms: RwSignal<Option<Settings>>,
    store: RwSignal<String>,
    country: RwSignal<String>,
    /// The request that the shopper is making an offer for.
    open: RwSignal<Option<Uuid>>,
}

impl Work {
    fn reload(self) {
        let path = abs_shopper_requests(
            self.organisation_id,
            self.store.get_untracked().parse().ok(),
            Some(self.country.get_untracked().as_str()).filter(|code| !code.is_empty()),
        );
        self.action.load(async move { client::get(&path).await }, self.requests);
        self.action.load(async move { client::get(&abs_own_offers(self.organisation_id)).await }, self.offers);
    }
}

#[component]
pub fn ShoppingPage() -> impl IntoView {
    organisation_page(|membership| match membership.shopper {
        Some(ShopperStatus::Approved) => view! { <WorkPage organisation_id=membership.organisation_id/> }.into_any(),
        Some(_) => view! { <Standing membership/> }.into_any(),
        None => view! { <crate::NotFound/> }.into_any(),
    })
}

#[component]
fn WorkPage(organisation_id: Uuid) -> impl IntoView {
    let i18n = use_i18n();
    let work = Work {
        organisation_id,
        action: Action::default(),
        requests: RwSignal::new(None),
        offers: RwSignal::new(None),
        catalogue: RwSignal::new(None),
        terms: RwSignal::new(None),
        store: RwSignal::new(String::new()),
        country: RwSignal::new(String::new()),
        open: RwSignal::new(None),
    };
    let stores = RwSignal::new(None::<Vec<Store>>);
    let places = RwSignal::new(None::<Places>);
    Effect::new(move |_| {
        work.action.load(client::get(ABS_CATALOGUE), work.catalogue);
        work.action.load(async move { client::get(&abs_shopper_terms(organisation_id)).await }, work.terms);
        work.action.load(client::get(ABS_STORES), stores);
        work.action.load(client::get(ABS_PLACES), places);
        work.reload();
    });
    let store_options = move || {
        stores
            .get()
            .unwrap_or_default()
            .into_iter()
            .map(|store| view! { <option value=store.id.to_string()>{store.name}</option> })
            .collect_view()
    };
    let country_options = move || {
        let origins = places.get().map(|places| places.countries).unwrap_or_default().into_iter().filter(|country| country.origin);
        origins
            .map(|country| view! { <option value=country.code.clone()>{country_name(i18n.get_locale(), &country)}</option> })
            .collect_view()
    };
    let choose = move |filter: RwSignal<String>, value: String| {
        filter.set(value);
        work.reload();
    };
    let requests = move || {
        work.requests.get().map(|list| match list.is_empty() {
            true => view! { <p>{t!(i18n, shopper.no_request)}</p> }.into_any(),
            false => view! { <ul class="flex flex-col gap-4">{list.into_iter().map(|request| view! { <RequestCard request work/> }).collect_view()}</ul> }.into_any(),
        })
    };
    let offers = move || {
        work.offers.get().map(|list| match list.is_empty() {
            true => view! { <p>{t!(i18n, shopper.no_offer)}</p> }.into_any(),
            false => view! { <ul class="flex flex-col gap-4">{list.into_iter().map(|offer| view! { <OfferRow offer work/> }).collect_view()}</ul> }.into_any(),
        })
    };
    view! {
        <p role="alert">{move || work.action.error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
        <p><A href=page_orders(organisation_id) attr:class=LINK>{t!(i18n, shopper.orders)}</A></p>
        <h2 class="mt-4 text-xl">{t!(i18n, shopper.requests)}</h2>
        <div class="my-4 flex flex-wrap gap-4">
            <label class=LABEL>{t!(i18n, shopper.store)}
                <select class=INPUT on:change:target=move |event| choose(work.store, event.target().value())><option value="">{t!(i18n, shopper.all)}</option>{store_options}</select>
            </label>
            <label class=LABEL>{t!(i18n, shopper.country)}
                <select class=INPUT on:change:target=move |event| choose(work.country, event.target().value())><option value="">{t!(i18n, shopper.all)}</option>{country_options}</select>
            </label>
        </div>
        {requests}
        <h2 class="mb-4 mt-8 text-xl">{t!(i18n, shopper.offers)}</h2>
        {offers}
    }
}

#[component]
fn RequestCard(request: OpenRequest, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let OpenRequest {
        id,
        quantity,
        offered,
        open_until,
        delivery_mode,
        ..
    } = request;
    let time_left = move || duration(open_until - now(), td_string!(i18n.get_locale(), shopper.day));
    let form = move || (work.open.get() == Some(id)).then(|| view! { <OfferForm request_id=id quantity work/> });
    view! {
        <li class=CARD>
            <h3 class="font-bold">{request.product} " × " {quantity}</h3>
            <p>{request.store} " (" {request.country} ") - " <a class=LINK href=request.url target="_blank" rel="noopener noreferrer external">{t!(i18n, shopper.see_product)}</a></p>
            {(!request.variant.is_empty()).then(|| view! { <p>{request.variant}</p> })}
            <p>{request.city} " - " {move || mode_name(i18n.get_locale(), delivery_mode)} " - " {t!(i18n, shopper.time_left)} " " {time_left}</p>
            {if offered {
                view! { <p>{t!(i18n, shopper.offered)}</p> }.into_any()
            } else {
                view! {
                    <Show when=move || work.open.get() != Some(id)>
                        <button class=format!("{BUTTON} self-start") on:click=move |_| work.open.set(Some(id))>{t!(i18n, shopper.make_offer)}</button>
                    </Show>
                    {form}
                }.into_any()
            }}
        </li>
    }
}

#[component]
fn OfferForm(request_id: Uuid, quantity: i32, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let text = || RwSignal::new(String::new());
    let (price, item_price, goods, size, weight) = (text(), text(), text(), text(), text());
    let goods_options = move || {
        let locale = i18n.get_locale();
        let goods = work.catalogue.get().map(|catalogue| catalogue.goods_types).unwrap_or_default().into_iter().filter(|goods| goods.active);
        let name = move |fr: String, en: String| if locale == Locale::fr { fr } else { en };
        goods
            .map(|goods| view! { <option value=goods.id.to_string()>{name(goods.name_fr, goods.name_en)}</option> })
            .collect_view()
    };
    let size_options = move || {
        let locale = i18n.get_locale();
        let sizes = work.catalogue.get().map(|catalogue| catalogue.package_sizes).unwrap_or_default().into_iter().filter(|size| size.active);
        let label = move |size: &common::model::pricing::PackageSize| {
            let name = if locale == Locale::fr { &size.name_fr } else { &size.name_en };
            let kg = Decimal::from(size.max_weight_g) / Decimal::from(GRAMS_PER_KG);
            let cm = |mm: i32| Decimal::from(mm) / Decimal::TEN;
            let up_to = td_string!(locale, shopper.up_to);
            format!("{name} - {} × {} × {} cm, {up_to} {} kg", cm(size.length_mm), cm(size.width_mm), cm(size.height_mm), kg.normalize())
        };
        sizes.map(|size| view! { <option value=size.id.to_string()>{label(&size)}</option> }).collect_view()
    };
    let preview = move || {
        let locale = i18n.get_locale();
        let terms = work.terms.get()?;
        let price = euros(&price.get()).filter(|price| *price > Decimal::ZERO)?;
        let items = item_price.with(|input| euros(input)).map(|item| item * Decimal::from(quantity));
        let line = |label: &'static str, item_total: Option<Decimal>| {
            let payout = payout(price, item_total, terms.rates());
            view! { <p>{label} " " {money(payout.advance, EURO)} " " {td_string!(locale, shopper.now)} ", " {money(payout.balance, EURO)} " " {td_string!(locale, shopper.later)}</p> }
        };
        let commission = payout(price, None, terms.rates()).commission;
        let loses = items.is_some_and(|items| items > price - commission);
        Some(view! {
            {items.map(|items| line(td_string!(locale, shopper.price_checked), Some(items)))}
            {line(td_string!(locale, shopper.price_unchecked), None)}
            <p>{td_string!(locale, shopper.commission)} " " {money(commission, EURO)}</p>
            {loses.then(|| view! { <p role="alert" class="font-bold">{td_string!(locale, shopper.loses)}</p> })}
        })
    };
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let read = || {
            let offer = NewOffer {
                price: parse(&price.get_untracked())?,
                item_price: parse(&item_price.get_untracked())?,
                goods_type_id: goods.get_untracked().parse().ok()?,
                package_size_id: size.get_untracked().parse().ok()?,
                weight_g: grams(&weight.get_untracked())?,
            };
            let sizes = work.catalogue.get_untracked()?.package_sizes;
            sizes.iter().any(|size| offer.is_valid(size)).then_some(offer)
        };
        let offer = read().ok_or(ErrorCode::InvalidValue);
        let offer = offer.and_then(|offer| if offer.covers(quantity) { Ok(offer) } else { Err(ErrorCode::OfferTooLow) });
        action_offer(work, request_id, offer);
    };
    view! {
        <form class="flex flex-col gap-4 border-t border-ink/30 pt-4" on:submit=submit>
            <label class=LABEL>{t!(i18n, shopper.price)} <input class=INPUT required inputmode="decimal" bind:value=price/><small>{t!(i18n, shopper.price_hint)}</small></label>
            <label class=LABEL>{t!(i18n, shopper.item_price)} <input class=INPUT required inputmode="decimal" bind:value=item_price/></label>
            <label class=LABEL>{t!(i18n, shopper.goods)} <select class=INPUT required bind:value=goods><option value="">"-"</option>{goods_options}</select></label>
            <label class=LABEL>{t!(i18n, shopper.size)} <select class=INPUT required bind:value=size><option value="">"-"</option>{size_options}</select></label>
            <label class=LABEL>{t!(i18n, shopper.weight)} <input class=INPUT required inputmode="decimal" bind:value=weight/></label>
            <div>{preview}</div>
            <p role="alert">{move || work.action.error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
            <div class="flex gap-4">
                <button class=BUTTON disabled=move || work.action.pending.get()>{t!(i18n, shopper.send_offer)}</button>
                <button type="button" on:click=move |_| work.open.set(None)>{t!(i18n, shopper.back)}</button>
            </div>
        </form>
    }
}

fn action_offer(work: Work, request_id: Uuid, offer: Result<NewOffer, ErrorCode>) {
    let call = async move { client::post::<Uuid>(&abs_shopper_offers(work.organisation_id, request_id), &offer?).await };
    work.action.run(call, move |_| {
        work.open.set(None);
        work.reload();
    });
}

#[component]
fn OfferRow(offer: OwnOffer, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let OwnOffer { id, status, expires_at, .. } = offer;
    let withdraw = move |_| {
        let question = td_string!(i18n.get_locale_untracked(), shopper.confirm_withdrawal);
        if window().confirm_with_message(question).unwrap_or(false) {
            work.action
                .run(async move { client::delete(&abs_shopper_offer(work.organisation_id, id)).await }, move |()| work.reload());
        }
    };
    let time_left = move || duration(expires_at - now(), td_string!(i18n.get_locale(), shopper.day));
    view! {
        <li class=CARD>
            <h3 class="font-bold">{offer.product} " × " {offer.quantity}</h3>
            <p>{offer.store} " - " {money(offer.price, EURO)} " - " {move || status_name(i18n.get_locale(), status)}</p>
            {(status == OfferStatus::Live).then(|| view! {
                <p>{t!(i18n, shopper.time_left)} " " {time_left}</p>
                <button class="self-start underline" disabled=move || work.action.pending.get() on:click=withdraw>{t!(i18n, shopper.withdraw)}</button>
            })}
        </li>
    }
}
