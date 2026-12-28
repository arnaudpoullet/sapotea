//! What a carrier's staff do with the parcels that shoppers send. Often on a phone, parcel in hand.

use crate::catalogue::{goods_name, goods_options, grams, kilograms, size_name, size_options};
use crate::deliveries::shipping_name;
use crate::i18n::{Locale, t, td_string, use_i18n};
use crate::organisations::organisation_page;
use crate::session::error_text;
use crate::zones::mode_name;
use common::client;
use common::format::{duration, money};
use common::model::access::Permission;
use common::model::enums::{DifferenceStatus, InboundStatus, OrganisationKind, ParcelStatus, ProblemKind, ShippingStatus, SiteKind, SiteStatus, TransportMode};
use common::model::error::ErrorCode;
use common::model::parcel::{Arrival, CarrierParcel, Contents, Inbound, NewProblem, ParcelCheck, ParcelView, Problem, is_valid_note};
use common::model::places::Places;
use common::model::pricing::Catalogue;
use common::model::site::Site;
use common::routes::{ABS_CATALOGUE, ABS_PLACES, BACKOFFICE_MOUNT, abs_parcel_arrival, abs_parcel_check, abs_parcel_problem, abs_parcels, abs_sites};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos_router::components::A;
use leptos_router::hooks::use_query_map;
use strum::IntoEnumIterator;
use ui::action::Action;
use ui::style::{BUTTON, INPUT, LINK};
use ui::time::now;
use uuid::Uuid;

const QUERY_REFERENCE: &str = "reference";
const LABEL: &str = "flex flex-col gap-1";
const FORM: &str = "flex flex-col gap-4 border-t border-ink/30 pt-4";

pub fn status_name(locale: Locale, status: ParcelStatus) -> &'static str {
    match status {
        ParcelStatus::Created => td_string!(locale, parcels.created),
        ParcelStatus::AwaitingReception => td_string!(locale, parcels.awaiting_reception),
        ParcelStatus::DeliveredToWarehouse => td_string!(locale, parcels.delivered_to_warehouse),
        ParcelStatus::Received => td_string!(locale, parcels.received),
    }
}

pub fn problem_name(locale: Locale, kind: ProblemKind) -> &'static str {
    match kind {
        ProblemKind::WrongItem => td_string!(locale, parcels.wrong_item),
        ProblemKind::Damaged => td_string!(locale, parcels.damaged),
        ProblemKind::Lost => td_string!(locale, parcels.lost),
    }
}

fn inbound_name(locale: Locale, status: InboundStatus) -> &'static str {
    match status {
        InboundStatus::Waiting => td_string!(locale, parcels.inbound_waiting),
        InboundStatus::Moving => td_string!(locale, parcels.inbound_moving),
        InboundStatus::Delivered => td_string!(locale, parcels.inbound_delivered),
        InboundStatus::Problem => td_string!(locale, parcels.inbound_problem),
    }
}

fn view_name(locale: Locale, view: ParcelView) -> &'static str {
    match view {
        ParcelView::Expected => td_string!(locale, parcels.view_expected),
        ParcelView::Received => td_string!(locale, parcels.view_received),
        ParcelView::Problem => td_string!(locale, parcels.view_problem),
        ParcelView::ToPay => td_string!(locale, parcels.view_to_pay),
    }
}

/// Opens the parcels page on this one, wherever it is.
pub fn reference_link(organisation_id: Uuid, reference: &str) -> impl IntoView + use<> {
    let reference = reference.to_owned();
    let href = format!("{BACKOFFICE_MOUNT}/organisations/{organisation_id}/parcels?{QUERY_REFERENCE}={reference}");
    view! { <A href attr:class=LINK>{reference}</A> }
}

/// The store's tracking link and what its delivery company says.
#[component]
pub fn InboundLine(inbound: Inbound) -> impl IntoView {
    let i18n = use_i18n();
    let Inbound {
        url,
        number,
        carrier,
        status,
        followed,
    } = inbound;
    let number = number.unwrap_or_else(|| "-".into());
    view! {
        <p>
            {t!(i18n, parcels.tracking)} " " {carrier.map(|carrier| format!("{carrier}, "))}
            {match url {
                Some(url) => view! { <a class=LINK href=url target="_blank" rel="noopener noreferrer external">{number}</a> }.into_any(),
                None => number.into_any(),
            }}
            {followed.then(|| view! { " - " {move || inbound_name(i18n.get_locale(), status)} })}
        </p>
    }
}

