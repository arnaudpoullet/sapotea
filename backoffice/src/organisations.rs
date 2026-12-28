use crate::i18n::{Locale, t, td_string, use_i18n};
use crate::session::{error_text, stored_locale};
use crate::shopper::ShopperSection;
use common::client;
use common::model::access::{Access, Permission, SiteScope};
use common::model::enums::{OrganisationKind, OrganisationRole};
use common::model::error::ErrorCode;
use common::model::organisation::{BackofficeMe, InviteMemberRequest, Member, Membership, SentInvitation, Team};
use common::model::site::Site;
use common::routes::{BACKOFFICE_MOUNT, abs_accept_invitation, abs_invitation, abs_invitations, abs_member, abs_sites, abs_team};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::use_params_map;
use strum::IntoEnumIterator;
use ui::session::{Session, reload};
use ui::style::{BUTTON, INPUT};
use uuid::Uuid;

fn role_name(locale: Locale, role: OrganisationRole) -> String {
    match role {
        OrganisationRole::Owner => td_string!(locale, common.owner).to_string(),
        OrganisationRole::Operations => td_string!(locale, common.operations).to_string(),
        OrganisationRole::Finance => td_string!(locale, common.finance).to_string(),
        OrganisationRole::Support => td_string!(locale, common.support).to_string(),
        OrganisationRole::PickupPoint => td_string!(locale, common.pickup_point).to_string(),
        OrganisationRole::Courier => td_string!(locale, common.courier).to_string(),
        OrganisationRole::Associate => td_string!(locale, common.associate).to_string(),
    }
}

fn role_names(locale: Locale, access: &Access) -> String {
    let names: Vec<String> = access.roles.iter().map(|role| role_name(locale, *role)).collect();
    names.join(", ")
}

/// Chooses what a member may do.
#[component]
fn AccessFields(access: RwSignal<Access>, sites: RwSignal<Option<Vec<Site>>>) -> impl IntoView {
    let i18n = use_i18n();
    let role_field = move |role: OrganisationRole| {
        let toggle = move |_| {
            access.update(|access| match access.roles.iter().position(|held| *held == role) {
                Some(index) => drop(access.roles.remove(index)),
                None => access.roles.push(role),
            });
        };
        view! {
            <label>
                <input type="checkbox" prop:checked=move || access.with(|access| access.roles.contains(&role)) on:change=toggle/>
                " " {move || role_name(i18n.get_locale(), role)}
            </label>
        }
    };
    let roles = OrganisationRole::iter().filter(|role| role.exists_in(OrganisationKind::Carrier) && *role != OrganisationRole::Owner);
    view! {
        <fieldset class="flex w-full flex-wrap gap-4">
            <legend>{t!(i18n, common.roles)}</legend>
            {roles.map(role_field).collect_view()}
        </fieldset>
        <SiteFields access sites/>
    }
}

/// Chooses where a member may do it.
#[component]
fn SiteFields(access: RwSignal<Access>, sites: RwSignal<Option<Vec<Site>>>) -> impl IntoView {
    let i18n = use_i18n();
    let everywhere = Memo::new(move |_| access.with(|access| access.sites == SiteScope::All));
    let toggle_all = move |_| access.update(|access| access.sites = if access.sites == SiteScope::All { SiteScope::Only(Vec::new()) } else { SiteScope::All });
    let site_field = move |site: Site| {
        let id = site.id;
        let chosen = move || access.with(|access| matches!(&access.sites, SiteScope::Only(sites) if sites.contains(&id)));
        let toggle = move |_| {
            access.update(|access| {
                let SiteScope::Only(sites) = &mut access.sites else { return };
                match sites.iter().position(|site| *site == id) {
                    Some(index) => drop(sites.remove(index)),
                    None => sites.push(id),
                }
            });
        };
        view! { <label><input type="checkbox" prop:checked=chosen on:change=toggle/> " " {site.details.name}</label> }
    };
    view! {
        <fieldset class="flex w-full flex-wrap gap-4">
            <legend>{t!(i18n, common.sites)}</legend>
            <label><input type="checkbox" prop:checked=move || everywhere.get() on:change=toggle_all/> " " {t!(i18n, common.all_sites)}</label>
            <Show when=move || !everywhere.get()>{move || sites.get().unwrap_or_default().into_iter().map(site_field).collect_view()}</Show>
        </fieldset>
    }
}

