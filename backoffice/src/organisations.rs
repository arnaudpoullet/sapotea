use crate::i18n::{Locale, t, td_string, use_i18n};
use crate::session::{BUTTON, INPUT, error_text, reload};
use common::client;
use common::model::enums::OrganisationRole;
use common::model::error::ErrorCode;
use common::model::organisation::{BackofficeMe, InviteRequest, Member, SentInvitation, Team};
use common::routes::{BACKOFFICE_MOUNT, abs_accept_invitation, abs_invitation, abs_invitations, abs_member, abs_team};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::use_params_map;
use uuid::Uuid;

fn role_name(locale: Locale, role: OrganisationRole) -> String {
    match role {
        OrganisationRole::Owner => td_string!(locale, common.owner).to_string(),
        OrganisationRole::Member => td_string!(locale, common.member).to_string(),
    }
}

fn stored_locale(locale: Locale) -> common::model::enums::Locale {
    match locale {
        Locale::fr => common::model::enums::Locale::Fr,
        Locale::en => common::model::enums::Locale::En,
    }
}

#[component]
pub fn Home() -> impl IntoView {
    let i18n = use_i18n();
    let BackofficeMe { memberships, invitations, .. } = expect_context();
    let error = RwSignal::new(None::<ErrorCode>);
    let nothing = memberships.is_empty() && invitations.is_empty();
    let session = expect_context();
    let accept = move |id: Uuid| {
        spawn_local(async move {
            match client::post_empty(&abs_accept_invitation(id), &()).await {
                Ok(()) => reload(session),
                Err(code) => error.set(Some(code)),
            }
        });
    };
    let invitations = invitations.into_iter().map(|invitation| {
        view! {
            <li class="flex items-center gap-4">
                <span>{invitation.organisation_name} " (" {move || role_name(i18n.get_locale(), invitation.role)} ")"</span>
                <button class=BUTTON on:click=move |_| accept(invitation.id)>{t!(i18n, common.accept)}</button>
            </li>
        }
    });
    let memberships = memberships.into_iter().map(|membership| {
        view! {
            <li>
                <A href=format!("{BACKOFFICE_MOUNT}/organisations/{}", membership.organisation_id) attr:class="text-brand underline">{membership.organisation_name}</A>
            </li>
        }
    });
    view! {
        {nothing.then(|| view! { <p>{t!(i18n, common.no_organisation)}</p> })}
        <ul class="flex flex-col gap-4">{invitations.collect_view()} {memberships.collect_view()}</ul>
        <p role="alert">{move || error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
    }
}

#[component]
pub fn OrganisationPage() -> impl IntoView {
    let parameters = use_params_map();
    let me = StoredValue::new(expect_context::<BackofficeMe>());
    let membership = move || {
        let id: Uuid = parameters.with(|parameters| parameters.get("organisation_id"))?.parse().ok()?;
        me.with_value(|me| me.memberships.iter().find(|membership| membership.organisation_id == id).cloned())
    };
    move || match membership() {
        Some(membership) => view! {
            <h1 class="text-3xl">{membership.organisation_name}</h1>
            <TeamView organisation_id=membership.organisation_id is_owner=membership.role == OrganisationRole::Owner/>
        }
        .into_any(),
        None => view! { <crate::NotFound/> }.into_any(),
    }
}

#[component]
fn TeamView(organisation_id: Uuid, is_owner: bool) -> impl IntoView {
    let i18n = use_i18n();
    let team = RwSignal::new(None::<Team>);
    let error = RwSignal::new(None::<ErrorCode>);
    let email = RwSignal::new(String::new());
    let pending = RwSignal::new(false);

    // The user may have left the page before an answer arrives, hence `try_set`.
    let refresh = move || {
        spawn_local(async move {
            match client::get(&abs_team(organisation_id)).await {
                Ok(loaded) => drop(team.try_set(Some(loaded))),
                Err(code) => drop(error.try_set(Some(code))),
            }
        });
    };
    let remove = move |path: String| {
        error.set(None);
        spawn_local(async move {
            match client::delete(&path).await {
                Ok(()) => refresh(),
                Err(code) => drop(error.try_set(Some(code))),
            }
        });
    };
    let invite = move |event: SubmitEvent| {
        event.prevent_default();
        if pending.get_untracked() {
            return;
        }
        pending.set(true);
        error.set(None);
        let request = InviteRequest {
            email: email.get_untracked(),
            locale: stored_locale(i18n.get_locale_untracked()),
        };
        spawn_local(async move {
            let result = client::post_empty(&abs_invitations(organisation_id), &request).await;
            if pending.try_set(false).is_some() {
                return;
            }
            match result {
                Ok(()) => {
                    email.set(String::new());
                    refresh();
                }
                Err(code) => error.set(Some(code)),
            }
        });
    };
    let remove_member = move |user_id: Uuid| {
        let question = td_string!(i18n.get_locale_untracked(), common.confirm_removal).to_string();
        if window().confirm_with_message(&question).unwrap_or(false) {
            remove(abs_member(organisation_id, user_id));
        }
    };
    Effect::new(move |_| refresh());

    let member_row = move |member: Member| {
        let removable = is_owner && member.role == OrganisationRole::Member;
        view! {
            <li class="flex flex-wrap items-center gap-4">
                <span class="grow">{member.first_name} " " {member.last_name} " - " {member.email}</span>
                <span>{move || role_name(i18n.get_locale(), member.role)}</span>
                {removable.then(|| view! { <button on:click=move |_| remove_member(member.user_id)>{t!(i18n, common.remove)}</button> })}
            </li>
        }
    };
    let invitation_row = move |invitation: SentInvitation| {
        let path = abs_invitation(organisation_id, invitation.id);
        view! {
            <li class="flex flex-wrap items-center gap-4">
                <span class="grow">{invitation.email}</span>
                <span>{t!(i18n, common.invited)}</span>
                {is_owner.then(|| view! { <button on:click=move |_| remove(path.clone())>{t!(i18n, common.cancel)}</button> })}
            </li>
        }
    };
    view! {
        <ul class="my-4 flex max-w-2xl flex-col gap-4">
            {move || team.get().map(|team| view! {
                {team.members.into_iter().map(member_row).collect_view()}
                {team.invitations.into_iter().map(invitation_row).collect_view()}
            })}
        </ul>
        {is_owner.then(|| view! {
            <form class="flex max-w-2xl flex-wrap items-end gap-4" on:submit=invite>
                <label class="flex grow flex-col gap-1">
                    {t!(i18n, common.invite_email)}
                    <input class=INPUT type="email" required bind:value=email/>
                </label>
                <button class=BUTTON disabled=move || pending.get()>{t!(i18n, common.invite)}</button>
            </form>
        })}
        <p role="alert">{move || error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
    }
}
