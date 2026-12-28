use crate::auth::middleware::{require_member, require_permission, require_user};
use crate::email::{self, checked_email};
use crate::error::{ApiError, Ids, JsonBody};
use crate::handlers::carriers::zone_routes;
use crate::handlers::deliveries::delivery_routes;
use crate::handlers::expeditions::expedition_routes;
use crate::handlers::parcels::parcel_routes;
use crate::handlers::pricing::rate_routes;
use crate::handlers::shoppers::{self, application_routes, shopper_routes};
use crate::handlers::sites::site_routes;
use crate::handlers::statements::statement_routes;
use crate::outbox;
use crate::services::Services;
use crate::{audit, fail, ratelimit};
use axum::extract::Extension;
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::{from_fn, from_fn_with_state};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use common::dal::audit::NewAuditEntry;
use common::dal::{organisations, sites, users};
use common::model::access::{Access, Permission, SiteScope};
use common::model::audit::AuditAction;
use common::model::auth::AuthUser;
use common::model::enums::{Locale, ShopperStatus};
use common::model::error::ErrorCode;
use common::model::organisation::{BackofficeMe, CreateOrganisationRequest, InviteMemberRequest, InviteRequest, Membership, OrganisationSummary, Team};
use common::model::validation::is_valid_name;
use common::routes::*;
use sqlx::PgConnection;
use uuid::Uuid;

pub fn backoffice_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    let manage = Router::new()
        .route(PATH_INVITATIONS, post(invite_member))
        .route(PATH_INVITATION, delete(cancel_invitation))
        .route(PATH_MEMBER, delete(remove_member).put(change_access))
        .layer(from_fn_with_state(Permission::TeamManage, require_permission));
    let view = Router::new().route(PATH_TEAM, get(team)).layer(from_fn_with_state(Permission::TeamView, require_permission));
    let organisation = Router::new()
        .merge(view)
        .merge(manage)
        .merge(site_routes())
        .merge(zone_routes())
        .merge(rate_routes())
        .merge(parcel_routes())
        .merge(expedition_routes())
        .merge(delivery_routes())
        .merge(statement_routes())
        .merge(shopper_routes())
        .layer(from_fn(require_member));
    Router::new()
        .route(PATH_ME, get(me))
        .route(PATH_ACCEPT_INVITATION, post(accept_invitation))
        .merge(application_routes())
        .nest(PATH_ORGANISATION, organisation)
        .layer(from_fn(require_user))
}

pub fn admin_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(PATH_ME, get(admin_me))
        .route(PATH_ORGANISATIONS, get(list).post(create))
        .route(PATH_OWNER_INVITATION, post(invite_owner))
}

async fn admin_me(Extension(user): Extension<AuthUser>) -> Json<AuthUser> {
    Json(user)
}

async fn me(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>) -> Result<Json<BackofficeMe>, ApiError> {
    let memberships = organisations::memberships(&services.pool, user.id)
        .await
        .map_err(|error| fail!("organisations.me.memberships", error))?;
    let invitations = organisations::received_invitations(&services.pool, &user.email)
        .await
        .map_err(|error| fail!("organisations.me.invitations", error))?;
    Ok(Json(BackofficeMe { user, memberships, invitations }))
}

