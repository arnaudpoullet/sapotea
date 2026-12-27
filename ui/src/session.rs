//! Shows the app to a signed-in user, and the login form to anyone else. The API makes the
//! same checks on every request: this only decides what to display.

use crate::style::{BUTTON, INPUT};
use common::client;
use common::model::auth::{AuthUser, LoginRequest};
use common::model::enums::{Locale, SocialProvider};
use common::model::error::ErrorCode;
use common::model::organisation::BackofficeMe;
use common::routes::{ABS_ADMIN_ME, ABS_BACKOFFICE_ME, ABS_LOGIN, ABS_LOGOUT, ABS_SOCIAL_PROVIDERS, QUERY_LOGIN_ERROR, abs_social_start};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::hooks::use_query_map;
use serde::de::DeserializeOwned;
use std::marker::PhantomData;

/// What an app's auth-gate endpoint says about the signed-in user.
pub trait Me: Clone + DeserializeOwned + Send + Sync + 'static {
    const PATH: &'static str;

    fn user(&self) -> &AuthUser;
}

impl Me for AuthUser {
    const PATH: &'static str = ABS_ADMIN_ME;

    fn user(&self) -> &AuthUser {
        self
    }
}

impl Me for BackofficeMe {
    const PATH: &'static str = ABS_BACKOFFICE_ME;

    fn user(&self) -> &AuthUser {
        &self.user
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Session<M> {
    Loading,
    SignedOut,
    /// Signed in, but not allowed to use this app.
    Denied,
    Failed,
    SignedIn(M),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionTexts {
    pub email: &'static str,
    pub password: &'static str,
    pub login: &'static str,
    pub logout: &'static str,
    /// Precedes the name of a social login provider.
    pub continue_with: &'static str,
}

async fn load<M: Me>() -> Session<M> {
    match client::get(M::PATH).await {
        Ok(me) => Session::SignedIn(me),
        Err(ErrorCode::Unauthorized) => Session::SignedOut,
        Err(ErrorCode::Forbidden) => Session::Denied,
        Err(_) => Session::Failed,
    }
}

pub fn reload<M: Me>(session: RwSignal<Session<M>>) {
    spawn_local(async move { session.set(load().await) });
}

/// Provides `M` and its `RwSignal<Session<M>>` to the children as contexts.
#[component]
pub fn Gate<M: Me>(
    #[prop(into)] texts: Signal<SessionTexts>,
    /// The language of the emails that a social login may send.
    #[prop(into)]
    locale: Signal<Locale>,
    #[prop(into)] error_text: Callback<ErrorCode, String>,
    #[prop(into)] on_login: Callback<AuthUser>,
    /// Shown under the login form.
    #[prop(into)]
    links: ViewFn,
    // Leptos requires a prop to mention `M`.
    #[prop(optional)] _me: PhantomData<M>,
    children: ChildrenFn,
) -> impl IntoView {
    let session = RwSignal::new(Session::<M>::Loading);
    Effect::new(move |_| reload(session));
    move || match session.get() {
        Session::Loading => ().into_any(),
        Session::SignedOut => view! { <Login session texts locale error_text on_login links=links.clone()/> }.into_any(),
        Session::Denied => view! {
            <p>{move || error_text.run(ErrorCode::Forbidden)}</p>
            <Logout session texts/>
        }
        .into_any(),
        Session::Failed => view! { <p>{move || error_text.run(ErrorCode::Internal)}</p> }.into_any(),
        Session::SignedIn(me) => {
            let name = format!("{} {}", me.user().first_name, me.user().last_name);
            provide_context(me);
            provide_context(session);
            view! {
                <p class="flex gap-4">
                    <span class="grow">{name}</span>
                    <Logout session texts/>
                </p>
                {children()}
            }
        }
        .into_any(),
    }
}

#[component]
fn Logout<M: Me>(session: RwSignal<Session<M>>, texts: Signal<SessionTexts>) -> impl IntoView {
    let log_out = move |_| {
        spawn_local(async move {
            if client::post_empty(ABS_LOGOUT, &()).await.is_ok() {
                session.set(Session::SignedOut);
            }
        });
    };
    view! { <button on:click=log_out>{move || texts.get().logout}</button> }
}

#[component]
fn Login<M: Me>(
    session: RwSignal<Session<M>>,
    texts: Signal<SessionTexts>,
    locale: Signal<Locale>,
    error_text: Callback<ErrorCode, String>,
    on_login: Callback<AuthUser>,
    links: ViewFn,
) -> impl IntoView {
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
                    on_login.run(user);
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
                {move || texts.get().email}
                <input class=INPUT type="email" autocomplete="username" required bind:value=email/>
            </label>
            <label class="flex flex-col gap-1">
                {move || texts.get().password}
                <input class=INPUT type="password" autocomplete="current-password" required bind:value=password/>
            </label>
            <p role="alert">{move || error.get().map(|code| error_text.run(code))}</p>
            <button class=BUTTON disabled=move || pending.get()>{move || texts.get().login}</button>
            <SocialButtons texts locale/>
            {links.run()}
        </form>
    }
}

/// Why the social login that led back here failed.
fn social_error() -> Option<ErrorCode> {
    use_query_map().with_untracked(|query| query.get(QUERY_LOGIN_ERROR))?.parse().ok()
}

/// One link per provider the server has credentials for.
#[component]
fn SocialButtons(texts: Signal<SessionTexts>, locale: Signal<Locale>) -> impl IntoView {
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
            <a class="rounded border border-ink/30 px-4 py-2 text-center" rel="external" href={move || abs_social_start(provider, &here, locale.get())}>
                {move || format!("{} {}", texts.get().continue_with, provider.name())}
            </a>
        }
    };
    move || providers.get().into_iter().map(button).collect_view()
}
