use crate::session::error_text;
use common::client;
use common::model::auth::UpdatePhoneRequest;
use common::model::error::ErrorCode;
use common::routes::ABS_ADMIN_PHONE_RELEASE;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use ui::action::Action;
use ui::style::{BUTTON, INPUT};

/// A verified number belongs to one account, until an admin releases it here.
#[component]
pub fn PhonesPage() -> impl IntoView {
    let action = Action::default();
    let phone = RwSignal::new(String::new());
    let released = RwSignal::new(false);
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        released.set(false);
        let request = UpdatePhoneRequest { phone: phone.get_untracked() };
        action.run(async move { client::post_empty(ABS_ADMIN_PHONE_RELEASE, &request).await }, move |()| {
            phone.set(String::new());
            released.set(true);
        });
    };
    let error = move || {
        action.error.get().map(|code| match code {
            ErrorCode::NotFound => "No account has verified this number.",
            _ => error_text(code),
        })
    };
    view! {
        <h1 class="text-3xl">"Phone numbers"</h1>
        <p class="my-4 max-w-xl">
            "A number can be verified for one account only. Release it when it has changed hands, or was verified for the wrong account. "
            "The account keeps the number, but unverified, and another account can then verify it."
        </p>
        <form class="flex max-w-xl flex-wrap items-end gap-4" on:submit=submit>
            <label class="flex grow flex-col gap-1">"Phone number" <input class=INPUT type="tel" required placeholder="+221 77 123 45 67" bind:value=phone/></label>
            <button class=BUTTON disabled=move || action.pending.get()>"Release"</button>
        </form>
        <p role="status">{move || released.get().then_some("Released.")}</p>
        <p role="alert">{error}</p>
    }
}