#[component]
pub fn ProblemLine(problem: Problem) -> impl IntoView {
    let i18n = use_i18n();
    view! { <p class="whitespace-pre-line font-bold">{move || problem_name(i18n.get_locale(), problem.kind)} ": " {problem.note}</p> }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    Arrival(Uuid),
    Check(Uuid),
    Problem(Uuid),
}

#[derive(Clone, Copy)]
struct Work {
    organisation_id: Uuid,
    can_check: bool,
    can_ship: bool,
    action: Action,
    shown: RwSignal<ParcelView>,
    search: RwSignal<String>,
    page: RwSignal<i64>,
    parcels: RwSignal<Option<Vec<CarrierParcel>>>,
    catalogue: RwSignal<Option<Catalogue>>,
    places: RwSignal<Option<Places>>,
    sites: RwSignal<Option<Vec<Site>>>,
    open: RwSignal<Option<Open>>,
}

impl Work {
    fn reload(self) {
        let path = abs_parcels(self.organisation_id, self.shown.get_untracked(), &self.search.get_untracked(), self.page.get_untracked());
        self.action.load(async move { client::get(&path).await }, self.parcels);
    }

    fn done(self) {
        self.open.set(None);
        self.reload();
    }

    /// Where a parcel from this country can be, for this member.
    fn sites_in(self, country: &str) -> Vec<Site> {
        let cities = self.places.get().map(|places| places.cities).unwrap_or_default();
        let is_there = |site: &Site| cities.iter().any(|city| city.id == site.details.city_id && city.country == country);
        let receives = |site: &Site| site.status == SiteStatus::Active && matches!(site.details.kind, SiteKind::Office | SiteKind::Warehouse);
        self.sites.get().unwrap_or_default().into_iter().filter(|site| receives(site) && is_there(site)).collect()
    }
}

#[component]
pub fn ParcelsPage() -> impl IntoView {
    organisation_page(|membership| {
        let shown = membership.kind == OrganisationKind::Carrier && membership.allows(Permission::ParcelsView);
        shown.then(|| view! { <Parcels organisation_id=membership.organisation_id can_check=membership.allows(Permission::ParcelsCheck) can_ship=membership.allows(Permission::TransportManage)/> })
    })
}

#[component]
fn Parcels(organisation_id: Uuid, can_check: bool, can_ship: bool) -> impl IntoView {
    let i18n = use_i18n();
    let reference = use_query_map().with_untracked(|query| query.get(QUERY_REFERENCE)).unwrap_or_default();
    let work = Work {
        organisation_id,
        can_check,
        can_ship,
        action: Action::default(),
        shown: RwSignal::new(if reference.is_empty() { ParcelView::Expected } else { ParcelView::Received }),
        search: RwSignal::new(reference),
        page: RwSignal::new(0),
        parcels: RwSignal::new(None),
        catalogue: RwSignal::new(None),
        places: RwSignal::new(None),
        sites: RwSignal::new(None),
        open: RwSignal::new(None),
    };
    Effect::new(move |_| {
        work.action.load(client::get(ABS_CATALOGUE), work.catalogue);
        work.action.load(client::get(ABS_PLACES), work.places);
        work.action.load(async move { client::get(&abs_sites(organisation_id)).await }, work.sites);
        work.reload();
    });
    let turn = move |pages: i64| {
        work.page.update(|page| *page += pages);
        work.done();
    };
    let restart = move || {
        work.page.set(0);
        work.done();
    };
    let tab = move |view: ParcelView| {
        let is_shown = move || work.shown.get() == view;
        let class = move || if is_shown() { BUTTON } else { "rounded border border-ink/30 px-4 py-2" };
        let choose = move |_| {
            work.shown.set(view);
            restart();
        };
        view! { <button type="button" class=class aria-pressed=move || is_shown().to_string() on:click=choose>{move || view_name(i18n.get_locale(), view)}</button> }
    };
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        restart();
    };
    let is_empty = move || work.parcels.with(|list| list.as_ref().is_some_and(Vec::is_empty));
    view! {
        <h2 class="my-4 text-xl">{t!(i18n, parcels.title)}</h2>
        <div class="flex flex-wrap gap-2">{ParcelView::iter().map(tab).collect_view()}</div>
        <form class="my-4 flex flex-wrap items-end gap-4" on:submit=submit>
            <label class=LABEL>{t!(i18n, parcels.search)} <input class=INPUT placeholder="FRSN-7K2M9Q" autocapitalize="characters" bind:value=work.search/></label>
            <button class=BUTTON>{t!(i18n, parcels.find)}</button>
        </form>
        <Show when=move || work.open.get().is_none()><p role="alert">{move || work.action.error.get().map(|code| error_text(i18n.get_locale(), code))}</p></Show>
        <ul class="flex flex-col gap-4">{move || work.parcels.get().unwrap_or_default().into_iter().map(|parcel| view! { <ParcelCard parcel work/> }).collect_view()}</ul>
        <Show when=is_empty><p>{t!(i18n, parcels.none)}</p></Show>
        <div class="my-4 flex gap-4">
            <button class="underline disabled:opacity-50" disabled=move || work.page.get() == 0 on:click=move |_| turn(-1)>{t!(i18n, parcels.previous)}</button>
            <button class="underline disabled:opacity-50" disabled=is_empty on:click=move |_| turn(1)>{t!(i18n, parcels.next)}</button>
        </div>
    }
}

