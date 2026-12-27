use crate::session::error_text;
use common::client;
use common::model::enums::{SiteKind, SiteStatus};
use common::model::error::ErrorCode;
use common::model::organisation::OrganisationSummary;
use common::model::places::Places;
use common::model::site::{Active, AdminSite, CarrierName, SiteDetails};
use common::routes::{ABS_ADMIN_ORGANISATIONS, ABS_ADMIN_SITES, ABS_PLACES, abs_admin_site, abs_admin_site_active, abs_carrier_site, abs_site_approval};
use leptos::prelude::*;
use ui::action::Action;
use ui::site::{SiteForm, SiteTexts};
use ui::style::INPUT;
use uuid::Uuid;

const TEXTS: SiteTexts = SiteTexts {
    kind: "Type",
    name: "Name",
    city: "City",
    address: "Address",
    landmarks: "Landmarks",
    phone: "Phone",
    save: "Save",
};

fn kind_name(kind: SiteKind) -> &'static str {
    match kind {
        SiteKind::Office => "Office",
        SiteKind::Warehouse => "Warehouse",
        SiteKind::Hub => "Hub",
        SiteKind::PickupPoint => "Pickup point",
    }
}

fn status_name(status: SiteStatus) -> &'static str {
    match status {
        SiteStatus::Pending => "Pending approval",
        SiteStatus::Active => "Active",
        SiteStatus::Inactive => "Inactive",
    }
}

/// The API lists the suggestions that wait for an answer first.
#[component]
pub fn SitesPage() -> impl IntoView {
    let action = Action::default();
    let sites = RwSignal::new(None::<Vec<AdminSite>>);
    let places = RwSignal::new(None::<Places>);
    let carriers = RwSignal::new(None::<Vec<OrganisationSummary>>);
    let edited = RwSignal::new(None::<AdminSite>);
    let refresh = move || action.load(client::get(ABS_ADMIN_SITES), sites);
    Effect::new(move |_| {
        refresh();
        action.load(client::get(ABS_PLACES), places);
        action.load(client::get(ABS_ADMIN_ORGANISATIONS), carriers);
    });
    // Shows the new version of a suggestion that changed before it was approved.
    Effect::new(move |_| {
        if action.error.get() == Some(ErrorCode::Outdated) {
            refresh();
        }
    });
    let save = move |details: Result<SiteDetails, ErrorCode>| match details {
        Err(code) => action.error.set(Some(code)),
        Ok(details) => {
            let id = edited.get_untracked().map(|entry| entry.site.id);
            let call = async move {
                match id {
                    Some(id) => client::put_empty(&abs_admin_site(id), &details).await,
                    None => client::post_empty(ABS_ADMIN_SITES, &details).await,
                }
            };
            action.run(call, move |()| {
                edited.set(None);
                refresh();
            });
        }
    };
    let row = move |entry: AdminSite| view! { <SiteRow entry action places carriers edited changed=move |()| refresh()/> };
    let form = move || {
        // Without this, a saved form would keep its text.
        sites.track();
        let initial = edited.get().map(|entry| entry.site.details);
        let title = if initial.is_some() { "Edit the pickup point" } else { "Add a pickup point" };
        places.get().map(|places| {
            view! {
                <h2 class="mt-8 mb-4 text-xl">{title}</h2>
                <SiteForm
                    texts=TEXTS
                    kind_name=|kind| kind_name(kind).to_owned()
                    places
                    kinds=vec![SiteKind::PickupPoint]
                    initial
                    pending=action.pending
                    on_submit=save
                />
            }
        })
    };
    view! {
        <h1 class="text-3xl">"Sites and pickup points"</h1>
        <p role="alert">{move || action.error.get().map(error_text)}</p>
        <ul class="my-4 flex max-w-4xl flex-col gap-4">{move || sites.get().map(|sites| sites.into_iter().map(row).collect_view())}</ul>
        {form}
    }
}

#[component]
fn SiteRow(
    entry: AdminSite,
    action: Action,
    places: RwSignal<Option<Places>>,
    carriers: RwSignal<Option<Vec<OrganisationSummary>>>,
    edited: RwSignal<Option<AdminSite>>,
    #[prop(into)] changed: Callback<()>,
) -> impl IntoView {
    let (id, status) = (entry.site.id, entry.site.status);
    let details = entry.site.details.clone();
    let city_id = details.city_id;
    let city = move || places.with(|places| places.iter().flat_map(|places| &places.cities).find(|city| city.id == city_id).map(|city| city.name.clone()));
    let is_pickup_point = details.kind == SiteKind::PickupPoint;
    let is_pending = status == SiteStatus::Pending;
    let is_active = status == SiteStatus::Active;
    let linked: Vec<Uuid> = entry.carriers.iter().map(|carrier| carrier.id).collect();
    let seen = details.clone();
    let approve = move |_| {
        let seen = seen.clone();
        action.run(async move { client::put_empty(&abs_site_approval(id), &seen).await }, move |()| changed.run(()));
    };
    let reject = move |_| {
        if window().confirm_with_message("Reject and delete this suggestion?").unwrap_or(false) {
            action.run(async move { client::delete(&abs_site_approval(id)).await }, move |()| changed.run(()));
        }
    };
    let toggle = move |_| {
        let request = Active { active: !is_active };
        action.run(async move { client::put_empty(&abs_admin_site_active(id), &request).await }, move |()| changed.run(()));
    };
    let link = move |carrier: Uuid| action.run(async move { client::put_empty(&abs_carrier_site(carrier, id), &()).await }, move |()| changed.run(()));
    let unlink = move |carrier: Uuid| action.run(async move { client::delete(&abs_carrier_site(carrier, id)).await }, move |()| changed.run(()));
    let can_link = is_pickup_point && !is_pending;
    let carrier_item = move |carrier: CarrierName| {
        view! {
            <span class="rounded border border-ink/30 px-2">
                {carrier.name}
                {can_link.then(|| view! { " " <button title="Unlink" on:click=move |_| unlink(carrier.id)>"×"</button> })}
            </span>
        }
    };
    let others = move || {
        let carriers = carriers.get().unwrap_or_default().into_iter().filter(|carrier| !linked.contains(&carrier.id));
        carriers.map(|carrier| view! { <option value=carrier.id.to_string()>{carrier.name}</option> }).collect_view()
    };
    let names = entry.carriers.clone();
    view! {
        <li class="flex flex-wrap items-center gap-4">
            <span class="grow">
                <strong>{details.name}</strong>
                {format!(" - {} - ", kind_name(details.kind))} {city} ", " {details.address}
                {(!details.landmarks.is_empty()).then(|| format!(" ({})", details.landmarks))}
            </span>
            <span>{status_name(status)}</span>
            {names.into_iter().map(carrier_item).collect_view()}
            {can_link.then(|| view! {
                <select class=INPUT on:change:target=move |event| {
                    if let Ok(carrier) = event.target().value().parse() {
                        link(carrier);
                    }
                }>
                    <option value="">"Link a carrier"</option>
                    {others}
                </select>
            })}
            {is_pickup_point.then(|| view! { <button on:click=move |_| edited.set(Some(entry.clone()))>"Edit"</button> })}
            {is_pending.then(|| view! {
                <button on:click=approve>"Approve"</button>
                <button on:click=reject>"Reject"</button>
            })}
            {can_link.then(|| view! { <button on:click=toggle>{if is_active { "Deactivate" } else { "Activate" }}</button> })}
        </li>
    }
}
