mod session;

use crate::session::Gate;
use common::routes::ADMIN_MOUNT;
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
        <header class="p-4 font-bold text-brand">"Sapotea - Admin"</header>
        <main class="p-4">
            <Router base=ADMIN_MOUNT>
                <Gate><Routes fallback=|| "This page does not exist.">
                    <Route path=path!("/") view=Dashboard/>
                </Routes></Gate>
            </Router>
        </main>
    }
}

#[component]
fn Dashboard() -> impl IntoView {
    view! { <h1 class="text-3xl">"Admin"</h1> }
}
