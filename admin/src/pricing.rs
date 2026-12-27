use crate::session::error_text;
use common::client;
use common::model::enums::{DeliveryMode, RateMethod, SurchargeKind, TransportMode};
use common::model::error::ErrorCode;
use common::model::money;
use common::model::organisation::OrganisationSummary;
use common::model::places::{City, EURO, Places};
use common::model::pricing::{Catalogue, GoodsType, PackageSize, RateCard, RateCardDetails, RateRule, Surcharge, UpdateRateCard};
use common::routes::{ABS_ADMIN_GOODS_TYPES, ABS_ADMIN_ORGANISATIONS, ABS_ADMIN_PACKAGE_SIZES, ABS_CATALOGUE, ABS_PLACES, abs_admin_rate_card, abs_admin_rate_cards};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::web_sys::js_sys::Date;
use strum::IntoEnumIterator;
use ui::action::Action;
use ui::style::{BUTTON, INPUT};
use ui::time::date_text;
use uuid::Uuid;

const FORM: &str = "flex max-w-5xl flex-col gap-4";
const LINE: &str = "flex flex-wrap items-end gap-2";
const LABEL: &str = "flex flex-col gap-1";
const MS_PER_SECOND: f64 = 1000.0;

fn method_name(method: RateMethod) -> &'static str {
    match method {
        RateMethod::Flat => "per parcel",
        RateMethod::Weight => "per kg",
        RateMethod::VolumetricWeight => "per volumetric kg",
        RateMethod::GreaterWeight => "per kg, higher of real and volumetric",
        RateMethod::Volume => "per m³",
    }
}

fn transport_name(mode: TransportMode) -> &'static str {
    match mode {
        TransportMode::Air => "air",
        TransportMode::Sea => "sea",
    }
}

fn kind_name(kind: SurchargeKind) -> &'static str {
    match kind {
        SurchargeKind::Fixed => "euros",
        SurchargeKind::Percent => "%",
        SurchargeKind::PerKg => "euros per kg",
    }
}

fn delivery_name(mode: DeliveryMode) -> &'static str {
    match mode {
        DeliveryMode::Home => "home delivery",
        DeliveryMode::PickupPoint => "pickup point",
    }
}

const SECONDS_PER_DAY: i64 = 24 * 60 * 60;

fn seconds(date: &str) -> Option<i64> {
    let milliseconds = Date::parse(date);
    (!milliseconds.is_nan()).then_some((milliseconds / MS_PER_SECOND) as i64)
}

fn text(value: impl ToString) -> RwSignal<String> {
    RwSignal::new(value.to_string())
}

fn optional(value: Option<impl ToString>) -> RwSignal<String> {
    RwSignal::new(value.map(|value| value.to_string()).unwrap_or_default())
}

fn number(field: RwSignal<String>) -> Option<i32> {
    field.get_untracked().trim().parse().ok()
}

/// Empty means no limit, and anything else must be valid.
fn maybe<T: std::str::FromStr>(field: RwSignal<String>) -> Option<Option<T>> {
    let value = field.get_untracked();
    match value.trim() {
        "" => Some(None),
        value => value.parse().ok().map(Some),
    }
}

#[component]
fn Field(label: &'static str, value: RwSignal<String>) -> impl IntoView {
    view! { <label class=LABEL>{label} <input class="w-28 rounded border border-ink/30 bg-white p-2" bind:value=value/></label> }
}

/// Holds the chosen value as text. The first option is what an empty text shows.
#[component]
fn Choice(label: &'static str, value: RwSignal<String>, #[prop(into)] options: Signal<Vec<(String, String)>>) -> impl IntoView {
    let options = move || {
        let option = |(key, name): (String, String)| {
            let selected = value.get_untracked() == key;
            view! { <option value=key selected=selected>{name}</option> }
        };
        options.get().into_iter().map(option).collect_view()
    };
    view! {
        <label class=LABEL>{label}
            <select class=INPUT on:change:target=move |event| value.set(event.target().value())>{options}</select>
        </label>
    }
}

fn names<T: IntoEnumIterator + AsRef<str> + Copy>(name: fn(T) -> &'static str) -> Vec<(String, String)> {
    T::iter().map(|value| (value.as_ref().to_owned(), name(value).to_owned())).collect()
}

#[derive(Clone, Copy)]
struct RuleFields {
    key: Uuid,
    goods_type: RwSignal<String>,
    max_kg: RwSignal<String>,
    max_side_cm: RwSignal<String>,
    method: RwSignal<String>,
    price: RwSignal<String>,
    divisor: RwSignal<String>,
    minimum: RwSignal<String>,
    step_g: RwSignal<String>,
}

