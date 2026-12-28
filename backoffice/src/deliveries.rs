//! Parcels in the destination country: for whoever organises, for couriers and for pickup points. On a phone.

use crate::i18n::{Locale, t, td_string, use_i18n};
use crate::organisations::organisation_page;
use crate::parcels::{problem_name, reference_link};
use crate::session::error_text;
use crate::zones::mode_name;
use common::client;
use common::format::duration;
use common::model::access::Permission;
use common::model::enums::{AttemptReason, DeliveryMode, OrganisationKind, ProblemKind, ShippingStatus};
use common::model::error::ErrorCode;
use common::model::organisation::Membership;
use common::model::parcel::is_valid_note;
use common::model::shipping::{Assignment, Courier, Delivery, DeliveryCode, DeliveryProblem, FailedDelivery, Hold};
use common::routes::{
    abs_couriers, abs_deliveries, abs_pickups, abs_shipping_courier, abs_shipping_delivery, abs_shipping_failure, abs_shipping_problem, abs_shipping_ready, abs_shipping_start, abs_shipping_transfer,
    abs_shippings,
};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use strum::IntoEnumIterator;
use ui::action::Action;
use ui::style::{BUTTON, INPUT, LINK};
use ui::time::now;
use uuid::Uuid;

const LABEL: &str = "flex flex-col gap-1";
const FORM: &str = "flex flex-wrap items-end gap-4 border-t border-ink/30 pt-4";

pub fn shipping_name(locale: Locale, status: ShippingStatus) -> &'static str {
    match status {
        ShippingStatus::Packing => td_string!(locale, transport.packing),
        ShippingStatus::Shipped => td_string!(locale, transport.shipped),
        ShippingStatus::Arrived => td_string!(locale, transport.in_country),
        ShippingStatus::Delivering => td_string!(locale, transport.delivering),
        ShippingStatus::Ready => td_string!(locale, transport.ready),
        ShippingStatus::Delivered => td_string!(locale, transport.delivered),
    }
}

pub fn hold_name(locale: Locale, hold: Hold) -> &'static str {
    match hold {
        Hold::Problem => td_string!(locale, transport.hold_problem),
        Hold::Difference => td_string!(locale, transport.hold_difference),
        Hold::Attempts => td_string!(locale, transport.hold_attempts),
    }
}

fn reason_name(locale: Locale, reason: AttemptReason) -> &'static str {
    match reason {
        AttemptReason::Absent => td_string!(locale, transport.absent),
        AttemptReason::Unreachable => td_string!(locale, transport.unreachable),
        AttemptReason::WrongAddress => td_string!(locale, transport.wrong_address),
    }
}

#[derive(Clone, Copy)]
struct Work {
    organisation_id: Uuid,
    organises: bool,
    delivers: bool,
    hands_over: bool,
    sees_parcels: bool,
    action: Action,
    list: RwSignal<Option<Vec<Delivery>>>,
    couriers: RwSignal<Option<Vec<Courier>>>,
}

impl Work {
    fn reload(self) {
        let Self {
            organisation_id,
            organises,
            delivers,
            hands_over,
            ..
        } = self;
        let call = async move {
            if organises {
                return client::get::<Vec<Delivery>>(&abs_shippings(organisation_id)).await;
            }
            let mut all = Vec::new();
            if delivers {
                all.extend(client::get::<Vec<Delivery>>(&abs_deliveries(organisation_id)).await?);
            }
            if hands_over {
                all.extend(client::get::<Vec<Delivery>>(&abs_pickups(organisation_id)).await?);
            }
            Ok(all)
        };
        self.action.load(call, self.list);
    }

    /// Asks the server to do something, then shows the result.
    fn send(self, call: impl Future<Output = Result<(), ErrorCode>> + 'static) {
        self.action.run(call, move |()| self.reload());
    }
}

#[component]
pub fn DeliveriesPage() -> impl IntoView {
    organisation_page(|membership| {
        let shown = membership.kind == OrganisationKind::Carrier && (membership.allows(Permission::DeliveriesMake) || membership.allows(Permission::PickupsHandle));
        shown.then(|| view! { <Deliveries membership/> })
    })
}

