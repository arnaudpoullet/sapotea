use crate::session::error_text;
use common::client;
use common::model::carrier::CarrierStatus;
use common::model::enums::Locale;
use common::model::error::ErrorCode;
use common::model::organisation::{CreateOrganisationRequest, InviteRequest, OrganisationSummary};
use common::routes::{ABS_ADMIN_ORGANISATIONS, abs_carrier_status, abs_owner_invitation};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;
use ui::style::{BUTTON, INPUT};
use uuid::Uuid;

#[component]
pub fn Organisations() -> impl IntoView {
    let list = RwSignal::new(Vec::<OrganisationSummary>::new());
    let error = RwSignal::new(None::<ErrorCode>);
    let pending = RwSignal::new(false);
    let (name, email) = (RwSignal::new(String::new()), RwSignal::new(String::new()));
    let locale = RwSignal::new(Locale::default().as_ref().to_owned());

    let refresh = move || {
        spawn_local(async move {
            match client::get(ABS_ADMIN_ORGANISATIONS).await {
                Ok(loaded) => list.set(loaded),
                Err(code) => error.set(Some(code)),
            }
        });
    };
    let invite_request = move |email: String| InviteRequest {
        email,
        locale: locale.get_untracked().parse().unwrap_or_default(),
    };
    let create = move |event: SubmitEvent| {
        event.prevent_default();
        if pending.get_untracked() {
            return;
        }
        pending.set(true);
        error.set(None);
        let request = CreateOrganisationRequest {
            name: name.get_untracked(),
            owner: invite_request(email.get_untracked()),
        };
        spawn_local(async move {
            match client::post_empty(ABS_ADMIN_ORGANISATIONS, &request).await {
                Ok(()) => {
                    name.set(String::new());
                    email.set(String::new());
                    refresh();
                }
                Err(code) => error.set(Some(code)),
            }
            pending.set(false);
        });
    };
    let invite_again = move |organisation: &OrganisationSummary, current: &str| {
        let Ok(Some(email)) = window().prompt_with_message_and_default("Send the owner's invitation to:", current) else {
            return;
        };
        let path = abs_owner_invitation(organisation.id);
        let request = invite_request(email);
        error.set(None);
        spawn_local(async move {
            match client::post_empty(&path, &request).await {
                Ok(()) => refresh(),
                Err(code) => error.set(Some(code)),
            }
        });
    };
    let set_status = move |id: Uuid, status: CarrierStatus| {
        error.set(None);
        spawn_local(async move {
            if let Err(code) = client::put_empty(&abs_carrier_status(id), &status).await {
                error.set(Some(code));
            }
            refresh();
        });
    };
    Effect::new(move |_| refresh());

    let row = move |organisation: OrganisationSummary| {
        let OrganisationSummary { id, active, preferred, .. } = organisation;
        let owner = match (organisation.owner_email.clone(), organisation.invited_owner_email.clone()) {
            (Some(email), _) => view! { <span>{email}</span> }.into_any(),
            (None, Some(email)) => {
                let label = format!("{email} (invited)");
                let invited = organisation.clone();
                view! { <span>{label}</span> <button on:click=move |_| invite_again(&invited, &email)>"Invite again"</button> }.into_any()
            }
            (None, None) => "No owner".into_any(),
        };
        view! {
            <li class="flex flex-wrap items-center gap-4">
                <span class="grow font-bold">{organisation.name}</span>
                {owner}
                <span>{organisation.member_count} " people"</span>
                <label><input type="checkbox" checked=active on:change=move |_| set_status(id, CarrierStatus { active: !active, preferred })/> " Active"</label>
                <label><input type="checkbox" checked=preferred on:change=move |_| set_status(id, CarrierStatus { active, preferred: !preferred })/> " Preferred"</label>
            </li>
        }
    };
    view! {
        <h1 class="text-3xl">"Carriers"</h1>
        <p>"Customers are only offered active carriers. Preferred ones come first."</p>
        <ul class="my-4 flex max-w-3xl flex-col gap-4">{move || list.get().into_iter().map(row).collect_view()}</ul>
        <form class="flex max-w-3xl flex-wrap items-end gap-4" on:submit=create>
            <label class="flex flex-col gap-1">"Name" <input class=INPUT required bind:value=name/></label>
            <label class="flex flex-col gap-1">"Owner's email" <input class=INPUT type="email" required bind:value=email/></label>
            <label class="flex flex-col gap-1">
                "Email language"
                <select class=INPUT bind:value=locale>
                    <option value=Locale::Fr.as_ref().to_owned()>"French"</option>
                    <option value=Locale::En.as_ref().to_owned()>"English"</option>
                </select>
            </label>
            <button class=BUTTON disabled=move || pending.get()>"Create and invite"</button>
        </form>
        <p role="alert">{move || error.get().map(error_text)}</p>
    }
}