/// The type, size and weight, once the catalogue is here.
fn contents_text(work: Work, locale: Locale, contents: Contents) -> Option<String> {
    let catalogue = work.catalogue.get()?;
    let goods = catalogue.goods_types.iter().find(|goods| goods.id == contents.goods_type_id)?;
    let size = catalogue.package_sizes.iter().find(|size| size.id == contents.package_size_id)?;
    Some(format!("{}, {} kg, {}", goods_name(locale, goods), kilograms(contents.weight_g), size_name(locale, size)))
}

#[component]
fn ParcelCard(parcel: CarrierParcel, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let CarrierParcel {
        id,
        status,
        since,
        announced,
        checked,
        site_id,
        mode,
        delivery_mode,
        shipping,
        ..
    } = parcel;
    let has_left = shipping.is_some_and(|status| status > ShippingStatus::Packing);
    let country = StoredValue::new(parcel.country);
    let transport = move || match mode {
        TransportMode::Air => td_string!(i18n.get_locale(), rates.air),
        TransportMode::Sea => td_string!(i18n.get_locale(), rates.sea),
    };
    let site_name = move || {
        work.sites
            .with(|sites| sites.iter().flatten().find(|site| Some(site.id) == site_id).map(|site| format!(" - {}", site.details.name)))
    };
    let waiting = move || duration(now() - since, td_string!(i18n.get_locale(), shopper.day));
    let form = move || match work.open.get() {
        Some(Open::Arrival(open)) if open == id => view! { <ArrivalForm id country work/> }.into_any(),
        // Its options need the catalogue.
        Some(Open::Check(open)) if open == id && work.catalogue.with(Option::is_some) => view! { <CheckForm id country site_id initial=checked.unwrap_or(announced) work/> }.into_any(),
        Some(Open::Problem(open)) if open == id => view! { <ProblemForm id country site_id is_received=status == ParcelStatus::Received has_left work/> }.into_any(),
        _ => ().into_any(),
    };
    let has_arrived = status >= ParcelStatus::DeliveredToWarehouse && site_id.is_some();
    let buttons = work.can_check.then(|| {
        view! {
            <Show when=move || !matches!(work.open.get(), Some(Open::Arrival(open) | Open::Check(open) | Open::Problem(open)) if open == id)>
                <div class="flex flex-wrap gap-4">
                    {shipping.is_none().then(|| view! { <button class=BUTTON on:click=move |_| work.open.set(Some(Open::Check(id)))>
                        {move || if status == ParcelStatus::Received { td_string!(i18n.get_locale(), parcels.check_again) } else { td_string!(i18n.get_locale(), parcels.check) }}
                    </button> })}
                    {(!has_arrived).then(|| view! { <button class="underline" on:click=move |_| work.open.set(Some(Open::Arrival(id)))>{t!(i18n, parcels.arrived)}</button> })}
                    <button class="underline" on:click=move |_| work.open.set(Some(Open::Problem(id)))>{t!(i18n, parcels.report)}</button>
                </div>
            </Show>
        }
    });
    view! {
        <li class="flex max-w-3xl flex-col gap-2 rounded border border-ink/30 p-4">
            <h3 class="font-bold">{parcel.reference} " - " {parcel.product} " × " {parcel.quantity}</h3>
            <p>{move || status_name(i18n.get_locale(), status)} {site_name} " - " {waiting}</p>
            {parcel.problem.map(|problem| view! { <ProblemLine problem/> })}
            <p>{parcel.store} " - " <a class=LINK href=parcel.url target="_blank" rel="noopener noreferrer external">{t!(i18n, shopper.see_product)}</a></p>
            {(!parcel.variant.is_empty()).then(|| view! { <p>{parcel.variant}</p> })}
            <p>{parcel.city} " - " {move || mode_name(i18n.get_locale(), delivery_mode)} " - " {transport}</p>
            {parcel.inbound.map(|inbound| view! { <InboundLine inbound/> })}
            <p>{t!(i18n, parcels.announced)} " " {move || contents_text(work, i18n.get_locale(), announced)}</p>
            {checked.map(|checked| view! { <p>{t!(i18n, parcels.checked)} " " {move || contents_text(work, i18n.get_locale(), checked)}</p> })}
            {parcel.difference.map(|difference| {
                let text = move || match difference.status {
                    DifferenceStatus::Due => td_string!(i18n.get_locale(), parcels.difference_due),
                    DifferenceStatus::Paid => td_string!(i18n.get_locale(), parcels.difference_paid),
                    _ => td_string!(i18n.get_locale(), parcels.difference_absorbed),
                };
                view! { <p>{text} " " {money(difference.amount, &difference.currency)}</p> }
            })}
            {shipping.map(|status| view! { <p>{move || shipping_name(i18n.get_locale(), status)}</p> })}
            {(work.can_ship && status == ParcelStatus::Received).then(|| view! { <A href=format!("{BACKOFFICE_MOUNT}/organisations/{}/labels/{id}", work.organisation_id) attr:class=format!("{LINK} self-start")>{t!(i18n, transport.label)}</A> })}
            {buttons}
            {form}
        </li>
    }
}

