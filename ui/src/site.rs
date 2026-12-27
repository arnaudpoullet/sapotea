//! The form for a site: carriers fill it in for their own, and admins for pickup points.

use crate::style::{BUTTON, INPUT};
use common::model::enums::SiteKind;
use common::model::error::ErrorCode;
use common::model::phone::Phone;
use common::model::places::Places;
use common::model::site::SiteDetails;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use uuid::Uuid;

const LABEL: &str = "flex flex-col gap-1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SiteTexts {
    pub kind: &'static str,
    pub name: &'static str,
    pub city: &'static str,
    pub address: &'static str,
    pub landmarks: &'static str,
    pub phone: &'static str,
    pub save: &'static str,
}

#[component]
pub fn SiteForm(
    #[prop(into)] texts: Signal<SiteTexts>,
    #[prop(into)] kind_name: Callback<SiteKind, String>,
    places: Places,
    /// The kinds to choose from. With only one, there is nothing to choose.
    kinds: Vec<SiteKind>,
    /// The site to change, if it exists already. Its kind then stays the same.
    initial: Option<SiteDetails>,
    #[prop(into)] pending: Signal<bool>,
    /// Receives an error when the form is not filled in correctly.
    #[prop(into)]
    on_submit: Callback<Result<SiteDetails, ErrorCode>>,
) -> impl IntoView {
    let choose_kind = initial.is_none() && kinds.len() > 1;
    let kind = RwSignal::new(initial.as_ref().map_or(kinds[0], |site| site.kind));
    let city = RwSignal::new(initial.as_ref().map(|site| site.city_id).or_else(|| places.cities.first().map(|city| city.id)));
    let text = |read: fn(&SiteDetails) -> String| RwSignal::new(initial.as_ref().map(read).unwrap_or_default());
    let name = text(|site| site.name.clone());
    let address = text(|site| site.address.clone());
    let landmarks = text(|site| site.landmarks.clone());
    let phone = text(|site| site.phone.as_ref().map(|phone| phone.as_str().to_owned()).unwrap_or_default());

    let read = move || {
        let typed_phone = phone.get_untracked();
        let phone = Phone::parse(&typed_phone);
        if phone.is_none() && !typed_phone.trim().is_empty() {
            return Err(ErrorCode::InvalidPhone);
        }
        let details = SiteDetails {
            kind: kind.get_untracked(),
            name: name.get_untracked(),
            city_id: city.get_untracked().ok_or(ErrorCode::InvalidValue)?,
            address: address.get_untracked(),
            landmarks: landmarks.get_untracked(),
            phone,
        };
        if details.is_valid() { Ok(details) } else { Err(ErrorCode::InvalidValue) }
    };
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        if !pending.get_untracked() {
            on_submit.run(read());
        }
    };
    let kind_options = move || {
        let option = |choice: SiteKind| view! { <option value=choice.as_ref().to_owned() selected=choice == kind.get_untracked()>{move || kind_name.run(choice)}</option> };
        kinds.iter().copied().map(option).collect_view()
    };
    let city_options = places.cities.into_iter().map(|choice| {
        let label = format!("{} ({})", choice.name, choice.country);
        view! { <option value=choice.id.to_string() selected=Some(choice.id) == city.get_untracked()>{label}</option> }
    });
    view! {
        <form class="flex max-w-2xl flex-col gap-4" on:submit=submit>
            {choose_kind.then(|| view! {
                <label class=LABEL>
                    {move || texts.get().kind}
                    <select class=INPUT on:change:target=move |event| {
                        if let Ok(chosen) = event.target().value().parse() {
                            kind.set(chosen);
                        }
                    }>{kind_options()}</select>
                </label>
            })}
            <label class=LABEL>{move || texts.get().name} <input class=INPUT required bind:value=name/></label>
            <label class=LABEL>
                {move || texts.get().city}
                <select class=INPUT required on:change:target=move |event| city.set(event.target().value().parse::<Uuid>().ok())>{city_options.collect_view()}</select>
            </label>
            <label class=LABEL>{move || texts.get().address} <input class=INPUT required bind:value=address/></label>
            <label class=LABEL>{move || texts.get().landmarks} <input class=INPUT bind:value=landmarks/></label>
            <label class=LABEL>{move || texts.get().phone} <input class=INPUT type="tel" bind:value=phone/></label>
            <button class=BUTTON disabled=move || pending.get()>{move || texts.get().save}</button>
        </form>
    }
}