#[component]
fn Deliveries(membership: Membership) -> impl IntoView {
    let i18n = use_i18n();
    let work = Work {
        organisation_id: membership.organisation_id,
        organises: membership.allows(Permission::TransportManage),
        delivers: membership.allows(Permission::DeliveriesMake),
        hands_over: membership.allows(Permission::PickupsHandle),
        sees_parcels: membership.allows(Permission::ParcelsView),
        action: Action::default(),
        list: RwSignal::new(None),
        couriers: RwSignal::new(None),
    };
    let search = RwSignal::new(String::new());
    Effect::new(move |_| {
        work.reload();
        if work.organises {
            work.action.load(async move { client::get(&abs_couriers(work.organisation_id)).await }, work.couriers);
        }
    });
    let shown = move || {
        let search = search.get().trim().to_uppercase();
        let list = work.list.get().unwrap_or_default().into_iter().filter(move |delivery| delivery.reference.contains(&search));
        list.collect::<Vec<_>>()
    };
    // Any change makes a new card, so that an open form never ends up on another parcel.
    let key = |delivery: &Delivery| format!("{delivery:?}");
    view! {
        <h2 class="my-4 text-xl">{t!(i18n, transport.deliveries)}</h2>
        <label class=format!("{LABEL} my-4 max-w-xs")>{t!(i18n, parcels.search)} <input class=INPUT placeholder="FRSN-7K2M9Q" autocapitalize="characters" bind:value=search/></label>
        <p role="alert">{move || work.action.error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
        <ul class="flex flex-col gap-4"><For each=shown key let:delivery><DeliveryCard delivery work/></For></ul>
        <Show when=move || work.list.with(|list| list.as_ref().is_some_and(Vec::is_empty))><p>{t!(i18n, transport.no_delivery)}</p></Show>
    }
}

#[component]
fn DeliveryCard(delivery: Delivery, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let Delivery {
        id,
        status,
        since,
        delivery_mode,
        hold,
        is_locked,
        ..
    } = delivery;
    let organisation_id = work.organisation_id;
    let waiting = move || duration(now() - since, td_string!(i18n.get_locale(), shopper.day));
    let is_home = delivery_mode == DeliveryMode::Home;
    let courier_id = delivery.courier.as_ref().map(|courier| courier.user_id);
    let is_free = hold.is_none();
    let step = |label: Signal<&'static str>, path: String| {
        let path = StoredValue::new(path);
        view! {
            <button class=format!("{BUTTON} self-start") disabled=move || work.action.pending.get()
                on:click=move |_| { let path = path.get_value(); work.send(async move { client::post_empty(&path, &()).await }) }>{label}</button>
        }
        .into_any()
    };
    let label = move |of: fn(Locale) -> &'static str| Signal::derive(move || of(i18n.get_locale()));
    let next = match (is_home, status) {
        _ if !is_free => None,
        (true, ShippingStatus::Arrived) if work.delivers && courier_id.is_some() => Some(step(label(|locale| td_string!(locale, transport.start)), abs_shipping_start(organisation_id, id))),
        (false, ShippingStatus::Arrived) if work.organises => Some(step(label(|locale| td_string!(locale, transport.transfer)), abs_shipping_transfer(organisation_id, id))),
        (false, ShippingStatus::Delivering) if work.hands_over => Some(step(label(|locale| td_string!(locale, transport.at_pickup_point)), abs_shipping_ready(organisation_id, id))),
        (true, ShippingStatus::Delivering) | (false, ShippingStatus::Ready) if is_locked => Some(view! { <p class="font-bold">{t!(i18n, transport.locked)}</p> }.into_any()),
        (true, ShippingStatus::Delivering) if work.delivers => Some(view! { <CodeForm id work/> <FailureForm id work/> }.into_any()),
        (false, ShippingStatus::Ready) if work.hands_over => Some(view! { <CodeForm id work/> }.into_any()),
        _ => None,
    };
    // Whoever has it may say that it is damaged or gone.
    let reports = hold != Some(Hold::Problem) && if is_home { work.delivers } else { work.hands_over && status != ShippingStatus::Arrived };
    let assigns = is_home && work.organises && matches!(status, ShippingStatus::Arrived | ShippingStatus::Delivering);
    let reference = match work.sees_parcels {
        true => reference_link(organisation_id, &delivery.reference).into_any(),
        false => delivery.reference.into_any(),
    };
    view! {
        <li class="flex max-w-3xl flex-col gap-2 rounded border border-ink/30 p-4">
            <h3 class="font-bold">{reference} " - " {delivery.customer}</h3>
            <p>{move || shipping_name(i18n.get_locale(), status)} " - " {waiting}</p>
            <p>{delivery.city} " - " {match delivery.pickup_point {
                Some(name) => name.into_any(),
                None => (move || mode_name(i18n.get_locale(), delivery_mode)).into_any(),
            }}</p>
            {delivery.home.map(|home| view! { <p>{home.district} ", " {home.description}</p> <p>{home.landmarks}</p> })}
            <p class="flex flex-wrap gap-4">
                {delivery.phone.map(|phone| view! { <a class=LINK href=format!("tel:{}", phone.as_str())>{phone.as_str().to_owned()}</a> })}
                {delivery.position.map(|position| {
                    let place = format!("{:.6},{:.6}", f64::from(position.latitude_e6) / 1e6, f64::from(position.longitude_e6) / 1e6);
                    view! { <a class=LINK href=format!("geo:{place}?q={place}")>{t!(i18n, transport.map)}</a> }
                })}
            </p>
            {delivery.courier.map(|courier| view! { <p>{t!(i18n, transport.courier)} " " {courier.name}</p> })}
            {(delivery.failed_attempts > 0).then(|| view! { <p>{t!(i18n, transport.failed)} " " {delivery.failed_attempts}</p> })}
            {hold.map(|hold| view! { <p class="font-bold">{move || hold_name(i18n.get_locale(), hold)}</p> })}
            {assigns.then(|| view! { <CourierForm id courier_id work/> })}
            {next}
            {reports.then(|| view! { <ProblemForm id work/> })}
        </li>
    }
}

