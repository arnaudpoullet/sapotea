//! The signed-in user's own details.

use crate::auth::{BUTTON, Form, FormState, LINK, PhoneField, User, is_welcome};
use crate::i18n::{Locale, td_string};
use crate::paths::Page;
use common::client;
use common::model::auth::{PhoneStatus, PhoneVerification, UpdatePhoneRequest};
use common::model::phone::Phone;
use common::routes::{ABS_PHONE, ABS_PHONE_VERIFICATION};
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::time::Duration;

const POLL_EVERY: Duration = Duration::from_secs(3);
// Codes last 15 minutes.
const MAX_POLLS: u32 = 15 * 60 / 3;
/// The server gives the same code until 5 minutes before it expires, so a link always has at least 3 left.
const RENEW_EVERY: Duration = Duration::from_secs(2 * 60);
/// After a tap, the link stays the same for 3 minutes: a new code would cancel the message being sent.
const POLLS_BEFORE_RENEWAL: u32 = 3 * 60 / 3;

#[component]
pub fn Account() -> impl IntoView {
    let locale = expect_context::<Locale>();
    let user = expect_context::<User>();
    // Not on the user itself, or saving would rebuild the form.
    let signed_in = Memo::new(move |_| user.with(Option::is_some));
    move || match signed_in.get() {
        true => view! { <PhoneForm/> }.into_any(),
        false => view! { <a class=LINK href=Page::Login.path(locale)>{td_string!(locale, auth.login).to_string()}</a> }.into_any(),
    }
}

fn typed(phone: Option<&Phone>) -> String {
    phone.map(|phone| phone.as_str().to_owned()).unwrap_or_default()
}

#[component]
fn PhoneForm() -> impl IntoView {
    let locale = expect_context::<Locale>();
    let user = expect_context::<User>();
    let current = move || user.with(|user| user.as_ref().and_then(|user| user.phone.clone()));
    let phone = RwSignal::new(typed(untrack(current).as_ref()));
    let state = FormState::new();
    let saved = RwSignal::new(false);
    let status = RwSignal::new(None::<PhoneStatus>);
    let refresh = move || {
        spawn_local(async move {
            // Without an answer, verifying is not offered.
            if let Ok(loaded) = client::get::<PhoneStatus>(ABS_PHONE).await {
                status.try_set(Some(loaded));
            }
        });
    };
    Effect::new(move |_| refresh());
    let on_submit = move |()| {
        let request = UpdatePhoneRequest { phone: phone.get_untracked() };
        let accepted = Phone::parse(&request.phone);
        saved.set(false);
        state.run(async move { client::put_empty(ABS_PHONE, &request).await }, move |()| {
            phone.set(typed(accepted.as_ref()));
            user.update(|user| {
                if let Some(user) = user {
                    user.phone = accepted;
                }
            });
            saved.set(true);
            refresh();
        });
    };
    let verified = Memo::new(move |_| status.with(|status| status.as_ref().is_some_and(|status| status.verified)));
    let to_verify = Memo::new(move |_| status.with(|status| status.as_ref().filter(|status| status.can_verify && !status.verified).and_then(|status| status.phone.clone())));
    view! {
        <Form title=td_string!(locale, auth.account_title).to_string() submit=td_string!(locale, auth.save).to_string() state on_submit>
            <Show when=move || current().is_none()>
                <p>{td_string!(locale, auth.phone_missing).to_string()}</p>
            </Show>
            <PhoneField value=phone/>
            <Show when=move || verified.get()>
                <p role="status">"✓ " {td_string!(locale, auth.verified).to_string()}</p>
            </Show>
            <Show when=move || saved.get()>
                <p role="status">{td_string!(locale, auth.phone_saved).to_string()}</p>
            </Show>
        </Form>
        // A new number needs a new link, because it cancels the earlier code.
        {move || to_verify.get().map(|phone| view! { <VerifyPhone phone refresh/> })}
    }
}

/// A link that opens WhatsApp. It is ready before the tap, because browsers block windows that
/// open after waiting for the network.
#[component]
fn VerifyPhone(phone: Phone, #[prop(into)] refresh: Callback<()>) -> impl IntoView {
    let locale = expect_context::<Locale>();
    let url = RwSignal::new(None::<String>);
    // Counts down while we wait for the message.
    let polls_left = RwSignal::new(0_u32);
    let prepare = move || {
        spawn_local(async move {
            if let Ok(PhoneVerification { url: prepared }) = client::post(ABS_PHONE_VERIFICATION, &()).await {
                url.try_set(Some(prepared));
            }
        });
    };
    let poll = move || {
        let left = polls_left.get_untracked();
        if left == 0 || document().hidden() {
            return;
        }
        polls_left.set(left - 1);
        refresh.run(());
    };
    let renew = move || {
        if polls_left.get_untracked() <= MAX_POLLS - POLLS_BEFORE_RENEWAL {
            prepare();
        }
    };
    Effect::new(move |_| {
        prepare();
        for (action, every) in [(Callback::new(move |()| poll()), POLL_EVERY), (Callback::new(move |()| renew()), RENEW_EVERY)] {
            if let Ok(handle) = set_interval_with_handle(move || action.run(()), every) {
                on_cleanup(move || handle.clear());
            }
        }
    });
    view! {
        <section class="mx-auto mt-8 flex max-w-sm flex-col gap-4">
            {move || url.get().map(|url| view! {
                <p>{td_string!(locale, auth.verify_hint, phone = phone.as_str()).to_string()}</p>
                <a class=format!("{BUTTON} text-center") href=url target="_blank" rel="noopener external" on:click=move |_| polls_left.set(MAX_POLLS)>
                    {td_string!(locale, auth.verify).to_string()}
                </a>
            })}
            {is_welcome().then(|| view! { <a class=LINK href=Page::Home.path(locale)>{td_string!(locale, auth.later).to_string()}</a> })}
        </section>
    }
}
