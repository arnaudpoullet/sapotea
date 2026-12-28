//! Flights and vessels: which parcels they carry, when they leave and when they arrive.

use crate::deliveries::{hold_name, shipping_name};
use crate::i18n::{Locale, t, td_string, use_i18n};
use crate::organisations::organisation_page;
use crate::parcels::reference_link;
use crate::session::error_text;
use crate::zones::mode_name;
use common::client;
use common::model::access::Permission;
use common::model::enums::{ExpeditionStatus, OrganisationKind, TransportMode};
use common::model::error::ErrorCode;
use common::model::expedition::{Expedition, ExpeditionContent, ExpeditionDetails, ExpeditionParcel};
use common::model::places::{Country, Places};
use common::routes::{ABS_PLACES, BACKOFFICE_MOUNT, abs_expedition, abs_expedition_arrival, abs_expedition_departure, abs_expedition_parcel, abs_expeditions};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos_router::components::A;
use ui::action::Action;
use ui::style::{BUTTON, INPUT, LINK};
use ui::time::{minute_text, parse_minute};
use uuid::Uuid;

const LABEL: &str = "flex flex-col gap-1";
const CARD: &str = "flex max-w-3xl flex-col gap-2 rounded border border-ink/30 p-4";

fn status_name(locale: Locale, status: ExpeditionStatus) -> &'static str {
    match status {
        ExpeditionStatus::Planned => td_string!(locale, transport.planned),
        ExpeditionStatus::Departed => td_string!(locale, transport.departed),
        ExpeditionStatus::Arrived => td_string!(locale, transport.arrived),
    }
}

pub fn transport_name(locale: Locale, mode: TransportMode) -> &'static str {
    match mode {
        TransportMode::Air => td_string!(locale, rates.air),
        TransportMode::Sea => td_string!(locale, rates.sea),
    }
}

/// What a `datetime-local` field holds.
fn field_text(at: i64) -> String {
    minute_text(at).replace(' ', "T")
}

#[derive(Clone, Copy)]
struct Work {
    organisation_id: Uuid,
    action: Action,
    list: RwSignal<Option<Vec<Expedition>>>,
    places: RwSignal<Option<Places>>,
    /// The one that is open.
    content: RwSignal<Option<ExpeditionContent>>,
}

impl Work {
    fn reload(self) {
        self.action.load(async move { client::get(&abs_expeditions(self.organisation_id)).await }, self.list);
    }

    fn open(self, id: Uuid) {
        self.action.load(async move { client::get(&abs_expedition(self.organisation_id, id)).await }, self.content);
    }

    fn done(self, id: Uuid) {
        self.reload();
        self.open(id);
    }
}

#[component]
pub fn ExpeditionsPage() -> impl IntoView {
    organisation_page(|membership| {
        let shown = membership.kind == OrganisationKind::Carrier && membership.allows(Permission::TransportManage);
        shown.then(|| view! { <Expeditions organisation_id=membership.organisation_id/> })
    })
}