const GRAMS: i32 = 1000;
const MM_PER_CM: i32 = 10;

impl RuleFields {
    fn new(rule: &RateRule) -> Self {
        Self {
            key: Uuid::new_v4(),
            goods_type: optional(rule.goods_type_id),
            max_kg: optional(rule.max_weight_g.map(|grams| f64::from(grams) / f64::from(GRAMS))),
            max_side_cm: optional(rule.max_side_mm.map(|side| f64::from(side) / f64::from(MM_PER_CM))),
            method: text(rule.method.as_ref()),
            price: text(rule.price),
            divisor: optional(rule.divisor),
            minimum: text(rule.minimum),
            step_g: text(rule.round_up_to_g),
        }
    }

    fn read(self) -> Option<RateRule> {
        Some(RateRule {
            goods_type_id: maybe(self.goods_type)?,
            max_weight_g: scaled(self.max_kg, GRAMS)?,
            max_side_mm: scaled(self.max_side_cm, MM_PER_CM)?,
            method: self.method.get_untracked().parse().ok()?,
            price: money::parse(&self.price.get_untracked())?,
            divisor: maybe(self.divisor)?,
            minimum: money::parse(&self.minimum.get_untracked())?,
            round_up_to_g: number(self.step_g)?,
        })
    }
}

/// Reads kilograms as grams, or centimetres as millimetres.
fn scaled(field: RwSignal<String>, scale: i32) -> Option<Option<i32>> {
    let value = field.get_untracked().trim().replace(',', ".");
    if value.is_empty() {
        return Some(None);
    }
    value.parse::<f64>().ok().map(|value| Some((value * f64::from(scale)).round() as i32))
}

#[derive(Clone, Copy)]
struct SurchargeFields {
    key: Uuid,
    name: RwSignal<String>,
    kind: RwSignal<String>,
    amount: RwSignal<String>,
    delivery: RwSignal<String>,
    city: RwSignal<String>,
}

impl SurchargeFields {
    fn new(surcharge: &Surcharge) -> Self {
        Self {
            key: Uuid::new_v4(),
            name: text(&surcharge.name),
            kind: text(surcharge.kind.as_ref()),
            amount: text(surcharge.amount),
            delivery: optional(surcharge.delivery_mode.as_ref().map(AsRef::<str>::as_ref)),
            city: optional(surcharge.city_id),
        }
    }

    fn read(self) -> Option<Surcharge> {
        Some(Surcharge {
            name: self.name.get_untracked(),
            kind: self.kind.get_untracked().parse().ok()?,
            amount: money::parse(&self.amount.get_untracked())?,
            delivery_mode: maybe(self.delivery)?,
            city_id: maybe(self.city)?,
        })
    }
}

fn new_rule() -> RateRule {
    RateRule {
        goods_type_id: None,
        max_weight_g: None,
        max_side_mm: None,
        method: RateMethod::Weight,
        price: Default::default(),
        divisor: None,
        minimum: Default::default(),
        round_up_to_g: 1,
    }
}

fn new_surcharge() -> Surcharge {
    Surcharge {
        name: String::new(),
        kind: SurchargeKind::Fixed,
        amount: Default::default(),
        delivery_mode: None,
        city_id: None,
    }
}