#[component]
fn CourierForm(id: Uuid, courier_id: Option<Uuid>, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let chosen = RwSignal::new(courier_id.map(|id| id.to_string()).unwrap_or_default());
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let assignment = chosen.get_untracked().parse().map(|courier_id| Assignment { courier_id }).map_err(|_| ErrorCode::InvalidValue);
        work.send(async move { client::put_empty(&abs_shipping_courier(work.organisation_id, id), &assignment?).await });
    };
    let option = move |courier: Courier| {
        let value = courier.user_id.to_string();
        view! { <option value=value.clone() selected=move || chosen.with(|chosen| *chosen == value)>{courier.name}</option> }
    };
    view! {
        <form class=FORM on:submit=submit>
            <label class=LABEL>{t!(i18n, transport.courier)}
                <select class=INPUT required on:change:target=move |event| chosen.set(event.target().value())>
                    <option value="">"-"</option>
                    {move || work.couriers.get().unwrap_or_default().into_iter().map(option).collect_view()}
                </select>
            </label>
            <button class="underline" disabled=move || work.action.pending.get()>{t!(i18n, transport.assign)}</button>
        </form>
    }
}

/// The customer's code ends the delivery.
#[component]
fn CodeForm(id: Uuid, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let code = RwSignal::new(String::new());
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let entered = DeliveryCode { code: code.get_untracked() };
        code.set(String::new());
        work.send(async move { client::post_empty(&abs_shipping_delivery(work.organisation_id, id), &entered).await });
    };
    view! {
        <form class=FORM on:submit=submit>
            <label class=LABEL>{t!(i18n, transport.code)}
                <input class=format!("{INPUT} font-mono text-2xl tracking-widest") required inputmode="numeric" autocomplete="off" maxlength="8" size="8" bind:value=code/>
            </label>
            <button class=BUTTON disabled=move || work.action.pending.get()>{t!(i18n, transport.hand_over)}</button>
        </form>
    }
}

#[component]
fn ProblemForm(id: Uuid, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let kind = RwSignal::new(ProblemKind::Damaged);
    let note = RwSignal::new(String::new());
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let note = note.get_untracked();
        let problem = is_valid_note(&note).then_some(DeliveryProblem { kind: kind.get_untracked(), note }).ok_or(ErrorCode::InvalidValue);
        work.send(async move { client::post_empty(&abs_shipping_problem(work.organisation_id, id), &problem?).await });
    };
    let choice = move |choice: ProblemKind| {
        view! { <label><input type="radio" name="kind" prop:checked=move || kind.get() == choice on:change=move |_| kind.set(choice)/> " " {move || problem_name(i18n.get_locale(), choice)}</label> }
    };
    view! {
        <details>
            <summary>{t!(i18n, transport.is_damaged)}</summary>
            <form class="my-4 flex flex-col gap-4" on:submit=submit>
                <fieldset class="flex flex-wrap gap-4"><legend>{t!(i18n, parcels.report)}</legend>{choice(ProblemKind::Damaged)} {choice(ProblemKind::Lost)}</fieldset>
                <label class=LABEL>{t!(i18n, parcels.note)}
                    <textarea class=INPUT required maxlength="500" rows="3" bind:value=note></textarea>
                    <small>{t!(i18n, transport.problem_hint)}</small>
                </label>
                <button class=format!("{BUTTON} self-start") disabled=move || work.action.pending.get()>{t!(i18n, transport.report)}</button>
            </form>
        </details>
    }
}

#[component]
fn FailureForm(id: Uuid, work: Work) -> impl IntoView {
    let i18n = use_i18n();
    let reason = RwSignal::new(AttemptReason::Absent);
    let note = RwSignal::new(String::new());
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let failure = FailedDelivery {
            reason: reason.get_untracked(),
            note: note.get_untracked(),
        };
        work.send(async move { client::post_empty(&abs_shipping_failure(work.organisation_id, id), &failure).await });
    };
    let choice = move |choice: AttemptReason| {
        view! { <label><input type="radio" name="reason" prop:checked=move || reason.get() == choice on:change=move |_| reason.set(choice)/> " " {move || reason_name(i18n.get_locale(), choice)}</label> }
    };
    view! {
        <details>
            <summary>{t!(i18n, transport.not_delivered)}</summary>
            <form class="my-4 flex flex-col gap-4" on:submit=submit>
                <fieldset class="flex flex-wrap gap-4"><legend>{t!(i18n, transport.why)}</legend>{AttemptReason::iter().map(choice).collect_view()}</fieldset>
                <label class=LABEL>{t!(i18n, transport.note)} <textarea class=INPUT maxlength="500" rows="2" bind:value=note></textarea></label>
                <button class=format!("{BUTTON} self-start") disabled=move || work.action.pending.get()>{t!(i18n, transport.send_failure)}</button>
            </form>
        </details>
    }
}