#[component]
fn Expeditions(organisation_id: Uuid) -> impl IntoView {
    let i18n = use_i18n();
    let work = Work {
        organisation_id,
        action: Action::default(),
        list: RwSignal::new(None),
        places: RwSignal::new(None),
        content: RwSignal::new(None),
    };
    Effect::new(move |_| {
        work.action.load(client::get(ABS_PLACES), work.places);
        work.reload();
    });
    let row = move |expedition: Expedition| {
        let id = expedition.id;
        let details = expedition.details;
        view! {
            <li class=CARD>
                <h3 class="font-bold">{details.reference} " - " {details.origin} " → " {details.destination} " - " {move || transport_name(i18n.get_locale(), details.mode)}</h3>
                <p>{move || status_name(i18n.get_locale(), expedition.status)} " - " {minute_text(details.departs_at)} " → " {minute_text(details.arrives_at)}</p>
                <button class=format!("{BUTTON} self-start") on:click=move |_| work.open(id)>{t!(i18n, transport.parcels)} " (" {expedition.parcels} ")"</button>
            </li>
        }
    };
    let list = move || {
        view! {
            <h2 class="my-4 text-xl">{t!(i18n, transport.expeditions)}</h2>
            <details class="my-4">
                <summary>{t!(i18n, transport.plan)}</summary>
                <PlanForm work/>
            </details>
            <ul class="flex flex-col gap-4">{move || work.list.get().unwrap_or_default().into_iter().map(row).collect_view()}</ul>
            <Show when=move || work.list.with(|list| list.as_ref().is_some_and(Vec::is_empty))><p>{t!(i18n, transport.no_expedition)}</p></Show>
        }
    };
    view! {
        <p role="alert">{move || work.action.error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
        {move || match work.content.get() {
            Some(content) => view! { <Content content work/> }.into_any(),
            None => list().into_any(),
        }}
    }
}

#[component]
fn PlanForm(work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let mode = RwSignal::new(TransportMode::Air);
    let field = || RwSignal::new(String::new());
    let (origin, destination, reference, departs, arrives) = (field(), field(), field(), field(), field());
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let read = || {
            Some(ExpeditionDetails {
                mode: mode.get_untracked(),
                origin: origin.get_untracked(),
                destination: destination.get_untracked(),
                reference: reference.get_untracked(),
                departs_at: parse_minute(&departs.get_untracked())?,
                arrives_at: parse_minute(&arrives.get_untracked())?,
            })
        };
        let details = read().filter(ExpeditionDetails::is_valid).ok_or(ErrorCode::InvalidValue);
        let call = async move { client::post::<Uuid>(&abs_expeditions(work.organisation_id), &details?).await };
        work.action.run(call, move |id| work.done(id));
    };
    let countries = move |is_there: fn(&Country) -> bool| {
        move || {
            let locale = i18n.get_locale();
            let option = move |country: Country| {
                let name = match locale {
                    Locale::fr => country.name_fr,
                    Locale::en => country.name_en,
                };
                view! { <option value=country.code>{name}</option> }
            };
            work.places.get().map(|places| places.countries.into_iter().filter(is_there).map(option).collect_view())
        }
    };
    let choice = move |choice: TransportMode| {
        view! { <label><input type="radio" name="mode" prop:checked=move || mode.get() == choice on:change=move |_| mode.set(choice)/> " " {move || transport_name(i18n.get_locale(), choice)}</label> }
    };
    view! {
        <form class="my-4 flex max-w-3xl flex-wrap items-end gap-4" on:submit=submit>
            <fieldset class="flex w-full gap-4"><legend>{t!(i18n, transport.mode)}</legend>{choice(TransportMode::Air)} {choice(TransportMode::Sea)}</fieldset>
            <label class=LABEL>{t!(i18n, transport.origin)}
                <select class=INPUT required bind:value=origin><option value="">"-"</option>{countries(|country| country.origin)}</select>
            </label>
            <label class=LABEL>{t!(i18n, transport.destination)}
                <select class=INPUT required bind:value=destination><option value="">"-"</option>{countries(|country| country.destination)}</select>
            </label>
            <label class=LABEL>{t!(i18n, transport.reference)} <input class=INPUT required maxlength="100" bind:value=reference/></label>
            <label class=LABEL>{t!(i18n, transport.departs)} <input class=INPUT required type="datetime-local" bind:value=departs/></label>
            <label class=LABEL>{t!(i18n, transport.arrives)} <input class=INPUT required type="datetime-local" bind:value=arrives/></label>
            <button class=BUTTON disabled=move || work.action.pending.get()>{t!(i18n, transport.create)}</button>
        </form>
    }
}

#[component]
fn ParcelText(parcel: ExpeditionParcel, organisation_id: Uuid) -> impl IntoView {
    let i18n = use_i18n();
    view! {
        <span class="grow">
            {reference_link(organisation_id, &parcel.reference)} " - " {parcel.product} " × " {parcel.quantity} {parcel.weight_g.map(|grams| format!(" - {} kg", crate::catalogue::kilograms(grams)))}
            <br/>
            {parcel.city} " - " {move || mode_name(i18n.get_locale(), parcel.delivery_mode)} {parcel.status.map(|status| view! { " - " {move || shipping_name(i18n.get_locale(), status)} })}
            {parcel.hold.map(|hold| view! { <strong class="block">{move || hold_name(i18n.get_locale(), hold)}</strong> })}
        </span>
    }
}

