//! Shows the app to a signed-in user, and the login form to anyone else. The API makes the
//! same checks on every request: this only decides what to display.

use common::client;
use common::model::auth::{AuthUser, LoginRequest};
use common::model::enums::SocialProvider;
use common::model::error::ErrorCode;
use common::routes::{ABS_ADMIN_ME, ABS_LOGIN, ABS_LOGOUT, ABS_SOCIAL_PROVIDERS, PAGE_FORGOT_EN, QUERY_LOGIN_ERROR, abs_social_start};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::hooks::use_query_map;

pub const BUTTON: &str = "rounded bg-brand px-4 py-2 text-paper disabled:opacity-50";
pub const INPUT: &str = "rounded border border-ink/30 bg-white p-2";

#[derive(Debug, Clone, PartialEq)]
enum Session {
    Loading,
    SignedOut,
    Denied,
    Failed,
    SignedIn(AuthUser),
}

async fn load() -> Session {
    match client::get(ABS_ADMIN_ME).await {
        Ok(user) => Session::SignedIn(user),
        Err(ErrorCode::Unauthorized) => Session::SignedOut,
        Err(ErrorCode::Forbidden) => Session::Denied,
        Err(_) => Session::Failed,
    }
}

fn reload(session: RwSignal<Session>) {
    spawn_local(async move { session.set(load().await) });
}

#[component]
pub fn Gate(children: ChildrenFn) -> impl IntoView {
    let session = RwSignal::new(Session::Loading);
    Effect::new(move |_| reload(session));
    move || match session.get() {
        Session::Loading => ().into_any(),
        Session::SignedOut => view! { <Login session/> }.into_any(),
        Session::Denied => view! { <Denied session/> }.into_any(),
        Session::Failed => view! { <p>"Something went wrong. Try again."</p> }.into_any(),
        Session::SignedIn(user) => view! {
            <p class="flex gap-4">
                <span class="grow">{user.first_name} " " {user.last_name}</span>
                <Logout session/>
            </p>
            {children()}
        }
        .into_any(),
    }
}

#[component]
fn Denied(session: RwSignal<Session>) -> impl IntoView {
    view! {
        <p>"This account is not an administrator."</p>
        <Logout session/>
    }
}

#[component]
fn Logout(session: RwSignal<Session>) -> impl IntoView {
    let log_out = move |_| {
        spawn_local(async move {
            if client::post_empty(ABS_LOGOUT, &()).await.is_ok() {
                session.set(Session::SignedOut);
            }
        });
    };
    view! { <button on:click=log_out>"Log out"</button> }
}

#[component]
fn Login(session: RwSignal<Session>) -> impl IntoView {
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
                Ok(_) => {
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
                "Email address"
                <input class=INPUT type="email" autocomplete="username" required bind:value=email/>
            </label>
            <label class="flex flex-col gap-1">
                "Password"
                <input class=INPUT type="password" autocomplete="current-password" required bind:value=password/>
            </label>
            <p role="alert">{move || error.get().map(error_text)}</p>
            <button class=BUTTON disabled=move || pending.get()>"Log in"</button>
            <SocialButtons/>
            <a class="text-brand underline" rel="external" href=PAGE_FORGOT_EN>"Forgot your password?"</a>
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
            <a class="rounded border border-ink/30 px-4 py-2 text-center" rel="external" href={move || abs_social_start(provider, &here, common::model::enums::Locale::En)}>
                {format!("Continue with {}", provider.name())}
            </a>
        }
    };
    move || providers.get().into_iter().map(button).collect_view()
}

pub fn error_text(code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::InvalidCredentials => "The email address or password is incorrect.",
        ErrorCode::EmailUnconfirmed => "Confirm your email address first.",
        ErrorCode::AccountSuspended => "This account is suspended.",
        ErrorCode::InvalidEmail => "This email address is not valid.",
        ErrorCode::InvalidName => "Enter a name.",
        ErrorCode::NotFound => "This no longer exists. Reload the page.",
        ErrorCode::SocialLoginFailed => "Signing in failed. Try again.",
        ErrorCode::SocialEmailMissing => "Your account there has no verified email address. Use another way to log in.",
        ErrorCode::TooManyRequests => "Too many attempts. Try again later.",
        _ => "Something went wrong. Try again.",
    }
}
