//! Shows the app to a signed-in user, and the login form to anyone else. The API makes the
//! same checks on every request: this only decides what to display.

use crate::i18n::{Locale, t, td_string, use_i18n};
use common::client;
use common::model::auth::{AuthUser, LoginRequest};
use common::model::enums::SocialProvider;
use common::model::error::ErrorCode;
use common::model::organisation::BackofficeMe;
use common::routes::{ABS_BACKOFFICE_ME, ABS_LOGIN, ABS_LOGOUT, ABS_SOCIAL_PROVIDERS, PAGE_FORGOT_EN, PAGE_FORGOT_FR, PAGE_REGISTER_EN, PAGE_REGISTER_FR, QUERY_LOGIN_ERROR, abs_social_start};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::hooks::use_query_map;

pub const BUTTON: &str = "rounded bg-brand px-4 py-2 text-paper disabled:opacity-50";
pub const INPUT: &str = "rounded border border-ink/30 bg-white p-2";

#[derive(Debug, Clone, PartialEq)]
pub enum Session {
    Loading,
    SignedOut,
    Failed,
    SignedIn(BackofficeMe),
}

async fn load() -> Session {
    match client::get(ABS_BACKOFFICE_ME).await {
        Ok(user) => Session::SignedIn(user),
        Err(ErrorCode::Unauthorized) => Session::SignedOut,
        Err(_) => Session::Failed,
    }
}

pub fn reload(session: RwSignal<Session>) {
    spawn_local(async move { session.set(load().await) });
}

#[component]
pub fn Gate(children: ChildrenFn) -> impl IntoView {
    let session = RwSignal::new(Session::Loading);
    Effect::new(move |_| reload(session));
    move || match session.get() {
        Session::Loading => ().into_any(),
        Session::SignedOut => view! { <Login session/> }.into_any(),
        Session::Failed => {
            let i18n = use_i18n();
            view! { <p>{t!(i18n, common.internal)}</p> }
        }
        .into_any(),
        Session::SignedIn(me) => {
            let user = me.user.clone();
            provide_context(me);
            provide_context(session);
            view! {
                <p class="flex gap-4">
                    <span class="grow">{user.first_name} " " {user.last_name}</span>
                    <Logout session/>
                </p>
                {children()}
            }
        }
        .into_any(),
    }
}

#[component]
fn Logout(session: RwSignal<Session>) -> impl IntoView {
    let i18n = use_i18n();
    let log_out = move |_| {
        spawn_local(async move {
            if client::post_empty(ABS_LOGOUT, &()).await.is_ok() {
                session.set(Session::SignedOut);
            }
        });
    };
    view! { <button on:click=log_out>{t!(i18n, common.logout)}</button> }
}

#[component]
fn Login(session: RwSignal<Session>) -> impl IntoView {
    let i18n = use_i18n();
    let (email, password) = (RwSignal::new(String::new()), RwSignal::new(String::new()));
    let (pending, error) = (RwSignal::new(false), RwSignal::new(social_error()));
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        if pending.get_untracked() {
            return;
        }
        pending.set(true);
        error.set(None);
        let request = LoginRequest {
            email: email.get_untracked(),
            password: password.get_untracked(),
        };
        spawn_local(async move {
            match client::post::<AuthUser>(ABS_LOGIN, &request).await {
                Ok(user) => {
                    i18n.set_locale(match user.locale {
                        common::model::enums::Locale::Fr => Locale::fr,
                        common::model::enums::Locale::En => Locale::en,
                    });
                    session.set(load().await);
                }
                Err(code) => {
                    error.set(Some(code));
                    pending.set(false);
                }
            }
        });
    };
    view! {
        <form method="post" class="mx-auto flex max-w-sm flex-col gap-4" on:submit=submit>
            <label class="flex flex-col gap-1">
                {t!(i18n, common.email)}
                <input class=INPUT type="email" autocomplete="username" required bind:value=email/>
            </label>
            <label class="flex flex-col gap-1">
                {t!(i18n, common.password)}
                <input class=INPUT type="password" autocomplete="current-password" required bind:value=password/>
            </label>
            <p role="alert">{move || error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
            <button class=BUTTON disabled=move || pending.get()>{t!(i18n, common.login)}</button>
            <SocialButtons/>
            <a class="text-brand underline" rel="external" href={move || match i18n.get_locale() {
                    Locale::fr => PAGE_FORGOT_FR,
                    Locale::en => PAGE_FORGOT_EN,
                }}>{t!(i18n, common.forgot)}</a>
            <a class="text-brand underline" rel="external" href={move || match i18n.get_locale() {
                    Locale::fr => PAGE_REGISTER_FR,
                    Locale::en => PAGE_REGISTER_EN,
                }}>{t!(i18n, common.register)}</a>
        </form>
    }
}

/// Why the social login that led back here failed.
fn social_error() -> Option<ErrorCode> {
    use_query_map().with_untracked(|query| query.get(QUERY_LOGIN_ERROR))?.parse().ok()
}

/// One link per provider the server has credentials for.
#[component]
fn SocialButtons() -> impl IntoView {
    let i18n = use_i18n();
    let providers = RwSignal::new(Vec::<SocialProvider>::new());
    Effect::new(move |_| {
        spawn_local(async move {
            // Without the list, the user can still use a password.
            if let Ok(available) = client::get(ABS_SOCIAL_PROVIDERS).await {
                providers.try_set(available);
            }
        });
    });
    let button = move |provider: SocialProvider| {
        let here = window().location().pathname().unwrap_or_default();
        view! {
            <a class="rounded border border-ink/30 px-4 py-2 text-center" rel="external" href={move || abs_social_start(provider, &here, stored_locale(i18n.get_locale()))}>
                {move || format!("{} {}", td_string!(i18n.get_locale(), common.continue_with), provider.name())}
            </a>
        }
    };
    move || providers.get().into_iter().map(button).collect_view()
}

pub fn error_text(locale: Locale, code: ErrorCode) -> String {
    match code {
        ErrorCode::InvalidCredentials => td_string!(locale, common.invalid_credentials).to_string(),
        ErrorCode::EmailUnconfirmed => td_string!(locale, common.email_unconfirmed).to_string(),
        ErrorCode::AccountSuspended => td_string!(locale, common.account_suspended).to_string(),
        ErrorCode::InvalidEmail => td_string!(locale, common.invalid_email).to_string(),
        ErrorCode::AlreadyMember => td_string!(locale, common.already_member).to_string(),
        ErrorCode::SocialLoginFailed => td_string!(locale, common.social_login_failed).to_string(),
        ErrorCode::SocialEmailMissing => td_string!(locale, common.social_email_missing).to_string(),
        ErrorCode::TooManyRequests => td_string!(locale, common.too_many_requests).to_string(),
        _ => td_string!(locale, common.internal).to_string(),
    }
}

pub fn stored_locale(locale: Locale) -> common::model::enums::Locale {
    match locale {
        Locale::fr => common::model::enums::Locale::Fr,
        Locale::en => common::model::enums::Locale::En,
    }
}
