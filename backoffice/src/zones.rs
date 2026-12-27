use crate::i18n::{Locale, t, td_string, use_i18n};
use crate::organisations::organisation_page;
use crate::session::error_text;
use common::client;
use common::model::access::Permission;
use common::model::carrier::DeliveryZone;
use common::model::enums::DeliveryMode;
use common::model::error::ErrorCode;
use common::model::places::Places;
use common::routes::{ABS_PLACES, abs_delivery_zone, abs_delivery_zones};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use strum::IntoEnumIterator;
use ui::action::Action;
use ui::style::{BUTTON, INPUT};
use uuid::Uuid;

fn mode_name(locale: Locale, mode: DeliveryMode) -> String {
    match mode {
        DeliveryMode::Home => td_string!(locale, common.home).to_string(),
        DeliveryMode::PickupPoint => td_string!(locale, common.pickup_site).to_string(),
    }
}

#[component]
pub fn ZonesPage() -> impl IntoView {
    organisation_page(|membership| {
        let access = membership.access;
        access
            .allows(Permission::ZonesView)
            .then(|| view! { <Zones organisation_id=membership.organisation_id can_manage=access.allows(Permission::ZonesManage)/> })
    })
}

#[component]
fn Zones(organisation_id: Uuid, can_manage: bool) -> impl IntoView {
    let i18n = use_i18n();
    let action = Action::default();
    let zones = RwSignal::new(None::<Vec<DeliveryZone>>);
    let places = RwSignal::new(None::<Places>);
    let refresh = move || action.load(async move { client::get(&abs_delivery_zones(organisation_id)).await }, zones);
    Effect::new(move |_| {
        refresh();
        action.load(client::get(ABS_PLACES), places);
    });
    let remove = move |city_id: Uuid, mode: DeliveryMode| action.run(async move { client::delete(&abs_delivery_zone(organisation_id, city_id, mode)).await }, move |()| refresh());
    let city_name = move |id: Uuid| places.with(|places| places.iter().flat_map(|places| &places.cities).find(|city| city.id == id).map(|city| city.name.clone()));
    let row = move |zone: DeliveryZone| {
        let DeliveryZone {
            city_id,
            mode,
            lead_days_min,
            lead_days_max,
        } = zone;
        view! {
            <li class="flex flex-wrap items-center gap-4">
                <span class="grow">{move || city_name(city_id)} " - " {move || mode_name(i18n.get_locale(), mode)}</span>
                <span>{lead_days_min} " - " {lead_days_max} " " {move || td_string!(i18n.get_locale(), common.days_unit)}</span>
                {can_manage.then(|| view! { <button on:click=move |_| remove(city_id, mode)>{t!(i18n, common.remove)}</button> })}
            </li>
        }
    };
    let save = move |zone: DeliveryZone| {
        if zone.is_valid() {
            action.run(async move { client::post_empty(&abs_delivery_zones(organisation_id), &zone).await }, move |()| refresh());
        } else {
            action.error.set(Some(ErrorCode::InvalidValue));
        }
    };
    view! {
        <ul class="my-4 flex max-w-3xl flex-col gap-4">
            {move || zones.get().map(|zones| match zones.is_empty() {
                true => view! { <li>{t!(i18n, common.no_zone)}</li> }.into_any(),
                false => zones.into_iter().map(row).collect_view().into_any(),
            })}
        </ul>
        {move || can_manage.then(|| places.get()).flatten().map(|places| view! { <ZoneForm places action save/> })}
        <p role="alert">{move || action.error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
    }
}

#[component]
fn ZoneForm(
    places: Places,
    action: Action,
    /// Changes the lead time of a zone that exists already.
    #[prop(into)]
    save: Callback<DeliveryZone>,
) -> impl IntoView {
    let i18n = use_i18n();
    let city = RwSignal::new(places.cities.first().map(|city| city.id));
    let mode = RwSignal::new(DeliveryMode::Home);
    let (from, to) = (RwSignal::new(String::new()), RwSignal::new(String::new()));
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let days = |text: RwSignal<String>| text.get_untracked().trim().parse().ok();
        match (city.get_untracked(), days(from), days(to)) {
            (Some(city_id), Some(lead_days_min), Some(lead_days_max)) => save.run(DeliveryZone {
                city_id,
                mode: mode.get_untracked(),
                lead_days_min,
                lead_days_max,
            }),
            _ => action.error.set(Some(ErrorCode::InvalidValue)),
        }
    };
    let cities = places
        .cities
        .into_iter()
        .map(|city| view! { <option value=city.id.to_string()>{format!("{} ({})", city.name, city.country)}</option> });
    let modes = DeliveryMode::iter().map(|mode| view! { <option value=mode.as_ref().to_owned()>{move || mode_name(i18n.get_locale(), mode)}</option> });
    view! {
        <form class="flex max-w-3xl flex-wrap items-end gap-4" on:submit=submit>
            <label class="flex flex-col gap-1">
                {t!(i18n, common.city)}
                <select class=INPUT required on:change:target=move |event| city.set(event.target().value().parse().ok())>{cities.collect_view()}</select>
            </label>
            <label class="flex flex-col gap-1">
                {t!(i18n, common.mode)}
                <select class=INPUT on:change:target=move |event| {
                    if let Ok(chosen) = event.target().value().parse() {
                        mode.set(chosen);
                    }
                }>{modes.collect_view()}</select>
            </label>
            <label class="flex flex-col gap-1">{t!(i18n, common.days_min)} <input class=INPUT type="number" min="0" max="365" required bind:value=from/></label>
            <label class="flex flex-col gap-1">{t!(i18n, common.days_max)} <input class=INPUT type="number" min="0" max="365" required bind:value=to/></label>
            <button class=BUTTON disabled=move || action.pending.get()>{t!(i18n, common.save)}</button>
        </form>
    }
}