#[component]
pub fn PricingPage() -> impl IntoView {
    let action = Action::default();
    let carriers = RwSignal::new(None::<Vec<OrganisationSummary>>);
    let places = RwSignal::new(None::<Places>);
    let catalogue = RwSignal::new(None::<Catalogue>);
    let carrier = RwSignal::new(None::<Uuid>);
    let cards = RwSignal::new(None::<Vec<RateCard>>);
    let edited = RwSignal::new(None::<RateCard>);
    let load_catalogue = move || action.load(client::get(ABS_CATALOGUE), catalogue);
    let load_cards = move || {
        if let Some(id) = carrier.get_untracked() {
            action.load(async move { client::get(&abs_admin_rate_cards(id)).await }, cards);
        }
    };
    Effect::new(move |_| {
        action.load(client::get(ABS_ADMIN_ORGANISATIONS), carriers);
        action.load(client::get(ABS_PLACES), places);
        load_catalogue();
    });
    let choose = move |id: Option<Uuid>| {
        carrier.set(id);
        cards.set(None);
        edited.set(None);
        load_cards();
    };
    let save = move |details: Option<RateCardDetails>| {
        let (Some(details), Some(organisation_id)) = (details.filter(RateCardDetails::is_valid), carrier.get_untracked()) else {
            action.error.set(Some(ErrorCode::InvalidValue));
            return;
        };
        let current = edited.get_untracked();
        let call = async move {
            match current {
                Some(RateCard { id, version, .. }) => client::put_empty(&abs_admin_rate_card(organisation_id, id), &UpdateRateCard { version, details }).await,
                None => client::post_empty(&abs_admin_rate_cards(organisation_id), &details).await,
            }
        };
        action.run(call, move |()| {
            // Also gives a new, empty form.
            edited.set(None);
            load_cards();
        });
    };
    let card_row = move |card: RateCard| {
        let details = &card.details;
        let until = details.valid_until.map(|until| format!(" until {}", date_text(until))).unwrap_or_default();
        let label = format!(
            "{} - {}, {}, {} to {} days, from {}{until}, {} rules",
            details.origin,
            details.destination,
            details.mode.as_ref(),
            details.lead_days_min,
            details.lead_days_max,
            date_text(details.valid_from),
            details.rules.len()
        );
        view! { <li class=LINE><span class="grow">{label}</span> <button on:click=move |_| edited.set(Some(card.clone()))>"Edit"</button></li> }
    };
    // Only whether it has arrived: a change to it must not empty the form.
    let has_catalogue = Memo::new(move |_| catalogue.with(Option::is_some));
    let form = move || {
        cards.track();
        let card = edited.get();
        match (carrier.get(), places.get(), has_catalogue.get()) {
            (Some(_), Some(places), true) => Some(view! { <CardForm card=card.map(|card| card.details) places catalogue action save/> }),
            _ => None,
        }
    };
    view! {
        <h1 class="text-3xl">"Prices"</h1>
        <p role="alert">{move || action.error.get().map(error_text)}</p>
        <label class="my-4 flex max-w-sm flex-col gap-1">"Carrier"
            <select class=INPUT on:change:target=move |event| choose(event.target().value().parse().ok())>
                <option value="">"Choose a carrier"</option>
                {move || carriers.get().unwrap_or_default().into_iter().map(|carrier| view! { <option value=carrier.id.to_string()>{carrier.name}</option> }).collect_view()}
            </select>
        </label>
        <ul class="my-4 flex max-w-5xl flex-col gap-2">{move || cards.get().unwrap_or_default().into_iter().map(card_row).collect_view()}</ul>
        {form}
        <Show when=move || has_catalogue.get()><CatalogueForms catalogue action reload=load_catalogue/></Show>
    }
}