#[component]
fn Content(content: ExpeditionContent, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let ExpeditionContent { expedition, parcels, candidates } = content;
    let organisation_id = work.organisation_id;
    let (id, status) = (expedition.id, expedition.status);
    let details = StoredValue::new(expedition.details);
    let is_planned = status == ExpeditionStatus::Planned;
    let is_blocked = parcels.is_empty() || parcels.iter().any(|parcel| parcel.hold.is_some());
    let put_in = move |item_id: Uuid| {
        let call = async move { client::put_empty(&abs_expedition_parcel(organisation_id, id, item_id), &()).await };
        work.action.run(call, move |()| work.done(id));
    };
    let take_out = move |item_id: Uuid| {
        let call = async move { client::delete(&abs_expedition_parcel(organisation_id, id, item_id)).await };
        work.action.run(call, move |()| work.done(id));
    };
    let advance = move |path: String, question: String| {
        if window().confirm_with_message(&question).unwrap_or(false) {
            work.action.run(async move { client::post_empty(&path, &()).await }, move |()| work.done(id));
        }
    };
    let depart = move |_| {
        advance(
            abs_expedition_departure(organisation_id, id),
            td_string!(i18n.get_locale_untracked(), transport.confirm_departure).to_string(),
        )
    };
    let arrive = move |_| {
        advance(
            abs_expedition_arrival(organisation_id, id),
            td_string!(i18n.get_locale_untracked(), transport.confirm_arrival).to_string(),
        )
    };
    let inside = move |parcel: ExpeditionParcel| {
        let item_id = parcel.item_id;
        view! {
            <li class="flex max-w-3xl flex-wrap items-center gap-4 border-t border-ink/30 py-2">
                <ParcelText parcel organisation_id/>
                <A href=format!("{BACKOFFICE_MOUNT}/organisations/{organisation_id}/labels/{item_id}") attr:class=LINK>{t!(i18n, transport.label)}</A>
                {is_planned.then(|| view! { <button class="underline" disabled=move || work.action.pending.get() on:click=move |_| take_out(item_id)>{t!(i18n, transport.take_out)}</button> })}
            </li>
        }
    };
    let outside = move |parcel: ExpeditionParcel| {
        let item_id = parcel.item_id;
        let is_held = parcel.hold.is_some();
        view! {
            <li class="flex max-w-3xl flex-wrap items-center gap-4 border-t border-ink/30 py-2">
                <ParcelText parcel organisation_id/>
                {(!is_held).then(|| view! { <button class=BUTTON disabled=move || work.action.pending.get() on:click=move |_| put_in(item_id)>{t!(i18n, transport.put_in)}</button> })}
            </li>
        }
    };
    let none = parcels.is_empty().then(|| view! { <p>{t!(i18n, transport.empty)}</p> });
    let nothing_waits = candidates.is_empty().then(|| view! { <p>{t!(i18n, transport.no_candidate)}</p> });
    view! {
        <button class="my-4 underline" on:click=move |_| { work.action.error.set(None); work.content.set(None); }>{t!(i18n, transport.all)}</button>
        <h2 class="text-xl">{details.with_value(|details| format!("{} - {} → {}", details.reference, details.origin, details.destination))}</h2>
        <p>{move || status_name(i18n.get_locale(), status)} " - " {details.with_value(|details| format!("{} → {}", minute_text(details.departs_at), minute_text(details.arrives_at)))}</p>
        {is_planned.then(|| view! {
            <details class="my-4"><summary>{t!(i18n, transport.change)}</summary><ChangeForm id details work/></details>
        })}
        <h3 class="mt-4 font-bold">{t!(i18n, transport.parcels)}</h3>
        <ul>{parcels.into_iter().map(inside).collect_view()}</ul>
        {none}
        {match status {
            ExpeditionStatus::Planned => view! {
                <button class=format!("{BUTTON} my-4") disabled=move || is_blocked || work.action.pending.get() on:click=depart>{t!(i18n, transport.depart)}</button>
                <h3 class="mt-4 font-bold">{t!(i18n, transport.candidates)}</h3>
                <ul>{candidates.into_iter().map(outside).collect_view()}</ul>
                {nothing_waits}
            }.into_any(),
            ExpeditionStatus::Departed => view! { <button class=format!("{BUTTON} my-4") disabled=move || work.action.pending.get() on:click=arrive>{t!(i18n, transport.arrive)}</button> }.into_any(),
            ExpeditionStatus::Arrived => ().into_any(),
        }}
    }
}

/// The reference and the dates. The rest decides which parcels fit.
#[component]
fn ChangeForm(id: Uuid, details: StoredValue<ExpeditionDetails>, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let initial = details.get_value();
    let reference = RwSignal::new(initial.reference);
    let departs = RwSignal::new(field_text(initial.departs_at));
    let arrives = RwSignal::new(field_text(initial.arrives_at));
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let read = || {
            Some(ExpeditionDetails {
                reference: reference.get_untracked(),
                departs_at: parse_minute(&departs.get_untracked())?,
                arrives_at: parse_minute(&arrives.get_untracked())?,
                ..details.get_value()
            })
        };
        let changed = read().filter(ExpeditionDetails::is_valid).ok_or(ErrorCode::InvalidValue);
        let call = async move { client::put_empty(&abs_expedition(work.organisation_id, id), &changed?).await };
        work.action.run(call, move |()| work.done(id));
    };
    view! {
        <form class="my-4 flex max-w-3xl flex-wrap items-end gap-4" on:submit=submit>
            <label class=LABEL>{t!(i18n, transport.reference)} <input class=INPUT required maxlength="100" bind:value=reference/></label>
            <label class=LABEL>{t!(i18n, transport.departs)} <input class=INPUT required type="datetime-local" bind:value=departs/></label>
            <label class=LABEL>{t!(i18n, transport.arrives)} <input class=INPUT required type="datetime-local" bind:value=arrives/></label>
            <button class=BUTTON disabled=move || work.action.pending.get()>{t!(i18n, common.save)}</button>
        </form>
    }
}
