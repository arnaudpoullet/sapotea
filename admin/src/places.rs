use crate::session::error_text;
use common::client;
use common::model::error::ErrorCode;
use common::model::money;
use common::model::places::{Country, Currency, NewCity, Places};
use common::routes::{ABS_ADMIN_CITIES, ABS_ADMIN_COUNTRIES, ABS_ADMIN_CURRENCIES, ABS_PLACES};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use rust_decimal::Decimal;
use ui::action::Action;
use ui::style::{BUTTON, INPUT};

const FORM: &str = "flex max-w-3xl flex-wrap items-end gap-4";
const LABEL: &str = "flex flex-col gap-1";

#[derive(Clone, Copy)]
struct Changes {
    places: RwSignal<Option<Places>>,
    action: Action,
}

impl Changes {
    fn reload(self) {
        self.action.load(client::get(ABS_PLACES), self.places);
    }

    fn run(self, change: impl Future<Output = Result<(), ErrorCode>> + 'static) {
        self.action.run(change, move |()| self.reload());
    }
}

fn text() -> RwSignal<String> {
    RwSignal::new(String::new())
}

fn code(value: RwSignal<String>) -> String {
    value.get_untracked().trim().to_uppercase()
}

#[component]
pub fn PlacesPage() -> impl IntoView {
    let changes = Changes {
        places: RwSignal::new(None),
        action: Action::default(),
    };
    Effect::new(move |_| changes.reload());
    let currencies = move || changes.places.get().map(|places| places.currencies).unwrap_or_default();
    let countries = move || changes.places.get().map(|places| places.countries).unwrap_or_default();
    let cities = move || changes.places.get().map(|places| places.cities).unwrap_or_default();
    let country_row = |country: Country| {
        let uses = match (country.origin, country.destination) {
            (true, true) => "origin and destination",
            (true, false) => "origin",
            (false, true) => "destination",
            (false, false) => "closed",
        };
        view! { <li>{format!("{} - {} / {} - {} - {uses}", country.code, country.name_en, country.name_fr, country.currency)}</li> }
    };
    view! {
        <h1 class="text-3xl">"Countries, currencies and cities"</h1>
        <p role="alert">{move || changes.action.error.get().map(error_text)}</p>
        <h2 class="mt-8 text-xl">"Currencies"</h2>
        <ul class="my-4">
            {move || currencies().into_iter().map(|currency| view! {
                <li>{format!(
                    "{}: 1 euro = {} ({} decimals), price differences from {}",
                    currency.code, currency.per_euro.normalize(), currency.decimals, currency.min_difference.normalize(),
                )}</li>
            }).collect_view()}
        </ul>
        <CurrencyForm changes/>
        <h2 class="mt-8 text-xl">"Countries"</h2>
        <ul class="my-4">{move || countries().into_iter().map(country_row).collect_view()}</ul>
        <CountryForm changes/>
        <h2 class="mt-8 text-xl">"Cities"</h2>
        <ul class="my-4">
            {move || cities().into_iter().map(|city| view! { <li>{format!("{} ({})", city.name, city.country)}</li> }).collect_view()}
        </ul>
        <CityForm changes/>
    }
}

#[component]
fn CurrencyForm(changes: Changes) -> impl IntoView {
    let (currency, decimals, rate, smallest) = (text(), text(), text(), text());
    let save = move |event: SubmitEvent| {
        event.prevent_default();
        let request = Currency {
            code: code(currency),
            decimals: decimals.get_untracked().trim().parse().unwrap_or(-1),
            per_euro: money::parse(&rate.get_untracked()).unwrap_or_default(),
            // Refused, rather than taken for zero.
            min_difference: money::parse(&smallest.get_untracked()).unwrap_or(Decimal::NEGATIVE_ONE),
        };
        changes.run(async move { client::put_empty(ABS_ADMIN_CURRENCIES, &request).await });
    };
    view! {
        <form class=FORM on:submit=save>
            <label class=LABEL>"Code" <input class=INPUT required maxlength="3" placeholder="XOF" bind:value=currency/></label>
            <label class=LABEL>"Decimals" <input class=INPUT required inputmode="numeric" placeholder="0" bind:value=decimals/></label>
            <label class=LABEL>"One euro is worth" <input class=INPUT required inputmode="decimal" placeholder="655.957" bind:value=rate/></label>
            <label class=LABEL>"Smallest price difference to pay" <input class=INPUT required inputmode="decimal" placeholder="1000" bind:value=smallest/></label>
            <button class=BUTTON disabled=move || changes.action.pending.get()>"Save the currency"</button>
        </form>
    }
}

#[component]
fn CountryForm(changes: Changes) -> impl IntoView {
    let (country, currency, name_fr, name_en) = (text(), text(), text(), text());
    let (origin, destination) = (RwSignal::new(false), RwSignal::new(false));
    let save = move |event: SubmitEvent| {
        event.prevent_default();
        let request = Country {
            code: code(country),
            currency: code(currency),
            name_fr: name_fr.get_untracked(),
            name_en: name_en.get_untracked(),
            origin: origin.get_untracked(),
            destination: destination.get_untracked(),
        };
        changes.run(async move { client::put_empty(ABS_ADMIN_COUNTRIES, &request).await });
    };
    view! {
        <form class=FORM on:submit=save>
            <label class=LABEL>"Code" <input class=INPUT required maxlength="2" placeholder="SN" bind:value=country/></label>
            <label class=LABEL>"Currency" <input class=INPUT required maxlength="3" placeholder="XOF" bind:value=currency/></label>
            <label class=LABEL>"French name" <input class=INPUT required bind:value=name_fr/></label>
            <label class=LABEL>"English name" <input class=INPUT required bind:value=name_en/></label>
            <label><input type="checkbox" bind:checked=origin/> " Origin"</label>
            <label><input type="checkbox" bind:checked=destination/> " Destination"</label>
            <button class=BUTTON disabled=move || changes.action.pending.get()>"Save the country"</button>
        </form>
    }
}

#[component]
fn CityForm(changes: Changes) -> impl IntoView {
    let (country, name) = (text(), text());
    let save = move |event: SubmitEvent| {
        event.prevent_default();
        let request = NewCity {
            country: code(country),
            name: name.get_untracked(),
        };
        changes.run(async move { client::post_empty(ABS_ADMIN_CITIES, &request).await });
    };
    view! {
        <form class=FORM on:submit=save>
            <label class=LABEL>"Country code" <input class=INPUT required maxlength="2" placeholder="SN" bind:value=country/></label>
            <label class=LABEL>"Name" <input class=INPUT required bind:value=name/></label>
            <button class=BUTTON disabled=move || changes.action.pending.get()>"Add the city"</button>
        </form>
    }
}