#[component]
fn CardForm(
    card: Option<RateCardDetails>,
    places: Places,
    catalogue: RwSignal<Option<Catalogue>>,
    action: Action,
    /// Receives nothing if a field cannot be read.
    #[prop(into)]
    save: Callback<Option<RateCardDetails>>,
) -> impl IntoView {
    let is_new = card.is_none();
    let countries = |keep: fn(&common::model::places::Country) -> bool| -> Vec<(String, String)> {
        places
            .countries
            .iter()
            .filter(|country| keep(country))
            .map(|country| (country.code.clone(), country.name_en.clone()))
            .collect()
    };
    let (origins, destinations) = (countries(|country| country.origin), countries(|country| country.destination));
    let first = |list: &[(String, String)]| list.first().map(|(code, _)| code.clone()).unwrap_or_default();
    let details = card.unwrap_or_else(|| RateCardDetails {
        origin: first(&origins),
        destination: first(&destinations),
        mode: TransportMode::Air,
        currency: EURO.into(),
        valid_from: (Date::now() / MS_PER_SECOND) as i64,
        valid_until: None,
        lead_days_min: 2,
        lead_days_max: 4,
        rules: vec![new_rule()],
        surcharges: Vec::new(),
    });
    let (origin, destination, mode) = (text(&details.origin), text(&details.destination), text(details.mode.as_ref()));
    let (from, until) = (text(date_text(details.valid_from)), optional(details.valid_until.map(date_text)));
    let (days_min, days_max) = (text(details.lead_days_min), text(details.lead_days_max));
    let rules = RwSignal::new(details.rules.iter().map(RuleFields::new).collect::<Vec<_>>());
    let surcharges = RwSignal::new(details.surcharges.iter().map(SurchargeFields::new).collect::<Vec<_>>());
    let read = move || {
        Some(RateCardDetails {
            origin: origin.get_untracked(),
            destination: destination.get_untracked(),
            mode: mode.get_untracked().parse().ok()?,
            currency: EURO.into(),
            valid_from: seconds(&from.get_untracked())?,
            valid_until: match until.get_untracked().as_str() {
                "" => None,
                // The last day counts.
                date => Some(seconds(date)? + SECONDS_PER_DAY - 1),
            },
            lead_days_min: number(days_min)?,
            lead_days_max: number(days_max)?,
            rules: rules.get_untracked().into_iter().map(RuleFields::read).collect::<Option<_>>()?,
            surcharges: surcharges.get_untracked().into_iter().map(SurchargeFields::read).collect::<Option<_>>()?,
        })
    };
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        save.run(read());
    };
    let any = |name: &str| (String::new(), name.to_owned());
    let goods_types = Memo::new(move |_| {
        let kinds = catalogue.with(|catalogue| catalogue.as_ref().map(|catalogue| catalogue.goods_types.clone())).unwrap_or_default();
        let kinds = kinds.into_iter().map(|kind| (kind.id.to_string(), kind.name_en));
        std::iter::once((String::new(), "any goods".to_owned())).chain(kinds).collect::<Vec<_>>()
    });
    let cities = StoredValue::new([vec![any("any city")], places.cities.iter().map(|city: &City| (city.id.to_string(), city.name.clone())).collect()].concat());
    let deliveries = StoredValue::new([vec![any("any delivery")], names::<DeliveryMode>(delivery_name)].concat());
    let rule_line = move |fields: RuleFields| {
        view! {
            <li class=LINE>
                <Choice label="Goods" value=fields.goods_type options=goods_types/>
                <Field label="Up to (kg)" value=fields.max_kg/>
                <Field label="Longest side (cm)" value=fields.max_side_cm/>
                <Field label="Price (euros)" value=fields.price/>
                <Choice label="Method" value=fields.method options=names(method_name)/>
                <Field label="Divisor" value=fields.divisor/>
                <Field label="Minimum (euros)" value=fields.minimum/>
                <Field label="Round up to (g)" value=fields.step_g/>
                <button type="button" on:click=move |_| rules.update(|rules| rules.retain(|rule| rule.key != fields.key))>"Remove"</button>
            </li>
        }
    };
    let surcharge_line = move |fields: SurchargeFields| {
        view! {
            <li class=LINE>
                <Field label="Name" value=fields.name/>
                <Field label="Amount" value=fields.amount/>
                <Choice label="Unit" value=fields.kind options=names(kind_name)/>
                <Choice label="Delivery" value=fields.delivery options=deliveries.get_value()/>
                <Choice label="City" value=fields.city options=cities.get_value()/>
                <button type="button" on:click=move |_| surcharges.update(|list| list.retain(|surcharge| surcharge.key != fields.key))>"Remove"</button>
            </li>
        }
    };
    view! {
        <form class=FORM on:submit=submit>
            <h2 class="text-xl">{if is_new { "New rate card" } else { "Edit the rate card" }}</h2>
            <div class=LINE>
                <Choice label="From" value=origin options=origins/>
                <Choice label="To" value=destination options=destinations/>
                <Choice label="Transport" value=mode options=names(transport_name)/>
                <label class=LABEL>"Valid from" <input class=INPUT type="date" required bind:value=from/></label>
                <label class=LABEL>"Until the end of, if any" <input class=INPUT type="date" bind:value=until/></label>
                <Field label="At least (days)" value=days_min/>
                <Field label="At most (days)" value=days_max/>
            </div>
            <p>"Days run from the carrier's reception to the arrival in the country. Delivery in the city is added from the carrier's zones."</p>
            <h3 class="font-bold">"Rules: the first that fits a parcel gives its price"</h3>
            <ul class="flex flex-col gap-4"><For each=move || rules.get() key=|rule| rule.key children=rule_line/></ul>
            <button type="button" class="self-start" on:click=move |_| rules.update(|rules| rules.push(RuleFields::new(&new_rule())))>"Add a rule"</button>
            <h3 class="font-bold">"Surcharges: all that apply are added"</h3>
            <ul class="flex flex-col gap-4"><For each=move || surcharges.get() key=|surcharge| surcharge.key children=surcharge_line/></ul>
            <button type="button" class="self-start" on:click=move |_| surcharges.update(|list| list.push(SurchargeFields::new(&new_surcharge())))>"Add a surcharge"</button>
            <button class=format!("{BUTTON} self-start") disabled=move || action.pending.get()>"Save the rate card"</button>
        </form>
    }
}

