mod catalogue;
mod deliveries;
mod expeditions;
mod labels;
mod orders;
mod organisations;
mod parcels;
mod rates;
mod session;
mod shopper;
mod sites;
mod statements;
mod zones;

include!(concat!(env!("OUT_DIR"), "/i18n/mod.rs"));

use crate::deliveries::DeliveriesPage;
use crate::expeditions::ExpeditionsPage;
use crate::i18n::{I18nContextProvider, Locale, t, use_i18n};
use crate::labels::LabelPage;
use crate::orders::OrdersPage;
use crate::organisations::{Home, TeamPage};
use crate::parcels::ParcelsPage;
use crate::rates::RatesPage;
use crate::session::Gate;
use crate::shopper::ShoppingPage;
use crate::sites::SitesPage;
use crate::statements::StatementsPage;
use crate::zones::ZonesPage;
use common::routes::BACKOFFICE_MOUNT;
use leptos::prelude::*;
use leptos_router::components::{Route, Router, Routes};
use leptos_router::path;

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(App);
}

#[component]
fn App() -> impl IntoView {
    view! {
        <I18nContextProvider>
            <Header/>
            <main class="p-4">
                <Router base=BACKOFFICE_MOUNT>
                    <Gate><Routes fallback=NotFound>
                        <Route path=path!("/") view=Home/>
                        <Route path=path!("/organisations/:organisation_id") view=TeamPage/>
                        <Route path=path!("/organisations/:organisation_id/parcels") view=ParcelsPage/>
                        <Route path=path!("/organisations/:organisation_id/labels/:item_id") view=LabelPage/>
                        <Route path=path!("/organisations/:organisation_id/expeditions") view=ExpeditionsPage/>
                        <Route path=path!("/organisations/:organisation_id/deliveries") view=DeliveriesPage/>
                        <Route path=path!("/organisations/:organisation_id/statements") view=StatementsPage/>
                        <Route path=path!("/organisations/:organisation_id/sites") view=SitesPage/>
                        <Route path=path!("/organisations/:organisation_id/delivery-zones") view=ZonesPage/>
                        <Route path=path!("/organisations/:organisation_id/rates") view=RatesPage/>
                        <Route path=path!("/organisations/:organisation_id/shopping") view=ShoppingPage/>
                        <Route path=path!("/organisations/:organisation_id/orders") view=OrdersPage/>
                    </Routes></Gate>
                </Router>
            </main>
        </I18nContextProvider>
    }
}

#[component]
fn Header() -> impl IntoView {
    let i18n = use_i18n();
    let toggle = move |_| {
        i18n.set_locale(match i18n.get_locale_untracked() {
            Locale::fr => Locale::en,
            Locale::en => Locale::fr,
        });
    };
    let other_language = move || match i18n.get_locale() {
        Locale::fr => "English",
        Locale::en => "Français",
    };
    view! {
        <header class="print:hidden flex items-center gap-4 p-4">
            <a class="grow font-bold text-brand" href=format!("{BACKOFFICE_MOUNT}/")>"Sapotea - " {t!(i18n, common.title)}</a>
            <button on:click=toggle>{other_language}</button>
        </header>
    }
}

#[component]
fn NotFound() -> impl IntoView {
    let i18n = use_i18n();
    view! { <p>{t!(i18n, common.not_found)}</p> }
}