async fn accept_invitation(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, Ids(invitation_id): Ids<Uuid>) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    // Whoever is suspending this person must either find them in the organisation, or keep them out of it.
    let standing = users::lock_standing(&mut *transaction, user.id)
        .await
        .map_err(|error| fail!("organisations.accept_invitation.standing", error))?;
    if standing.is_none_or(|standing| standing.suspended) {
        return Err(ErrorCode::AccountSuspended.into());
    }
    let organisation_id = organisations::accept_invitation(&mut transaction, invitation_id, user.id, &user.email)
        .await
        .map_err(|error| fail!("organisations.accept_invitation", error, %invitation_id))?
        .ok_or(ErrorCode::NotFound)?;
    let entry = NewAuditEntry {
        organisation_id: Some(organisation_id),
        subject_id: Some(user.id),
        ..NewAuditEntry::new(user.id, AuditAction::InvitationAccepted)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn team(Extension(services): Extension<Services>, Ids(organisation_id): Ids<Uuid>) -> Result<Json<Team>, ApiError> {
    let members = organisations::members(&services.pool, organisation_id)
        .await
        .map_err(|error| fail!("organisations.team.members", error, %organisation_id))?;
    let invitations = organisations::sent_invitations(&services.pool, organisation_id)
        .await
        .map_err(|error| fail!("organisations.team.invitations", error, %organisation_id))?;
    Ok(Json(Team { members, invitations }))
}

async fn invite_member(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Extension(membership): Extension<Membership>,
    Ids(organisation_id): Ids<Uuid>,
    headers: HeaderMap,
    JsonBody(request): JsonBody<InviteMemberRequest>,
) -> Result<StatusCode, ApiError> {
    // Sapotea sends the invitation, so an admin must know the shopper first.
    if membership.shopper.is_some_and(|status| status != ShopperStatus::Approved) {
        return Err(ErrorCode::Forbidden.into());
    }
    let email = checked_email(&request.email)?;
    check_assignable(&request.access, &membership)?;
    let is_member = organisations::is_member_email(&services.pool, organisation_id, email)
        .await
        .map_err(|error| fail!("organisations.invite_member.is_member", error, %organisation_id))?;
    if is_member {
        return Err(ErrorCode::AlreadyMember.into());
    }
    ratelimit::check_mail(&services, &headers, email).await?;
    let mut transaction = audit::begin(&services).await?;
    check_sites(&mut transaction, organisation_id, &request.access).await?;
    organisations::invite(&mut transaction, organisation_id, email, &request.access)
        .await
        .map_err(|error| fail!("organisations.invite_member", error, %organisation_id))?;
    let entry = NewAuditEntry {
        organisation_id: Some(organisation_id),
        ..NewAuditEntry::new(user.id, AuditAction::MemberInvited)
    };
    audit::commit(transaction, &entry).await?;
    let name = organisation_name(&services, organisation_id).await?;
    send_invitation(services, email, &name, request.locale).await?;
    Ok(StatusCode::ACCEPTED)
}

async fn cancel_invitation(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, Ids((organisation_id, invitation_id)): Ids<(Uuid, Uuid)>) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let cancelled = organisations::cancel_invitation(&mut *transaction, organisation_id, invitation_id)
        .await
        .map_err(|error| fail!("organisations.cancel_invitation", error, %organisation_id))?;
    found(cancelled)?;
    let entry = NewAuditEntry {
        organisation_id: Some(organisation_id),
        subject_id: Some(invitation_id),
        ..NewAuditEntry::new(user.id, AuditAction::InvitationCancelled)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_member(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, Ids((organisation_id, user_id)): Ids<(Uuid, Uuid)>) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let is_shopper = shoppers::lock(&mut transaction, organisation_id).await?;
    let removed = organisations::remove_member(&mut *transaction, organisation_id, user_id)
        .await
        .map_err(|error| fail!("organisations.remove_member", error, %organisation_id))?;
    found(removed)?;
    if is_shopper {
        shoppers::close_if_deserted(&services, &mut transaction, organisation_id, user.id).await?;
    }
    let entry = NewAuditEntry {
        organisation_id: Some(organisation_id),
        subject_id: Some(user_id),
        ..NewAuditEntry::new(user.id, AuditAction::MemberRemoved)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn change_access(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Extension(membership): Extension<Membership>,
    Ids((organisation_id, user_id)): Ids<(Uuid, Uuid)>,
    JsonBody(request): JsonBody<Access>,
) -> Result<StatusCode, ApiError> {
    check_assignable(&request, &membership)?;
    let mut transaction = audit::begin(&services).await?;
    check_sites(&mut transaction, organisation_id, &request).await?;
    let changed = organisations::set_access(&mut transaction, organisation_id, user_id, &request)
        .await
        .map_err(|error| fail!("organisations.change_access", error, %organisation_id))?;
    found(changed)?;
    let roles: Vec<&str> = request.roles.iter().map(AsRef::as_ref).collect();
    let entry = NewAuditEntry {
        organisation_id: Some(organisation_id),
        subject_id: Some(user_id),
        detail: &roles.join(", "),
        ..NewAuditEntry::new(user.id, AuditAction::MemberAccessChanged)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn check_assignable(access: &Access, membership: &Membership) -> Result<(), ApiError> {
    if access.is_assignable(membership.kind) { Ok(()) } else { Err(ErrorCode::InvalidValue.into()) }
}

/// A member can only be limited to sites that their organisation uses.
async fn check_sites(connection: &mut PgConnection, organisation_id: Uuid, access: &Access) -> Result<(), ApiError> {
    let SiteScope::Only(sites) = &access.sites else {
        return Ok(());
    };
    let used = sites::uses_all(connection, organisation_id, sites)
        .await
        .map_err(|error| fail!("organisations.check_sites", error, %organisation_id))?;
    if used { Ok(()) } else { Err(ErrorCode::InvalidValue.into()) }
}

async fn list(Extension(services): Extension<Services>) -> Result<Json<Vec<OrganisationSummary>>, ApiError> {
    let list = organisations::list(&services.pool).await.map_err(|error| fail!("organisations.list", error))?;
    Ok(Json(list))
}

async fn create(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    headers: HeaderMap,
    JsonBody(request): JsonBody<CreateOrganisationRequest>,
) -> Result<StatusCode, ApiError> {
    let name = request.name.trim();
    if !is_valid_name(name) {
        return Err(ErrorCode::InvalidName.into());
    }
    let email = checked_email(&request.owner.email)?;
    ratelimit::check_mail(&services, &headers, email).await?;
    let organisation_id = Uuid::new_v4();
    let mut transaction = audit::begin(&services).await?;
    organisations::create(&mut transaction, organisation_id, name, email)
        .await
        .map_err(|error| fail!("organisations.create", error))?;
    let entry = NewAuditEntry {
        organisation_id: Some(organisation_id),
        ..NewAuditEntry::new(user.id, AuditAction::OrganisationCreated)
    };
    audit::commit(transaction, &entry).await?;
    send_invitation(services, email, name, request.owner.locale).await?;
    Ok(StatusCode::CREATED)
}

/// Sends the owner's invitation again, possibly to a corrected address.
async fn invite_owner(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids(organisation_id): Ids<Uuid>,
    headers: HeaderMap,
    JsonBody(request): JsonBody<InviteRequest>,
) -> Result<StatusCode, ApiError> {
    let email = checked_email(&request.email)?;
    ratelimit::check_mail(&services, &headers, email).await?;
    let mut transaction = audit::begin(&services).await?;
    let replaced = organisations::replace_owner_invitation(&mut *transaction, organisation_id, email)
        .await
        .map_err(|error| fail!("organisations.invite_owner", error, %organisation_id))?;
    found(replaced)?;
    let entry = NewAuditEntry {
        organisation_id: Some(organisation_id),
        ..NewAuditEntry::new(user.id, AuditAction::MemberInvited)
    };
    audit::commit(transaction, &entry).await?;
    let name = organisation_name(&services, organisation_id).await?;
    send_invitation(services, email, &name, request.locale).await?;
    Ok(StatusCode::ACCEPTED)
}

fn found(found: bool) -> Result<(), ApiError> {
    if found { Ok(()) } else { Err(ErrorCode::NotFound.into()) }
}

async fn organisation_name(services: &Services, organisation_id: Uuid) -> Result<String, ApiError> {
    organisations::name(&services.pool, organisation_id)
        .await
        .map_err(|error| fail!("organisations.name", error, %organisation_id))?
        .ok_or_else(|| ErrorCode::NotFound.into())
}

async fn send_invitation(services: Services, email: &str, organisation: &str, locale: Locale) -> Result<(), ApiError> {
    let account = users::find_by_email(&services.pool, email).await.map_err(|error| fail!("organisations.send_invitation", error))?;
    let locale = account.map_or(locale, |account| account.locale);
    let link = format!("{}{BACKOFFICE_MOUNT}/", services.base_url);
    outbox::queue(&services, &email::invitation(email, organisation, &link, locale)).await
}
