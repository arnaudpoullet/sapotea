//! What Sapotea charges customers for the carrier's work. Only an admin changes it.

use crate::i18n::{Locale, t, td_string, use_i18n};
use crate::organisations::organisation_page;
use crate::session::error_text;
use crate::zones::mode_name;
use common::client;
use common::model::access::Permission;
use common::model::enums::{RateMethod, SurchargeKind, TransportMode};
use common::model::places::Places;
use common::model::pricing::{CardState, Catalogue, RateCard, RateRule, Surcharge};
use common::routes::{ABS_CATALOGUE, ABS_PLACES, abs_rate_cards};
use leptos::prelude::*;
use ui::action::Action;
use ui::time::{date_text, now};
use uuid::Uuid;

const GRAMS_PER_KG: f64 = 1000.0;
const MM_PER_CM: f64 = 10.0;

fn transport_name(locale: Locale, mode: TransportMode) -> &'static str {
    match mode {
        TransportMode::Air => td_string!(locale, rates.air),
        TransportMode::Sea => td_string!(locale, rates.sea),
    }
}

fn method_name(locale: Locale, method: RateMethod) -> &'static str {
    match method {
        RateMethod::Flat => td_string!(locale, rates.flat),
        RateMethod::Weight => td_string!(locale, rates.weight),
        RateMethod::VolumetricWeight => td_string!(locale, rates.volumetric_weight),
        RateMethod::GreaterWeight => td_string!(locale, rates.greater_weight),
        RateMethod::Volume => td_string!(locale, rates.volume),
    }
}

fn describe_rule(locale: Locale, rule: &RateRule, catalogue: &Catalogue) -> String {
    let goods = catalogue.goods_types.iter().find(|goods| Some(goods.id) == rule.goods_type_id);
    let goods = goods.map_or(td_string!(locale, rates.any_goods), |goods| match locale {
        Locale::fr => &goods.name_fr,
        Locale::en => &goods.name_en,
    });
    let mut text = format!("{goods}: {} € {}", rule.price, method_name(locale, rule.method));
    if let Some(divisor) = rule.divisor {
        text += &format!(" (/ {divisor})");
    }
    if let Some(grams) = rule.max_weight_g {
        text += &format!(", {} {} kg", td_string!(locale, rates.up_to), f64::from(grams) / GRAMS_PER_KG);
    }
    if let Some(side) = rule.max_side_mm {
        text += &format!(", {} {} cm", td_string!(locale, rates.up_to), f64::from(side) / MM_PER_CM);
    }
    if rule.round_up_to_g > 1 {
        text += &format!(", {} {} kg", td_string!(locale, rates.rounded), f64::from(rule.round_up_to_g) / GRAMS_PER_KG);
    }
    if !rule.minimum.is_zero() {
        text += &format!(", {} {} €", td_string!(locale, rates.minimum), rule.minimum);
    }
    text
}

fn describe_surcharge(locale: Locale, surcharge: &Surcharge, places: &Places) -> String {
    let unit = match surcharge.kind {
        SurchargeKind::Fixed => "€",
        SurchargeKind::Percent => "%",
        SurchargeKind::PerKg => "€/kg",
    };
    let mut text = format!("{}: + {} {unit}", surcharge.name, surcharge.amount);
    if let Some(mode) = surcharge.delivery_mode {
        text += &format!(", {}", mode_name(locale, mode));
    }
    if let Some(city) = places.cities.iter().find(|city| Some(city.id) == surcharge.city_id) {
        text += &format!(", {}", city.name);
    }
    text
}

#[component]
pub fn RatesPage() -> impl IntoView {
    organisation_page(|membership| membership.allows(Permission::RatesView).then(|| view! { <Rates organisation_id=membership.organisation_id/> }))
}

#[component]
fn Rates(organisation_id: Uuid) -> impl IntoView {
    let i18n = use_i18n();
    let action = Action::default();
    let cards = RwSignal::new(None::<Vec<RateCard>>);
    let places = RwSignal::new(None::<Places>);
    let catalogue = RwSignal::new(None::<Catalogue>);
    Effect::new(move |_| {
        action.load(async move { client::get(&abs_rate_cards(organisation_id)).await }, cards);
        action.load(client::get(ABS_PLACES), places);
        action.load(client::get(ABS_CATALOGUE), catalogue);
    });
    let list = move || {
        let locale = i18n.get_locale();
        let (cards, places, catalogue) = (cards.get()?, places.get()?, catalogue.get()?);
        if cards.is_empty() {
            return Some(view! { <p>{t!(i18n, rates.none)}</p> }.into_any());
        }
        let states: Vec<CardState> = cards.iter().map(|card| card.state(&cards, now())).collect();
        let card = |(card, state): (RateCard, CardState)| {
            let details = card.details;
            let state = match state {
                CardState::Current => td_string!(locale, rates.current),
                CardState::Upcoming => td_string!(locale, rates.upcoming),
                CardState::Past => td_string!(locale, rates.past),
            };
            let until = details
                .valid_until
                .map(|until| format!(" {} {}", td_string!(locale, rates.until), date_text(until)))
                .unwrap_or_default();
            let dates = format!("{state}: {} {}{until}", td_string!(locale, rates.from), date_text(details.valid_from));
            let title = format!(
                "{} - {}, {}, {} - {} {}",
                details.origin,
                details.destination,
                transport_name(locale, details.mode),
                details.lead_days_min,
                details.lead_days_max,
                td_string!(locale, common.days_unit)
            );
            view! {
                <section class="my-4">
                    <h2 class="text-xl">{title}</h2>
                    <p>{dates}</p>
                    <ul class="ml-6 list-disc">
                        {details.rules.iter().map(|rule| view! { <li>{describe_rule(locale, rule, &catalogue)}</li> }).collect_view()}
                        {details.surcharges.iter().map(|surcharge| view! { <li>{describe_surcharge(locale, surcharge, &places)}</li> }).collect_view()}
                    </ul>
                </section>
            }
        };
        Some(cards.into_iter().zip(states).map(card).collect_view().into_any())
    };
    view! {
        <p>{t!(i18n, rates.hint)}</p>
        {list}
        <p role="alert">{move || action.error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
    }
}