/// Chooses a site, already the right one if there is only one.
#[component]
fn SiteField(country: StoredValue<String>, chosen: RwSignal<String>, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let sites = Memo::new(move |_| {
        let sites = country.with_value(|country| work.sites_in(country));
        sites.into_iter().map(|site| (site.id.to_string(), site.details.name)).collect::<Vec<_>>()
    });
    Effect::new(move |_| {
        if let [(id, _)] = &sites.get()[..]
            && chosen.with_untracked(String::is_empty)
        {
            chosen.set(id.clone());
        }
    });
    let options = move || {
        let option = |(id, name): (String, String)| view! { <option value=id.clone() selected=move || chosen.with(|chosen| *chosen == id)>{name}</option> };
        sites.get().into_iter().map(option).collect_view()
    };
    view! {
        <label class=LABEL>{t!(i18n, parcels.site)}
            <select class=INPUT required on:change:target=move |event| chosen.set(event.target().value())><option value="">"-"</option>{options}</select>
        </label>
        <Show when=move || work.sites.with(Option::is_some) && work.places.with(Option::is_some) && sites.with(Vec::is_empty)><p>{t!(i18n, parcels.no_site)}</p></Show>
    }
}

/// The error and the buttons that end every form.
#[component]
fn FormEnd(work: Work, #[prop(into)] label: Signal<&'static str>) -> impl IntoView {
    let i18n = use_i18n();
    view! {
        <p role="alert">{move || work.action.error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
        <div class="flex gap-4">
            <button class=BUTTON disabled=move || work.action.pending.get()>{label}</button>
            <button type="button" on:click=move |_| { work.action.error.set(None); work.open.set(None); }>{t!(i18n, shopper.back)}</button>
        </div>
    }
}

fn site_text(site_id: Option<Uuid>) -> RwSignal<String> {
    RwSignal::new(site_id.map(|id| id.to_string()).unwrap_or_default())
}

#[component]
fn ArrivalForm(id: Uuid, country: StoredValue<String>, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let site = site_text(None);
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let arrival = site.get_untracked().parse().map(|site_id| Arrival { site_id }).map_err(|_| ErrorCode::InvalidValue);
        let call = async move { client::post_empty(&abs_parcel_arrival(work.organisation_id, id), &arrival?).await };
        work.action.run(call, move |()| work.done());
    };
    view! {
        <form class=FORM on:submit=submit>
            <p>{t!(i18n, parcels.arrived_hint)}</p>
            <SiteField country chosen=site work/>
            <FormEnd work label=Signal::derive(move || td_string!(i18n.get_locale(), parcels.arrived))/>
        </form>
    }
}

