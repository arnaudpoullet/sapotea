use crate::session::error_text;
use common::client;
use common::model::error::ErrorCode;
use common::model::places::Places;
use common::model::store::Store;
use common::routes::{ABS_ADMIN_STORES, ABS_PLACES, ABS_STORES};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use ui::action::Action;
use ui::style::{BUTTON, INPUT, LINK};
use uuid::Uuid;

const LABEL: &str = "flex flex-col gap-1";

/// Where customers can ask for something.
#[component]
pub fn StoresPage() -> impl IntoView {
    let action = Action::default();
    let stores = RwSignal::new(None::<Vec<Store>>);
    let places = RwSignal::new(None::<Places>);
    let edited = RwSignal::new(None::<Uuid>);
    let text = || RwSignal::new(String::new());
    let (name, country, domain) = (text(), text(), text());
    let active = RwSignal::new(true);
    let refresh = move || action.load(client::get(ABS_STORES), stores);
    Effect::new(move |_| {
        refresh();
        action.load(client::get(ABS_PLACES), places);
    });
    let fill = move |store: Option<Store>| {
        edited.set(store.as_ref().map(|store| store.id));
        active.set(store.as_ref().is_none_or(|store| store.active));
        let (new_name, new_country, new_domain) = store.map(|store| (store.name, store.country, store.domain)).unwrap_or_default();
        name.set(new_name);
        country.set(new_country);
        domain.set(new_domain);
    };
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let store = Store {
            id: edited.get_untracked().unwrap_or_else(Uuid::new_v4),
            name: name.get_untracked().trim().to_owned(),
            country: country.get_untracked(),
            domain: domain.get_untracked().trim().to_lowercase(),
            active: active.get_untracked(),
        };
        let call = async move {
            if store.is_valid() {
                client::put_empty(ABS_ADMIN_STORES, &store).await
            } else {
                Err(ErrorCode::InvalidValue)
            }
        };
        action.run(call, move |()| {
            fill(None);
            refresh();
        });
    };
    let countries = move || {
        let origins = places.get().map(|places| places.countries).unwrap_or_default().into_iter().filter(|country| country.origin);
        origins
            .map(|origin| view! { <option value=origin.code.clone() selected=move || country.get() == origin.code>{origin.name_en}</option> })
            .collect_view()
    };
    let row = move |store: Store| {
        let shown = store.clone();
        view! {
            <li>
                {shown.name} " (" {shown.country} ") - " {shown.domain} {(!shown.active).then_some(" - closed")} " "
                <button class=LINK on:click=move |_| fill(Some(store.clone()))>"Edit"</button>
            </li>
        }
    };
    view! {
        <h1 class="text-3xl">"Stores"</h1>
        <p class="my-4 max-w-xl">"Customers choose one of the active stores. The link to their product must lead to its domain, or a subdomain."</p>
        <p role="alert">{move || action.error.get().map(error_text)}</p>
        <ul class="my-4 flex flex-col gap-2">{move || stores.get().unwrap_or_default().into_iter().map(row).collect_view()}</ul>
        <form class="flex max-w-3xl flex-wrap items-end gap-4" on:submit=submit>
            <label class=LABEL>"Name" <input class=INPUT required bind:value=name/></label>
            <label class=LABEL>"Country" <select class=INPUT required prop:value=country on:change:target=move |event| country.set(event.target().value())><option value="">"-"</option>{countries}</select></label>
            <label class=LABEL>"Domain" <input class=INPUT required placeholder="shop.example" bind:value=domain/></label>
            <label><input type="checkbox" bind:checked=active/> " Active"</label>
            <button class=BUTTON disabled=move || action.pending.get()>{move || if edited.get().is_some() { "Save" } else { "Add" }}</button>
            <Show when=move || edited.get().is_some()><button type="button" on:click=move |_| fill(None)>"Cancel"</button></Show>
        </form>
    }
}
