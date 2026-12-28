mod audit;
mod organisations;
mod parcels;
mod payments;
mod phones;
mod places;
mod pricing;
mod requests;
mod session;
mod settings;
mod shippings;
mod shoppers;
mod sites;
mod statements;
mod stores;
mod testing;

use crate::audit::AuditPage;
use crate::organisations::Organisations;
use crate::payments::{PaymentsPage, PayoutsPage};
use crate::phones::PhonesPage;
use crate::places::PlacesPage;
use crate::pricing::PricingPage;
use crate::requests::{RequestPage, RequestsPage};
use crate::session::Gate;
use crate::settings::SettingsPage;
use crate::shoppers::ShoppersPage;
use crate::sites::SitesPage;
use crate::statements::StatementsPage;
use crate::stores::StoresPage;
use crate::testing::{TestBanner, provide_tools};
use common::routes::ADMIN_MOUNT;
use leptos::prelude::*;
use leptos_router::components::{A, Route, Router, Routes};
use leptos_router::path;

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(App);
}

#[component]
fn App() -> impl IntoView {
    provide_tools();
    view! {
        <header class="p-4 font-bold text-brand">"Sapotea - Admin"</header>
        <main class="p-4">
            <Router base=ADMIN_MOUNT>
                <Gate><TestBanner/><Navigation/><Routes fallback=|| "This page does not exist.">
                    <Route path=path!("/") view=Organisations/>
                    <Route path=path!("/sites") view=SitesPage/>
                    <Route path=path!("/places") view=PlacesPage/>
                    <Route path=path!("/prices") view=PricingPage/>
                    <Route path=path!("/requests") view=RequestsPage/>
                    <Route path=path!("/requests/:request_id") view=RequestPage/>
                    <Route path=path!("/payments") view=PaymentsPage/>
                    <Route path=path!("/payouts") view=PayoutsPage/>
                    <Route path=path!("/statements") view=StatementsPage/>
                    <Route path=path!("/shoppers") view=ShoppersPage/>
                    <Route path=path!("/stores") view=StoresPage/>
                    <Route path=path!("/phones") view=PhonesPage/>
                    <Route path=path!("/settings") view=SettingsPage/>
                    <Route path=path!("/audit") view=AuditPage/>
                </Routes></Gate>
            </Router>
        </main>
    }
}

#[component]
fn Navigation() -> impl IntoView {
    let link = |path: &str, label: &'static str| view! { <A href=format!("{ADMIN_MOUNT}{path}") exact=true attr:class="text-brand underline">{label}</A> };
    view! {
        <nav class="my-4 flex flex-wrap gap-4">
            {link("/", "Carriers")}
            {link("/requests", "Requests")}
            {link("/payments", "Payments")}
            {link("/payouts", "Payouts")}
            {link("/statements", "Carrier statements")}
            {link("/shoppers", "Shoppers")}
            {link("/stores", "Stores")}
            {link("/sites", "Sites")}
            {link("/places", "Places")}
            {link("/prices", "Prices")}
            {link("/phones", "Phone numbers")}
            {link("/settings", "Settings")}
            {link("/audit", "Audit log")}
        </nav>
    }
}