#[component]
fn CheckForm(id: Uuid, country: StoredValue<String>, site_id: Option<Uuid>, initial: Contents, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let site = site_text(site_id);
    let goods = RwSignal::new(initial.goods_type_id.to_string());
    let size = RwSignal::new(initial.package_size_id.to_string());
    // Never filled in: someone has to weigh the parcel.
    let weight = RwSignal::new(String::new());
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let read = || {
            let contents = Contents {
                goods_type_id: goods.get_untracked().parse().ok()?,
                package_size_id: size.get_untracked().parse().ok()?,
                weight_g: grams(&weight.get_untracked())?,
            };
            Some(ParcelCheck {
                site_id: site.get_untracked().parse().ok()?,
                contents,
            })
        };
        let check = read().ok_or(ErrorCode::InvalidValue);
        let call = async move { client::post_empty(&abs_parcel_check(work.organisation_id, id), &check?).await };
        work.action.run(call, move |()| work.done());
    };
    // Read once: a change of language must not forget what was chosen.
    let options = move |of: fn(Locale, &Catalogue, Option<Uuid>) -> AnyView, chosen: RwSignal<String>| {
        move || {
            let chosen = chosen.get_untracked().parse().ok();
            work.catalogue.with(|catalogue| catalogue.as_ref().map(|catalogue| of(i18n.get_locale(), catalogue, chosen)))
        }
    };
    view! {
        <form class=FORM on:submit=submit>
            <p>{t!(i18n, parcels.check_hint)}</p>
            <SiteField country chosen=site work/>
            <label class=LABEL>{t!(i18n, parcels.weight)} <input class=INPUT required inputmode="decimal" bind:value=weight/></label>
            <label class=LABEL>{t!(i18n, shopper.goods)}
                <select class=INPUT required on:change:target=move |event| goods.set(event.target().value())>{options(|locale, catalogue, chosen| goods_options(locale, catalogue, chosen).into_any(), goods)}</select>
            </label>
            <label class=LABEL>{t!(i18n, shopper.size)}
                <select class=INPUT required on:change:target=move |event| size.set(event.target().value())>{options(|locale, catalogue, chosen| size_options(locale, catalogue, chosen).into_any(), size)}</select>
            </label>
            <FormEnd work label=Signal::derive(move || td_string!(i18n.get_locale(), parcels.all_good))/>
        </form>
    }
}

#[component]
fn ProblemForm(id: Uuid, country: StoredValue<String>, site_id: Option<Uuid>, is_received: bool, has_left: bool, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let site = site_text(site_id);
    let note = RwSignal::new(String::new());
    // A checked parcel held the right item.
    let kinds: Vec<ProblemKind> = ProblemKind::iter().filter(|kind| !(is_received && *kind == ProblemKind::WrongItem)).collect();
    let kind = RwSignal::new(kinds[0]);
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let kind = kind.get_untracked();
        let note = note.get_untracked();
        // On its way, no warehouse has it.
        let has_site = kind != ProblemKind::Lost && !has_left;
        let site_id = site.get_untracked().parse().ok().filter(|_| has_site);
        let is_complete = is_valid_note(&note) && (site_id.is_some() || !has_site);
        let problem = is_complete.then_some(NewProblem { kind, note, site_id }).ok_or(ErrorCode::InvalidValue);
        let call = async move { client::post_empty(&abs_parcel_problem(work.organisation_id, id), &problem?).await };
        work.action.run(call, move |()| work.done());
    };
    let choice = move |choice: ProblemKind| {
        view! {
            <label><input type="radio" name="kind" prop:checked=move || kind.get() == choice on:change=move |_| kind.set(choice)/> " " {move || problem_name(i18n.get_locale(), choice)}</label>
        }
    };
    view! {
        <form class=FORM on:submit=submit>
            <fieldset class="flex flex-wrap gap-4"><legend>{t!(i18n, parcels.report)}</legend>{kinds.into_iter().map(choice).collect_view()}</fieldset>
            <Show when=move || kind.get() != ProblemKind::Lost && !has_left><SiteField country chosen=site work/></Show>
            <label class=LABEL>{t!(i18n, parcels.note)}
                <textarea class=INPUT required maxlength="500" rows="3" bind:value=note></textarea>
                <small>{if is_received { t!(i18n, transport.problem_hint).into_any() } else { t!(i18n, parcels.note_hint).into_any() }}</small>
            </label>
            <FormEnd work label=Signal::derive(move || if is_received { td_string!(i18n.get_locale(), transport.report) } else { td_string!(i18n.get_locale(), parcels.send_report) })/>
        </form>
    }
}
