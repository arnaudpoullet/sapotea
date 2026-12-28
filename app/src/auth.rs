use crate::i18n::{Locale, td_string};
use crate::paths::{Page, QUERY_WELCOME, after_login, login_from};
use common::client;
use common::model::auth::{AuthUser, ConfirmRequest, EmailRequest, LoginRequest, PhoneStatus, RegisterRequest, ResetPasswordRequest};
use common::model::enums::SocialProvider;
use common::model::error::ErrorCode;
use common::routes::{
    ABS_CONFIRM, ABS_FORGOT_PASSWORD, ABS_LOGIN, ABS_LOGOUT, ABS_PHONE, ABS_REGISTER, ABS_RESEND_CONFIRMATION, ABS_RESET_PASSWORD, ABS_SOCIAL_PROVIDERS, QUERY_LOGIN_ERROR, QUERY_NEXT,
    abs_social_start,
};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_meta::Title;
use leptos_router::components::A;
use leptos_router::hooks::{use_location, use_navigate, use_query_map};

pub const BUTTON: &str = "rounded bg-brand px-4 py-2 text-paper disabled:opacity-50";
pub const LINK: &str = "text-brand underline";

pub type User = RwSignal<Option<AuthUser>>;

/// The server knows the user from the session cookie and passes it to the browser in the page.
pub fn provide_user() {
    let user = SharedValue::new(session_user).into_inner();
    provide_context::<User>(RwSignal::new(user));
}

#[cfg(feature = "ssr")]
fn session_user() -> Option<AuthUser> {
    use_context::<http::request::Parts>()?.extensions.get().cloned()
}

#[cfg(not(feature = "ssr"))]
fn session_user() -> Option<AuthUser> {
    None
}

pub fn error_text(locale: Locale, code: ErrorCode) -> String {
    match code {
        ErrorCode::InvalidEmail => td_string!(locale, auth.invalid_email).to_string(),
        ErrorCode::InvalidName => td_string!(locale, auth.invalid_name).to_string(),
        ErrorCode::InvalidPassword => td_string!(locale, auth.invalid_password).to_string(),
        ErrorCode::InvalidPhone => td_string!(locale, auth.invalid_phone).to_string(),
        ErrorCode::PhoneRequired => td_string!(locale, auth.phone_missing).to_string(),
        ErrorCode::InvalidCredentials => td_string!(locale, auth.invalid_credentials).to_string(),
        ErrorCode::EmailUnconfirmed => td_string!(locale, auth.email_unconfirmed).to_string(),
        ErrorCode::AccountSuspended => td_string!(locale, auth.account_suspended).to_string(),
        ErrorCode::InvalidToken => td_string!(locale, auth.invalid_token).to_string(),
        ErrorCode::SocialLoginFailed => td_string!(locale, auth.social_login_failed).to_string(),
        ErrorCode::SocialEmailMissing => td_string!(locale, auth.social_email_missing).to_string(),
        ErrorCode::TooManyRequests => td_string!(locale, auth.too_many_requests).to_string(),
        ErrorCode::InvalidValue => td_string!(locale, requests.invalid_value).to_string(),
        ErrorCode::InvalidUrl => td_string!(locale, requests.invalid_url).to_string(),
        ErrorCode::TooManyOpenRequests => td_string!(locale, requests.too_many).to_string(),
        ErrorCode::Outdated => td_string!(locale, requests.outdated).to_string(),
        ErrorCode::PaymentUnavailable => td_string!(locale, requests.payment_unavailable).to_string(),
        ErrorCode::InvalidRequest
        | ErrorCode::Unauthorized
        | ErrorCode::Forbidden
        | ErrorCode::NotFound
        | ErrorCode::AlreadyMember
        | ErrorCode::OfferExists
        | ErrorCode::NoCarrier
        | ErrorCode::NoPrice
        | ErrorCode::PaymentChecking
        | ErrorCode::SizeUsed
        | ErrorCode::OfferTooLow
        | ErrorCode::ReferenceUsed
        | ErrorCode::PriceDiffers
        | ErrorCode::ParcelHeld
        | ErrorCode::WrongCode
        | ErrorCode::CodeLocked
        | ErrorCode::Internal => td_string!(locale, auth.internal).to_string(),
    }
}