/// The lines of a list with their keys, and an empty line to add one.
fn with_new<T: std::fmt::Debug>(lines: Vec<T>) -> Vec<(String, Option<T>)> {
    let new = (lines.len().to_string(), None);
    lines.into_iter().map(|line| (format!("{line:?}"), Some(line))).chain([new]).collect()
}

/// The lists that shoppers choose from, shared by every carrier.
#[component]
fn CatalogueForms(catalogue: RwSignal<Option<Catalogue>>, action: Action, #[prop(into)] reload: Callback<()>) -> impl IntoView {
    let goods_line = move |goods: Option<GoodsType>| {
        let is_new = goods.is_none();
        let GoodsType { id, name_fr, name_en, active } = goods.unwrap_or_else(|| GoodsType {
            id: Uuid::new_v4(),
            name_fr: String::new(),
            name_en: String::new(),
            active: true,
        });
        let (name_fr, name_en, active) = (text(name_fr), text(name_en), RwSignal::new(active));
        let submit = move |event: SubmitEvent| {
            event.prevent_default();
            let request = GoodsType {
                id,
                name_fr: name_fr.get_untracked(),
                name_en: name_en.get_untracked(),
                active: active.get_untracked(),
            };
            action.run(async move { client::put_empty(ABS_ADMIN_GOODS_TYPES, &request).await }, move |()| reload.run(()));
        };
        view! {
            <form class=LINE on:submit=submit>
                <Field label="French" value=name_fr/>
                <Field label="English" value=name_en/>
                <label><input type="checkbox" bind:checked=active/> " Active"</label>
                <button class=BUTTON>{if is_new { "Add" } else { "Save" }}</button>
            </form>
        }
    };
    let size_line = move |size: Option<PackageSize>| {
        let is_new = size.is_none();
        let cm = |side: i32| f64::from(side) / f64::from(MM_PER_CM);
        let id = size.as_ref().map_or_else(Uuid::new_v4, |size| size.id);
        let name_fr = optional(size.as_ref().map(|size| &size.name_fr));
        let name_en = optional(size.as_ref().map(|size| &size.name_en));
        let length = optional(size.as_ref().map(|size| cm(size.length_mm)));
        let width = optional(size.as_ref().map(|size| cm(size.width_mm)));
        let height = optional(size.as_ref().map(|size| cm(size.height_mm)));
        let weight = optional(size.as_ref().map(|size| f64::from(size.max_weight_g) / f64::from(GRAMS)));
        let active = RwSignal::new(size.is_none_or(|size| size.active));
        let submit = move |event: SubmitEvent| {
            event.prevent_default();
            let read = |field, scale| scaled(field, scale).flatten().unwrap_or(0);
            let request = PackageSize {
                id,
                name_fr: name_fr.get_untracked(),
                name_en: name_en.get_untracked(),
                length_mm: read(length, MM_PER_CM),
                width_mm: read(width, MM_PER_CM),
                height_mm: read(height, MM_PER_CM),
                max_weight_g: read(weight, GRAMS),
                active: active.get_untracked(),
            };
            action.run(async move { client::put_empty(ABS_ADMIN_PACKAGE_SIZES, &request).await }, move |()| reload.run(()));
        };
        view! {
            <form class=LINE on:submit=submit>
                <Field label="French" value=name_fr/>
                <Field label="English" value=name_en/>
                <Field label="Length (cm)" value=length/>
                <Field label="Width (cm)" value=width/>
                <Field label="Height (cm)" value=height/>
                <Field label="Up to (kg)" value=weight/>
                <label><input type="checkbox" bind:checked=active/> " Active"</label>
                <button class=BUTTON>{if is_new { "Add" } else { "Save" }}</button>
            </form>
        }
    };
    // Keyed by content, and the empty line by position: saving one line keeps what was typed in the others.
    let goods_types = move || with_new(catalogue.get().map(|catalogue| catalogue.goods_types).unwrap_or_default());
    let package_sizes = move || with_new(catalogue.get().map(|catalogue| catalogue.package_sizes).unwrap_or_default());
    view! {
        <h2 class="mt-8 mb-4 text-xl">"Types of goods"</h2>
        <div class=FORM><For each=goods_types key=|(key, _)| key.clone() children=move |(_, goods)| goods_line(goods)/></div>
        <h2 class="mt-8 mb-4 text-xl">"Package sizes"</h2>
        <div class=FORM><For each=package_sizes key=|(key, _)| key.clone() children=move |(_, size)| size_line(size)/></div>
    }
}
