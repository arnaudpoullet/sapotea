mod audit;
mod organisations;
mod phones;
mod places;
mod session;
mod settings;
mod sites;

use crate::audit::AuditPage;
use crate::organisations::Organisations;
use crate::phones::PhonesPage;
use crate::places::PlacesPage;
use crate::session::Gate;
use crate::settings::SettingsPage;
use crate::sites::SitesPage;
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
    view! {
        <header class="p-4 font-bold text-brand">"Sapotea - Admin"</header>
        <main class="p-4">
            <Router base=ADMIN_MOUNT>
                <Gate><Navigation/><Routes fallback=|| "This page does not exist.">
                    <Route path=path!("/") view=Organisations/>
                    <Route path=path!("/sites") view=SitesPage/>
                    <Route path=path!("/places") view=PlacesPage/>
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
            {link("/sites", "Sites")}
            {link("/places", "Places")}
            {link("/phones", "Phone numbers")}
            {link("/settings", "Settings")}
            {link("/audit", "Audit log")}
        </nav>
    }
}