#[derive(Clone, Copy)]
pub struct FormState {
    pub pending: RwSignal<bool>,
    pub error: RwSignal<Option<ErrorCode>>,
}

impl FormState {
    pub fn new() -> Self {
        Self {
            pending: RwSignal::new(false),
            error: RwSignal::new(None),
        }
    }

    /// The user may leave the page before the answer arrives, hence `try_set`.
    pub fn run<T: 'static>(self, call: impl Future<Output = Result<T, ErrorCode>> + 'static, done: impl FnOnce(T) + 'static) {
        if self.pending.get_untracked() {
            return;
        }
        self.pending.set(true);
        self.error.set(None);
        spawn_local(async move {
            let result = call.await;
            if self.pending.try_set(false).is_some() {
                return;
            }
            match result {
                Ok(value) => done(value),
                Err(code) => self.error.set(Some(code)),
            }
        });
    }
}

/// `method="post"` matters before hydration: the browser's default would put the password in the URL.
#[component]
pub fn Form(title: String, submit: String, state: FormState, #[prop(into)] on_submit: Callback<()>, children: Children) -> impl IntoView {
    let locale = expect_context::<Locale>();
    let handle = move |event: SubmitEvent| {
        event.prevent_default();
        on_submit.run(());
    };
    view! {
        <Title text=title.clone()/>
        <form method="post" class="mx-auto flex max-w-sm flex-col gap-4" on:submit=handle>
            <h1 class="text-3xl">{title}</h1>
            {children()}
            <p role="alert">{move || state.error.get().map(|code| error_text(locale, code))}</p>
            <button class=BUTTON disabled=move || state.pending.get()>{submit}</button>
        </form>
    }
}

#[component]
pub fn Field(label: String, kind: &'static str, autocomplete: &'static str, value: RwSignal<String>, #[prop(optional)] hint: Option<String>) -> impl IntoView {
    view! {
        <label class="flex flex-col gap-1">
            {label}
            <input class="rounded border border-ink/30 bg-white p-2" type=kind autocomplete=autocomplete required bind:value=value/>
            {hint.map(|hint| view! { <small>{hint}</small> })}
        </label>
    }
}

#[component]
fn EmailField(value: RwSignal<String>) -> impl IntoView {
    let locale = expect_context::<Locale>();
    view! { <Field label=td_string!(locale, auth.email).to_string() kind="email" autocomplete="username" value/> }
}

#[component]
pub fn PhoneField(value: RwSignal<String>) -> impl IntoView {
    let locale = expect_context::<Locale>();
    view! {
        <Field
            label=td_string!(locale, auth.phone).to_string()
            hint=td_string!(locale, auth.phone_hint).to_string()
            kind="tel"
            autocomplete="tel"
            value
        />
    }
}

#[component]
fn NewPasswordField(value: RwSignal<String>) -> impl IntoView {
    let locale = expect_context::<Locale>();
    view! {
        <Field
            label=td_string!(locale, auth.password).to_string()
            hint=td_string!(locale, auth.password_hint).to_string()
            kind="password"
            autocomplete="new-password"
            value
        />
    }
}

/// Replaces a form once it has succeeded.
#[component]
fn Done(message: String, #[prop(optional, into)] login_href: Option<String>) -> impl IntoView {
    let locale = expect_context::<Locale>();
    view! {
        <div class="mx-auto flex max-w-sm flex-col gap-4" role="status">
            <p>{message}</p>
            {login_href.map(|href| view! { <a class=LINK href=href>{td_string!(locale, auth.login).to_string()}</a> })}
        </div>
    }
}

