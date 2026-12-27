mod account;
mod auth;
mod locate;
pub mod paths;
mod requests;

include!(concat!(env!("OUT_DIR"), "/i18n/mod.rs"));

use crate::account::Account;
use crate::auth::{AccountMenu, Confirm, ForgotPassword, Login, Register, ResetPassword, provide_user};
use crate::i18n::{Locale, td, td_string};
use crate::paths::Page;
use crate::requests::{NewRequestPage, RequestPage, Requests};
use leptos::prelude::*;
use leptos_meta::{HashedStylesheet, Html, Link, MetaTags, Title, provide_meta_context};
use leptos_router::components::{A, Outlet, ParentRoute, Route, Router, Routes};
use leptos_router::hooks::use_location;
use leptos_router::{ParamSegment, StaticSegment};

const APP_NAME: &str = "Sapotea";

pub fn shell(options: LeptosOptions) -> impl IntoView {
    view! {
        <!DOCTYPE html>
        <html>
            <head>
                <meta charset="utf-8"/>
                <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover"/>
                <meta name="theme-color" content="#a8452e"/>
                <link rel="icon" href="/icons/icon-192.png" type="image/png"/>
                <link rel="apple-touch-icon" href="/icons/apple-touch-icon.png"/>
                <AutoReload options=options.clone()/>
                <HydrationScripts options=options.clone()/>
                <HashedStylesheet options id="leptos"/>
                <script src="/register-sw.js" defer></script>
                <MetaTags/>
            </head>
            <body class="bg-paper text-ink">
                <App/>
            </body>
        </html>
    }
}

#[component]
pub fn App() -> impl IntoView {
    provide_meta_context();
    provide_user();
    view! {
        <Router>
            <Routes fallback=NotFound>
                <ParentRoute path=StaticSegment(paths::FR) view=|| view! { <LocaleLayout locale=Locale::fr/> }>
                    <Route path=StaticSegment("") view=Home/>
                    <Route path=StaticSegment(paths::ABOUT_FR) view=About/>
                    <Route path=StaticSegment(paths::LOGIN_FR) view=Login/>
                    <Route path=StaticSegment(paths::REGISTER_FR) view=Register/>
                    <Route path=StaticSegment(paths::CONFIRM_FR) view=Confirm/>
                    <Route path=StaticSegment(paths::FORGOT_FR) view=ForgotPassword/>
                    <Route path=StaticSegment(paths::RESET_FR) view=ResetPassword/>
                    <Route path=StaticSegment(paths::ACCOUNT_FR) view=Account/>
                    <Route path=StaticSegment(paths::REQUESTS_FR) view=Requests/>
                    <Route path=StaticSegment(paths::NEW_REQUEST_FR) view=NewRequestPage/>
                    <Route path=(StaticSegment(paths::REQUESTS_FR), ParamSegment("id")) view=RequestPage/>
                </ParentRoute>
                <ParentRoute path=StaticSegment(paths::EN) view=|| view! { <LocaleLayout locale=Locale::en/> }>
                    <Route path=StaticSegment("") view=Home/>
                    <Route path=StaticSegment(paths::ABOUT_EN) view=About/>
                    <Route path=StaticSegment(paths::LOGIN_EN) view=Login/>
                    <Route path=StaticSegment(paths::REGISTER_EN) view=Register/>
                    <Route path=StaticSegment(paths::CONFIRM_EN) view=Confirm/>
                    <Route path=StaticSegment(paths::FORGOT_EN) view=ForgotPassword/>
                    <Route path=StaticSegment(paths::RESET_EN) view=ResetPassword/>
                    <Route path=StaticSegment(paths::ACCOUNT_EN) view=Account/>
                    <Route path=StaticSegment(paths::REQUESTS_EN) view=Requests/>
                    <Route path=StaticSegment(paths::NEW_REQUEST_EN) view=NewRequestPage/>
                    <Route path=(StaticSegment(paths::REQUESTS_EN), ParamSegment("id")) view=RequestPage/>
                </ParentRoute>
            </Routes>
        </Router>
    }
}

/// The language comes from the URL alone, so server and browser always agree on it.
#[component]
fn LocaleLayout(locale: Locale) -> impl IntoView {
    provide_context(locale);
    let (code, other, other_code, other_name) = match locale {
        Locale::fr => (paths::FR, Locale::en, paths::EN, "English"),
        Locale::en => (paths::EN, Locale::fr, paths::FR, "Français"),
    };
    let pathname = use_location().pathname;
    view! {
        <Html attr:lang=code/>
        <Link rel="manifest" href=format!("/manifest.{code}.webmanifest")/>
        <header class="flex flex-wrap items-center gap-4 p-4">
            <span class="font-bold text-brand">{APP_NAME}</span>
            <nav class="flex grow flex-wrap gap-4">
                <A href=Page::Home.path(locale) exact=true>{td!(locale, common.home)}</A>
                <A href=Page::About.path(locale)>{td!(locale, common.about)}</A>
                <A href=Page::Requests.path(locale)>{td!(locale, requests.title)}</A>
            </nav>
            <AccountMenu/>
            <a href=move || paths::translate(&pathname.get(), locale, other) hreflang=other_code lang=other_code>
                {other_name}
            </a>
        </header>
        <main class="p-4">
            <Outlet/>
        </main>
    }
}

#[component]
fn Home() -> impl IntoView {
    let locale = expect_context::<Locale>();
    view! {
        <Title text=APP_NAME/>
        <h1 class="text-3xl">{td!(locale, home.title)}</h1>
    }
}

#[component]
fn About() -> impl IntoView {
    let locale = expect_context::<Locale>();
    view! {
        <Title text=format!("{} - {APP_NAME}", td_string!(locale, about.title))/>
        <h1 class="text-3xl">{td!(locale, about.title)}</h1>
    }
}

#[component]
fn NotFound() -> impl IntoView {
    let is_english = use_location().pathname.get_untracked().split('/').nth(1) == Some(paths::EN);
    let locale = if is_english { Locale::en } else { Locale::fr };
    view! {
        <Html attr:lang=if is_english { paths::EN } else { paths::FR }/>
        <Title text=APP_NAME/>
        <main class="p-4">
            <h1 class="text-3xl">{td!(locale, common.not_found)}</h1>
            <a class="text-brand underline" href=Page::Home.path(locale)>{td!(locale, common.home)}</a>
        </main>
    }
}

#[cfg(feature = "hydrate")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn hydrate() {
    console_error_panic_hook::set_once();
    leptos::mount::hydrate_body(App);
}