#[component]
pub fn Home() -> impl IntoView {
    let i18n = use_i18n();
    let BackofficeMe { memberships, invitations, .. } = expect_context();
    let error = RwSignal::new(None::<ErrorCode>);
    let nothing = memberships.is_empty() && invitations.is_empty();
    let session = expect_context::<RwSignal<Session<BackofficeMe>>>();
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
                <span>{invitation.organisation_name} " (" {move || role_names(i18n.get_locale(), &invitation.access)} ")"</span>
                <button class=BUTTON on:click=move |_| accept(invitation.id)>{t!(i18n, common.accept)}</button>
            </li>
        }
    });
    // The section below shows the shopper organisations.
    let carriers = memberships.into_iter().filter(|membership| membership.kind == OrganisationKind::Carrier).map(|membership| {
        view! {
            <li>
                <A href=format!("{BACKOFFICE_MOUNT}/organisations/{}", membership.organisation_id) attr:class="text-brand underline">{membership.organisation_name}</A>
            </li>
        }
    });
    view! {
        {nothing.then(|| view! { <p>{t!(i18n, common.no_organisation)}</p> })}
        <ul class="flex flex-col gap-4">{invitations.collect_view()} {carriers.collect_view()}</ul>
        <p role="alert">{move || error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
        <section class="my-8 flex flex-col gap-4"><ShopperSection/></section>
    }
}

/// A page about the organisation in the URL, if the user belongs to it.
pub fn organisation_page<V: IntoView + 'static>(content: impl Fn(Membership) -> V + Send + Sync + 'static) -> impl IntoView {
    let parameters = use_params_map();
    let me = StoredValue::new(expect_context::<BackofficeMe>());
    let membership = move || {
        let id: Uuid = parameters.with(|parameters| parameters.get("organisation_id"))?.parse().ok()?;
        me.with_value(|me| me.memberships.iter().find(|membership| membership.organisation_id == id).cloned())
    };
    move || match membership() {
        Some(membership) => view! {
            <h1 class="print:hidden text-3xl">{membership.organisation_name.clone()}</h1>
            <Sections membership=membership.clone()/>
            {content(membership)}
        }
        .into_any(),
        None => view! { <crate::NotFound/> }.into_any(),
    }
}

/// Links to the organisation's pages that the member may open.
#[component]
fn Sections(membership: Membership) -> impl IntoView {
    let i18n = use_i18n();
    let id = membership.organisation_id;
    // A shopper organisation has one page for now.
    let allows = |permission| membership.kind == OrganisationKind::Carrier && membership.allows(permission);
    let base = format!("{BACKOFFICE_MOUNT}/organisations/{id}");
    let class = "text-brand underline";
    view! {
        <nav class="print:hidden my-4 flex flex-wrap gap-4">
            {allows(Permission::TeamView).then(|| view! { <A href=base.clone() exact=true attr:class=class>{t!(i18n, common.team)}</A> })}
            {allows(Permission::ParcelsView).then(|| view! { <A href=format!("{base}/parcels") attr:class=class>{t!(i18n, parcels.title)}</A> })}
            {allows(Permission::TransportManage).then(|| view! { <A href=format!("{base}/expeditions") attr:class=class>{t!(i18n, transport.expeditions)}</A> })}
            {(allows(Permission::DeliveriesMake) || allows(Permission::PickupsHandle)).then(|| view! { <A href=format!("{base}/deliveries") attr:class=class>{t!(i18n, transport.deliveries)}</A> })}
            {allows(Permission::StatementsView).then(|| view! { <A href=format!("{base}/statements") attr:class=class>{t!(i18n, transport.statements)}</A> })}
            {allows(Permission::SitesView).then(|| view! { <A href=format!("{base}/sites") attr:class=class>{t!(i18n, common.sites)}</A> })}
            {allows(Permission::ZonesView).then(|| view! { <A href=format!("{base}/delivery-zones") attr:class=class>{t!(i18n, common.zones)}</A> })}
            {allows(Permission::RatesView).then(|| view! { <A href=format!("{base}/rates") attr:class=class>{t!(i18n, rates.title)}</A> })}
        </nav>
    }
}

#[component]
pub fn TeamPage() -> impl IntoView {
    organisation_page(|membership| {
        let shown = membership.kind == OrganisationKind::Carrier && membership.allows(Permission::TeamView);
        shown.then(|| view! { <TeamView organisation_id=membership.organisation_id can_manage=membership.allows(Permission::TeamManage)/> })
    })
}