#[component]
pub fn AccountMenu() -> impl IntoView {
    let locale = expect_context::<Locale>();
    let user = expect_context::<User>();
    let log_out = move |_| {
        spawn_local(async move {
            if client::post_empty(ABS_LOGOUT, &()).await.is_ok() {
                user.set(None);
            }
        });
    };
    move || match user.get() {
        Some(user) => view! {
            <A href=Page::Account.path(locale)>{user.first_name}</A>
            <button on:click=log_out>{td_string!(locale, auth.logout).to_string()}</button>
        }
        .into_any(),
        None => view! { <A href=Page::Login.path(locale)>{td_string!(locale, auth.login).to_string()}</A> }.into_any(),
    }
}

#[component]
pub fn Login() -> impl IntoView {
    let locale = expect_context::<Locale>();
    let user = expect_context::<User>();
    let (email, password) = (RwSignal::new(String::new()), RwSignal::new(String::new()));
    let state = FormState::new();
    state.error.set(use_query_map().with_untracked(|query| query.get(QUERY_LOGIN_ERROR)).and_then(|code| code.parse().ok()));
    let resent = RwSignal::new(false);
    let navigate = use_navigate();
    let welcome = is_welcome();
    let next = StoredValue::new(next_from_url(locale));
    let on_submit = move |()| {
        let navigate = navigate.clone();
        let request = LoginRequest {
            email: email.get_untracked(),
            password: password.get_untracked(),
        };
        let call = async move {
            let signed_in = client::post(ABS_LOGIN, &request).await?;
            // Without an answer, the user can still verify their phone later.
            let ask = welcome && client::get::<PhoneStatus>(ABS_PHONE).await.is_ok_and(|status| status.can_verify && !status.verified);
            Ok((signed_in, ask))
        };
        state.run(call, move |(signed_in, ask)| {
            user.set(Some(signed_in));
            let next = if ask { Page::Account.welcome_path(locale) } else { next.get_value() };
            navigate(&next, Default::default());
        });
    };
    let resend = move |_| {
        let request = EmailRequest { email: email.get_untracked() };
        state.run(async move { client::post_empty(ABS_RESEND_CONFIRMATION, &request).await }, move |()| resent.set(true));
    };
    view! {
        <Form title=td_string!(locale, auth.login_title).to_string() submit=td_string!(locale, auth.login).to_string() state on_submit>
            <EmailField value=email/>
            <Field label=td_string!(locale, auth.password).to_string() kind="password" autocomplete="current-password" value=password/>
            <Show when=move || state.error.get() == Some(ErrorCode::EmailUnconfirmed)>
                <button type="button" class=LINK on:click=resend>{td_string!(locale, auth.resend).to_string()}</button>
            </Show>
            <Show when=move || resent.get()>
                <p role="status">{td_string!(locale, auth.registered).to_string()}</p>
            </Show>
            <SocialButtons/>
            <a class=LINK href=Page::ForgotPassword.path(locale)>{td_string!(locale, auth.forgot).to_string()}</a>
            <a class=LINK href=Page::Register.path(locale)>{td_string!(locale, auth.register).to_string()}</a>
        </Form>
    }
}

#[component]
pub fn Register() -> impl IntoView {
    let locale = expect_context::<Locale>();
    let (email, password) = (RwSignal::new(String::new()), RwSignal::new(String::new()));
    let (first_name, last_name) = (RwSignal::new(String::new()), RwSignal::new(String::new()));
    let phone = RwSignal::new(String::new());
    let state = FormState::new();
    let done = RwSignal::new(false);
    let on_submit = move |()| {
        let request = RegisterRequest {
            email: email.get_untracked(),
            password: password.get_untracked(),
            first_name: first_name.get_untracked(),
            last_name: last_name.get_untracked(),
            phone: phone.get_untracked(),
            locale: locale.into(),
        };
        state.run(async move { client::post_empty(ABS_REGISTER, &request).await }, move |()| done.set(true));
    };
    view! {
        <Show when=move || !done.get() fallback=move || view! { <Done message=td_string!(locale, auth.registered).to_string()/> }>
            <Form title=td_string!(locale, auth.register_title).to_string() submit=td_string!(locale, auth.register).to_string() state on_submit>
                <Field label=td_string!(locale, auth.first_name).to_string() kind="text" autocomplete="given-name" value=first_name/>
                <Field label=td_string!(locale, auth.last_name).to_string() kind="text" autocomplete="family-name" value=last_name/>
                <EmailField value=email/>
                <PhoneField value=phone/>
                <NewPasswordField value=password/>
                <SocialButtons/>
            </Form>
        </Show>
    }
}

