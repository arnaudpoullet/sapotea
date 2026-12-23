use crate::auth::middleware::{require_admin, require_member, require_owner, require_user};
use crate::email::{self, checked_email};
use crate::error::{ApiError, Ids, JsonBody};
use crate::outbox;
use crate::services::Services;
use crate::{fail, ratelimit};
use axum::extract::Extension;
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::from_fn;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use common::dal::{organisations, users};
use common::model::auth::AuthUser;
use common::model::enums::OrganisationRole;
use common::model::error::ErrorCode;
use common::model::organisation::{BackofficeMe, CreateOrganisationRequest, InviteRequest, OrganisationSummary, Team};
use common::model::validation::is_valid_name;
use common::routes::*;
use uuid::Uuid;

pub fn backoffice_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    let owner = Router::new()
        .route(PATH_INVITATIONS, post(invite_member))
        .route(PATH_INVITATION, delete(cancel_invitation))
        .route(PATH_MEMBER, delete(remove_member))
        .layer(from_fn(require_owner));
    let organisation = Router::new().route(PATH_TEAM, get(team)).merge(owner).layer(from_fn(require_member));
    Router::new()
        .route(PATH_ME, get(me))
        .route(PATH_ACCEPT_INVITATION, post(accept_invitation))
        .nest(PATH_ORGANISATION, organisation)
        .layer(from_fn(require_user))
}

pub fn admin_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(PATH_ME, get(admin_me))
        .route(PATH_ORGANISATIONS, get(list).post(create))
        .route(PATH_OWNER_INVITATION, post(invite_owner))
        .layer(from_fn(require_admin))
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
    let accepted = organisations::accept_invitation(&services.pool, invitation_id, user.id, &user.email)
        .await
        .map_err(|error| fail!("organisations.accept_invitation", error, %invitation_id))?;
    found(accepted)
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

async fn invite_member(Extension(services): Extension<Services>, Ids(organisation_id): Ids<Uuid>, headers: HeaderMap, JsonBody(request): JsonBody<InviteRequest>) -> Result<StatusCode, ApiError> {
    let email = checked_email(&request.email)?;
    let is_member = organisations::is_member_email(&services.pool, organisation_id, email)
        .await
        .map_err(|error| fail!("organisations.invite_member.is_member", error, %organisation_id))?;
    if is_member {
        return Err(ErrorCode::AlreadyMember.into());
    }
    ratelimit::check_mail(&services, &headers, email).await?;
    organisations::invite(&services.pool, organisation_id, email, OrganisationRole::Member)
        .await
        .map_err(|error| fail!("organisations.invite_member", error, %organisation_id))?;
    let name = organisation_name(&services, organisation_id).await?;
    send_invitation(services, email, &name, &request).await?;
    Ok(StatusCode::ACCEPTED)
}

async fn cancel_invitation(Extension(services): Extension<Services>, Ids((organisation_id, invitation_id)): Ids<(Uuid, Uuid)>) -> Result<StatusCode, ApiError> {
    let cancelled = organisations::cancel_invitation(&services.pool, organisation_id, invitation_id)
        .await
        .map_err(|error| fail!("organisations.cancel_invitation", error, %organisation_id))?;
    found(cancelled)
}

async fn remove_member(Extension(services): Extension<Services>, Ids((organisation_id, user_id)): Ids<(Uuid, Uuid)>) -> Result<StatusCode, ApiError> {
    let removed = organisations::remove_member(&services.pool, organisation_id, user_id)
        .await
        .map_err(|error| fail!("organisations.remove_member", error, %organisation_id))?;
    found(removed)
}

async fn list(Extension(services): Extension<Services>) -> Result<Json<Vec<OrganisationSummary>>, ApiError> {
    let list = organisations::list(&services.pool).await.map_err(|error| fail!("organisations.list", error))?;
    Ok(Json(list))
}

async fn create(Extension(services): Extension<Services>, headers: HeaderMap, JsonBody(request): JsonBody<CreateOrganisationRequest>) -> Result<StatusCode, ApiError> {
    let name = request.name.trim();
    if !is_valid_name(name) {
        return Err(ErrorCode::InvalidName.into());
    }
    let email = checked_email(&request.owner.email)?;
    ratelimit::check_mail(&services, &headers, email).await?;
    organisations::create(&services.pool, Uuid::new_v4(), name, email)
        .await
        .map_err(|error| fail!("organisations.create", error))?;
    send_invitation(services, email, name, &request.owner).await?;
    Ok(StatusCode::CREATED)
}

/// Sends the owner's invitation again, possibly to a corrected address.
async fn invite_owner(Extension(services): Extension<Services>, Ids(organisation_id): Ids<Uuid>, headers: HeaderMap, JsonBody(request): JsonBody<InviteRequest>) -> Result<StatusCode, ApiError> {
    let email = checked_email(&request.email)?;
    ratelimit::check_mail(&services, &headers, email).await?;
    let replaced = organisations::replace_owner_invitation(&services.pool, organisation_id, email)
        .await
        .map_err(|error| fail!("organisations.invite_owner", error, %organisation_id))?;
    found(replaced)?;
    let name = organisation_name(&services, organisation_id).await?;
    send_invitation(services, email, &name, &request).await?;
    Ok(StatusCode::ACCEPTED)
}

fn found(found: bool) -> Result<StatusCode, ApiError> {
    if found { Ok(StatusCode::NO_CONTENT) } else { Err(ErrorCode::NotFound.into()) }
}

async fn organisation_name(services: &Services, organisation_id: Uuid) -> Result<String, ApiError> {
    organisations::name(&services.pool, organisation_id)
        .await
        .map_err(|error| fail!("organisations.name", error, %organisation_id))?
        .ok_or_else(|| ErrorCode::NotFound.into())
}

async fn send_invitation(services: Services, email: &str, organisation: &str, request: &InviteRequest) -> Result<(), ApiError> {
    let account = users::find_by_email(&services.pool, email).await.map_err(|error| fail!("organisations.send_invitation", error))?;
    let locale = account.map_or(request.locale, |account| account.locale);
    let link = format!("{}{BACKOFFICE_MOUNT}/", services.base_url);
    outbox::queue(&services, &email::invitation(email, organisation, &link, locale)).await
}
