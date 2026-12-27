use crate::i18n::{Locale, t, td_string, use_i18n};
use crate::organisations::organisation_page;
use crate::session::error_text;
use common::client;
use common::model::access::Permission;
use common::model::enums::{SiteKind, SiteStatus};
use common::model::error::ErrorCode;
use common::model::places::Places;
use common::model::site::{Active, Site, SiteDetails};
use common::routes::{ABS_PLACES, abs_site, abs_site_active, abs_sites};
use leptos::prelude::*;
use strum::IntoEnumIterator;
use ui::action::Action;
use ui::site::{SiteForm, SiteTexts};
use uuid::Uuid;

fn kind_name(locale: Locale, kind: SiteKind) -> String {
    match kind {
        SiteKind::Office => td_string!(locale, common.office).to_string(),
        SiteKind::Warehouse => td_string!(locale, common.warehouse).to_string(),
        SiteKind::Hub => td_string!(locale, common.hub).to_string(),
        SiteKind::PickupPoint => td_string!(locale, common.pickup_site).to_string(),
    }
}

fn status_name(locale: Locale, status: SiteStatus) -> String {
    match status {
        SiteStatus::Pending => td_string!(locale, common.pending).to_string(),
        SiteStatus::Active => td_string!(locale, common.active).to_string(),
        SiteStatus::Inactive => td_string!(locale, common.inactive).to_string(),
    }
}

fn texts(locale: Locale) -> SiteTexts {
    SiteTexts {
        kind: td_string!(locale, common.kind),
        name: td_string!(locale, common.name),
        city: td_string!(locale, common.city),
        address: td_string!(locale, common.address),
        landmarks: td_string!(locale, common.landmarks),
        phone: td_string!(locale, common.phone),
        save: td_string!(locale, common.save),
    }
}

#[component]
pub fn SitesPage() -> impl IntoView {
    organisation_page(|membership| view! { <Sites organisation_id=membership.organisation_id can_manage=membership.access.allows(Permission::SitesManage)/> })
}

#[component]
fn Sites(organisation_id: Uuid, can_manage: bool) -> impl IntoView {
    let i18n = use_i18n();
    let action = Action::default();
    let sites = RwSignal::new(None::<Vec<Site>>);
    let places = RwSignal::new(None::<Places>);
    let edited = RwSignal::new(None::<Site>);
    let refresh = move || action.load(async move { client::get(&abs_sites(organisation_id)).await }, sites);
    Effect::new(move |_| {
        refresh();
        action.load(client::get(ABS_PLACES), places);
    });
    let save = move |details: Result<SiteDetails, ErrorCode>| match details {
        Err(code) => action.error.set(Some(code)),
        Ok(details) => {
            let id = edited.get_untracked().map(|site| site.id);
            let call = async move {
                match id {
                    Some(id) => client::put_empty(&abs_site(organisation_id, id), &details).await,
                    None => client::post_empty(&abs_sites(organisation_id), &details).await,
                }
            };
            action.run(call, move |()| {
                // Also gives a new, empty form.
                edited.set(None);
                refresh();
            });
        }
    };
    let set_active = move |id: Uuid, active: bool| {
        action.run(async move { client::put_empty(&abs_site_active(organisation_id, id), &Active { active }).await }, move |()| refresh());
    };
    let city_name = move |id: Uuid| places.with(|places| places.iter().flat_map(|places| &places.cities).find(|city| city.id == id).map(|city| city.name.clone()));
    let row = move |site: Site| {
        let Site { id, status, organisation_id, .. } = site;
        let kind = site.details.kind;
        let is_own = organisation_id.is_some();
        // An approved pickup point is shared, so only Sapotea changes it.
        let editable = can_manage && (is_own || status == SiteStatus::Pending);
        let is_active = status == SiteStatus::Active;
        let details = site.details.clone();
        view! {
            <li class="flex flex-wrap items-center gap-4">
                <span class="grow">
                    <strong>{details.name}</strong>
                    " - " {move || kind_name(i18n.get_locale(), kind)}
                    " - " {move || city_name(details.city_id)}
                    ", " {details.address}
                    {(!details.landmarks.is_empty()).then(|| format!(" ({})", details.landmarks))}
                </span>
                <span>{move || status_name(i18n.get_locale(), status)}</span>
                {editable.then(|| view! { <button on:click=move |_| edited.set(Some(site.clone()))>{t!(i18n, common.edit)}</button> })}
                {(can_manage && is_own).then(|| view! {
                    <button on:click=move |_| set_active(id, !is_active)>
                        {move || if is_active { td_string!(i18n.get_locale(), common.deactivate) } else { td_string!(i18n.get_locale(), common.activate) }}
                    </button>
                })}
            </li>
        }
    };
    let form = move || {
        // Without this, a saved form would keep its text.
        sites.track();
        let site = edited.get();
        let is_new = site.is_none();
        places.get().map(|places| {
            view! {
                <h2 class="mt-8 mb-4 text-xl">
                    {move || if is_new { td_string!(i18n.get_locale(), common.new_site) } else { td_string!(i18n.get_locale(), common.edit_site) }}
                </h2>
                {is_new.then(|| view! { <p class="mb-4">{t!(i18n, common.suggest_hint)}</p> })}
                <SiteForm
                    texts=Signal::derive(move || texts(i18n.get_locale()))
                    kind_name=move |kind| kind_name(i18n.get_locale(), kind)
                    places
                    kinds=SiteKind::iter().collect()
                    initial=site.map(|site| site.details)
                    pending=action.pending
                    on_submit=save
                />
            }
        })
    };
    view! {
        <ul class="my-4 flex max-w-3xl flex-col gap-4">
            {move || sites.get().map(|sites| match sites.is_empty() {
                true => view! { <li>{t!(i18n, common.no_site)}</li> }.into_any(),
                false => sites.into_iter().map(row).collect_view().into_any(),
            })}
        </ul>
        {can_manage.then_some(form)}
        <p role="alert">{move || action.error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
    }
}