/// One link per provider the server has credentials for.
#[component]
fn SocialButtons() -> impl IntoView {
    let locale = expect_context::<Locale>();
    let next = StoredValue::new(next_from_url(locale));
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
        let url = abs_social_start(provider, &next.get_value(), locale.into());
        let label = format!("{} {}", td_string!(locale, auth.continue_with), provider.name());
        view! { <a class="rounded border border-ink/30 px-4 py-2 text-center" rel="external" href=url>{label}</a> }
    };
    move || providers.get().into_iter().map(button).collect_view()
}

fn next_from_url(locale: Locale) -> String {
    after_login(use_query_map().with_untracked(|query| query.get(QUERY_NEXT)), locale)
}

/// For pages that need an account. The login leads back to them.
#[component]
pub fn LoginLink() -> impl IntoView {
    let locale = expect_context::<Locale>();
    let pathname = use_location().pathname;
    view! { <a class=LINK href=move || login_from(&pathname.get(), locale)>{td_string!(locale, auth.login)}</a> }
}

pub fn is_welcome() -> bool {
    use_query_map().with_untracked(|query| query.get(QUERY_WELCOME)).is_some()
}

fn token_from_url() -> String {
    use_query_map().with_untracked(|query| query.get("token")).unwrap_or_default()
}

/// Confirms on a click, not on arrival: mail scanners open every link.
#[component]
pub fn Confirm() -> impl IntoView {
    let locale = expect_context::<Locale>();
    let token = StoredValue::new(token_from_url());
    let state = FormState::new();
    let done = RwSignal::new(false);
    let on_submit = move |()| {
        let request = ConfirmRequest { token: token.get_value() };
        state.run(async move { client::post_empty(ABS_CONFIRM, &request).await }, move |()| done.set(true));
    };
    view! {
        <Show when=move || !done.get() fallback=move || view! { <Done message=td_string!(locale, auth.confirmed).to_string() login_href=Page::Login.welcome_path(locale)/> }>
            <Form title=td_string!(locale, auth.confirm_title).to_string() submit=td_string!(locale, auth.confirm).to_string() state on_submit>
                ""
            </Form>
        </Show>
    }
}

#[component]
pub fn ForgotPassword() -> impl IntoView {
    let locale = expect_context::<Locale>();
    let email = RwSignal::new(String::new());
    let state = FormState::new();
    let done = RwSignal::new(false);
    let on_submit = move |()| {
        let request = EmailRequest { email: email.get_untracked() };
        state.run(async move { client::post_empty(ABS_FORGOT_PASSWORD, &request).await }, move |()| done.set(true));
    };
    view! {
        <Show when=move || !done.get() fallback=move || view! { <Done message=td_string!(locale, auth.link_sent).to_string()/> }>
            <Form title=td_string!(locale, auth.forgot_title).to_string() submit=td_string!(locale, auth.send_link).to_string() state on_submit>
                <EmailField value=email/>
            </Form>
        </Show>
    }
}

#[component]
pub fn ResetPassword() -> impl IntoView {
    let locale = expect_context::<Locale>();
    let token = StoredValue::new(token_from_url());
    let password = RwSignal::new(String::new());
    let state = FormState::new();
    let done = RwSignal::new(false);
    let on_submit = move |()| {
        let request = ResetPasswordRequest {
            token: token.get_value(),
            password: password.get_untracked(),
        };
        state.run(async move { client::post_empty(ABS_RESET_PASSWORD, &request).await }, move |()| done.set(true));
    };
    view! {
        <Show when=move || !done.get() fallback=move || view! { <Done message=td_string!(locale, auth.password_changed).to_string() login_href=Page::Login.path(locale)/> }>
            <Form title=td_string!(locale, auth.reset_title).to_string() submit=td_string!(locale, auth.save).to_string() state on_submit>
                <NewPasswordField value=password/>
            </Form>
        </Show>
    }
}
