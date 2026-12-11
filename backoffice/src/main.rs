mod session;

include!(concat!(env!("OUT_DIR"), "/i18n/mod.rs"));

use crate::i18n::{I18nContextProvider, Locale, t, use_i18n};
use crate::session::Gate;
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
                        <Route path=path!("/") view=Dashboard/>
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
        <header class="flex items-center gap-4 p-4">
            <span class="grow font-bold text-brand">"Sapotea - " {t!(i18n, common.title)}</span>
            <button on:click=toggle>{other_language}</button>
        </header>
    }
}

#[component]
fn Dashboard() -> impl IntoView {
    let i18n = use_i18n();
    view! { <h1 class="text-3xl">{t!(i18n, common.title)}</h1> }
}

#[component]
fn NotFound() -> impl IntoView {
    let i18n = use_i18n();
    view! { <p>{t!(i18n, common.not_found)}</p> }
}