#[component]
fn TeamView(organisation_id: Uuid, can_manage: bool) -> impl IntoView {
    let i18n = use_i18n();
    let team = RwSignal::new(None::<Team>);
    let error = RwSignal::new(None::<ErrorCode>);
    let email = RwSignal::new(String::new());
    let pending = RwSignal::new(false);
    let access = RwSignal::new(Access {
        roles: vec![OrganisationRole::Support],
        sites: SiteScope::All,
    });
    let sites = RwSignal::new(None::<Vec<Site>>);
    let edited = RwSignal::new(None::<Uuid>);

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
        let request = InviteMemberRequest {
            email: email.get_untracked(),
            locale: stored_locale(i18n.get_locale_untracked()),
            access: access.get_untracked(),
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
    let load_sites = move || {
        spawn_local(async move {
            match client::get(&abs_sites(organisation_id)).await {
                Ok(loaded) => drop(sites.try_set(Some(loaded))),
                Err(code) => drop(error.try_set(Some(code))),
            }
        });
    };
    Effect::new(move |_| {
        refresh();
        load_sites();
    });
    let limit = move |access: &Access| match &access.sites {
        SiteScope::All => String::new(),
        SiteScope::Only(limit) => {
            let names = sites.with(|sites| sites.iter().flatten().filter(|site| limit.contains(&site.id)).map(|site| site.details.name.clone()).collect::<Vec<_>>());
            format!(" - {}: {}", td_string!(i18n.get_locale(), common.sites_limit), names.join(", "))
        }
    };

    let member_row = move |member: Member| {
        let editable = can_manage && !member.access.is_owner();
        let (user_id, access, shown) = (member.user_id, member.access.clone(), member.access.clone());
        view! {
            <li class="flex flex-wrap items-center gap-4">
                <span class="grow">{member.first_name} " " {member.last_name} " - " {member.email}</span>
                <span>{move || role_names(i18n.get_locale(), &member.access)} {move || limit(&shown)}</span>
                {editable.then(|| view! {
                    <button on:click=move |_| edited.update(|edited| *edited = (*edited != Some(user_id)).then_some(user_id))>{t!(i18n, common.edit)}</button>
                    <button on:click=move |_| remove_member(user_id)>{t!(i18n, common.remove)}</button>
                })}
                <Show when=move || edited.get() == Some(user_id)>
                    <EditAccess organisation_id user_id sites initial=access.clone() done=move || { edited.set(None); refresh(); }/>
                </Show>
            </li>
        }
    };
    let invitation_row = move |invitation: SentInvitation| {
        let shown = invitation.access.clone();
        let path = abs_invitation(organisation_id, invitation.id);
        view! {
            <li class="flex flex-wrap items-center gap-4">
                <span class="grow">{invitation.email}</span>
                <span>{move || role_names(i18n.get_locale(), &invitation.access)} {move || limit(&shown)} " - " {t!(i18n, common.invited)}</span>
                {can_manage.then(|| view! { <button on:click=move |_| remove(path.clone())>{t!(i18n, common.cancel)}</button> })}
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
        {can_manage.then(|| view! {
            <form class="flex max-w-2xl flex-wrap items-end gap-4" on:submit=invite>
                <label class="flex grow flex-col gap-1">
                    {t!(i18n, common.invite_email)}
                    <input class=INPUT type="email" required bind:value=email/>
                </label>
                <AccessFields access sites/>
                <button class=BUTTON disabled=move || pending.get()>{t!(i18n, common.invite)}</button>
            </form>
        })}
        <p role="alert">{move || error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
    }
}

#[component]
fn EditAccess(organisation_id: Uuid, user_id: Uuid, initial: Access, sites: RwSignal<Option<Vec<Site>>>, #[prop(into)] done: Callback<()>) -> impl IntoView {
    let i18n = use_i18n();
    let access = RwSignal::new(initial);
    let error = RwSignal::new(None::<ErrorCode>);
    let save = move |event: SubmitEvent| {
        event.prevent_default();
        error.set(None);
        spawn_local(async move {
            match client::put_empty(&abs_member(organisation_id, user_id), &access.get_untracked()).await {
                Ok(()) => done.run(()),
                Err(code) => drop(error.try_set(Some(code))),
            }
        });
    };
    view! {
        <form class="flex w-full flex-wrap items-end gap-4" on:submit=save>
            <AccessFields access sites/>
            <button class=BUTTON>{t!(i18n, common.save)}</button>
            <p role="alert">{move || error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
        </form>
    }
}
