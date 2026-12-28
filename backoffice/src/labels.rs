//! The label to print and stick on a parcel, with its reference as a Code 128 barcode.

use crate::expeditions::transport_name;
use crate::i18n::{t, use_i18n};
use crate::organisations::organisation_page;
use crate::session::error_text;
use barcoders::sym::code128::Code128;
use common::client;
use common::model::access::Permission;
use common::model::enums::OrganisationKind;
use common::model::shipping::Label;
use common::routes::abs_parcel_label;
use leptos::prelude::*;
use leptos_router::hooks::use_params_map;
use ui::action::Action;
use ui::style::BUTTON;
use uuid::Uuid;

/// Selects the character set with capitals, digits and the dash.
const SET_B: char = '\u{0181}';
/// Blank modules that a scanner needs on each side.
const QUIET: usize = 10;

/// The black bars, as an SVG path one unit high, and the width of the whole.
fn bars(text: &str) -> Option<(String, usize)> {
    let modules = Code128::new(format!("{SET_B}{text}")).ok()?.encode();
    let bars = modules.iter().enumerate().filter(|(_, is_black)| **is_black == 1);
    let path = bars.map(|(index, _)| format!("M{} 0h1v1h-1z", index + QUIET)).collect();
    Some((path, modules.len() + 2 * QUIET))
}

#[component]
pub fn LabelPage() -> impl IntoView {
    organisation_page(|membership| {
        let shown = membership.kind == OrganisationKind::Carrier && membership.allows(Permission::TransportManage);
        shown.then(|| view! { <LabelView organisation_id=membership.organisation_id/> })
    })
}

#[component]
fn LabelView(organisation_id: Uuid) -> impl IntoView {
    let i18n = use_i18n();
    let parameters = use_params_map();
    let action = Action::default();
    let label = RwSignal::new(None::<Label>);
    Effect::new(move |_| {
        let id = parameters.with(|parameters| parameters.get("item_id")).and_then(|id| id.parse::<Uuid>().ok());
        if let Some(id) = id {
            action.load(async move { client::get(&abs_parcel_label(organisation_id, id)).await }, label);
        }
    });
    let print = |_| drop(window().print());
    let card = move |label: Label| {
        let barcode = bars(&label.reference).map(|(path, width)| {
            view! {
                <svg class="h-24 w-full" viewBox=format!("0 0 {width} 1") preserveAspectRatio="none" shape-rendering="crispEdges" role="img" aria-label=label.reference.clone()>
                    <path d=path fill="black"/>
                </svg>
            }
        });
        view! {
            <section class="flex w-96 max-w-full flex-col gap-2 border border-black bg-white p-4 text-black">
                <span class="text-center text-xl font-bold">{label.carrier}</span>
                <strong class="flex items-baseline justify-between gap-4 text-4xl">
                    <span class="whitespace-nowrap">{label.origin} " → " {label.destination}</span>
                    <span class="uppercase">{move || transport_name(i18n.get_locale(), label.mode)}</span>
                </strong>
                {barcode}
                <strong class="text-center font-mono text-2xl">{label.reference.clone()}</strong>
                <strong class="text-xl">{label.customer}</strong>
                <span class="text-xl">{label.city}</span>
                {label.pickup_point}
                {label.home.map(|home| view! { <span>{home.district} ", " {home.description}</span> <span>{home.landmarks}</span> })}
            </section>
        }
    };
    view! {
        <p role="alert">{move || action.error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
        {move || label.get().map(card)}
        <button class=format!("{BUTTON} my-4 print:hidden") on:click=print>{t!(i18n, transport.print)}</button>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_has_a_barcode() {
        let (path, width) = bars("FRSN-7K2M9Q").unwrap();
        // The start, eleven characters and the checksum take 11 modules each, and the stop 13.
        assert_eq!(width, 13 * 11 + 13 + 2 * QUIET);
        assert!(path.starts_with("M10 0h1v1h-1z"));
    }
}
