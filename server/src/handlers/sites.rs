use crate::auth::middleware::require_permission;
use crate::error::{ApiError, Ids, JsonBody};
use crate::services::Services;
use crate::{audit, fail};
use axum::extract::Extension;
use axum::http::StatusCode;
use axum::middleware::from_fn_with_state;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use common::dal::audit::NewAuditEntry;
use common::dal::places;
use common::dal::sites::{self, Approval};
use common::model::access::Permission;
use common::model::audit::AuditAction;
use common::model::auth::AuthUser;
use common::model::enums::{SiteKind, SiteStatus};
use common::model::error::ErrorCode;
use common::model::organisation::Membership;
use common::model::site::{Active, AdminSite, Site, SiteDetails};
use common::routes::{PATH_CARRIER_SITE, PATH_SITE, PATH_SITE_ACTIVE, PATH_SITE_APPROVAL, PATH_SITES};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// Nested in an organisation, behind `require_member`.
pub fn site_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    let view = Router::new().route(PATH_SITES, get(list)).layer(from_fn_with_state(Permission::SitesView, require_permission));
    let manage = Router::new()
        .route(PATH_SITES, post(create))
        .route(PATH_SITE, put(change))
        .route(PATH_SITE_ACTIVE, put(set_active))
        .layer(from_fn_with_state(Permission::SitesManage, require_permission));
    view.merge(manage)
}

pub fn admin_site_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(PATH_SITES, get(admin_list).post(admin_create))
        .route(PATH_SITE, put(admin_change))
        .route(PATH_SITE_ACTIVE, put(admin_set_active))
        .route(PATH_SITE_APPROVAL, put(approve).delete(reject))
        .route(PATH_CARRIER_SITE, put(link).delete(unlink))
}

fn valid(valid: bool) -> Result<(), ApiError> {
    if valid { Ok(()) } else { Err(ErrorCode::InvalidValue.into()) }
}

/// Commits a change to a site, unless there was none to change.
async fn commit(transaction: Transaction<'static, Postgres>, changed: bool, entry: &NewAuditEntry<'_>) -> Result<StatusCode, ApiError> {
    if !changed {
        return Err(ErrorCode::NotFound.into());
    }
    audit::commit(transaction, entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn entry(user: &AuthUser, action: AuditAction, organisation_id: Option<Uuid>, site_id: Uuid) -> NewAuditEntry<'static> {
    NewAuditEntry {
        organisation_id,
        site_id: Some(site_id),
        ..NewAuditEntry::new(user.id, action)
    }
}

async fn check(services: &Services, details: &SiteDetails) -> Result<(), ApiError> {
    valid(details.is_valid())?;
    let exists = places::city_exists(&services.pool, details.city_id).await.map_err(|error| fail!("sites.check_city", error))?;
    valid(exists)
}

async fn list(Extension(services): Extension<Services>, Extension(membership): Extension<Membership>, Ids(organisation_id): Ids<Uuid>) -> Result<Json<Vec<Site>>, ApiError> {
    let list = sites::visible(&services.pool, &membership).await.map_err(|error| fail!("sites.list", error, %organisation_id))?;
    Ok(Json(list))
}

/// A carrier's pickup point is only a suggestion until an admin approves it.
async fn create(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids(organisation_id): Ids<Uuid>,
    JsonBody(request): JsonBody<SiteDetails>,
) -> Result<(StatusCode, Json<Uuid>), ApiError> {
    check(&services, &request).await?;
    let id = Uuid::new_v4();
    let mut transaction = audit::begin(&services).await?;
    let (owner, status, action) = match request.kind {
        SiteKind::PickupPoint => (None, SiteStatus::Pending, AuditAction::PickupPointSuggested),
        SiteKind::Office | SiteKind::Warehouse | SiteKind::Hub => (Some(organisation_id), SiteStatus::Active, AuditAction::SiteCreated),
    };
    sites::create(&mut *transaction, id, owner, &request, status)
        .await
        .map_err(|error| fail!("sites.create", error, %organisation_id))?;
    if owner.is_none() {
        sites::link(&mut *transaction, organisation_id, id)
            .await
            .map_err(|error| fail!("sites.create.link", error, %organisation_id))?;
    }
    audit::commit(transaction, &entry(&user, action, Some(organisation_id), id)).await?;
    Ok((StatusCode::CREATED, Json(id)))
}

async fn change(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids((organisation_id, site_id)): Ids<(Uuid, Uuid)>,
    JsonBody(request): JsonBody<SiteDetails>,
) -> Result<StatusCode, ApiError> {
    update(&services, &user, site_id, Some(organisation_id), &request).await
}

async fn admin_change(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids(site_id): Ids<Uuid>,
    JsonBody(request): JsonBody<SiteDetails>,
) -> Result<StatusCode, ApiError> {
    update(&services, &user, site_id, None, &request).await
}

async fn update(services: &Services, user: &AuthUser, site_id: Uuid, carrier: Option<Uuid>, details: &SiteDetails) -> Result<StatusCode, ApiError> {
    check(services, details).await?;
    let mut transaction = audit::begin(services).await?;
    let changed = sites::update(&mut *transaction, site_id, carrier, details)
        .await
        .map_err(|error| fail!("sites.update", error, %site_id))?;
    commit(transaction, changed, &entry(user, AuditAction::SiteChanged, carrier, site_id)).await
}

async fn set_active(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids((organisation_id, site_id)): Ids<(Uuid, Uuid)>,
    JsonBody(request): JsonBody<Active>,
) -> Result<StatusCode, ApiError> {
    activate(&services, &user, site_id, Some(organisation_id), request).await
}

async fn admin_set_active(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids(site_id): Ids<Uuid>,
    JsonBody(request): JsonBody<Active>,
) -> Result<StatusCode, ApiError> {
    activate(&services, &user, site_id, None, request).await
}

async fn activate(services: &Services, user: &AuthUser, site_id: Uuid, carrier: Option<Uuid>, Active { active }: Active) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(services).await?;
    let changed = sites::set_active(&mut *transaction, site_id, carrier, active)
        .await
        .map_err(|error| fail!("sites.set_active", error, %site_id))?;
    let action = if active { AuditAction::SiteActivated } else { AuditAction::SiteDeactivated };
    commit(transaction, changed, &entry(user, action, carrier, site_id)).await
}

async fn admin_list(Extension(services): Extension<Services>) -> Result<Json<Vec<AdminSite>>, ApiError> {
    let list = sites::all(&services.pool).await.map_err(|error| fail!("sites.admin_list", error))?;
    Ok(Json(list))
}

/// Admins only create pickup points. Carriers manage their own sites.
async fn admin_create(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, JsonBody(request): JsonBody<SiteDetails>) -> Result<(StatusCode, Json<Uuid>), ApiError> {
    valid(request.kind == SiteKind::PickupPoint)?;
    check(&services, &request).await?;
    let id = Uuid::new_v4();
    let mut transaction = audit::begin(&services).await?;
    sites::create(&mut *transaction, id, None, &request, SiteStatus::Active)
        .await
        .map_err(|error| fail!("sites.admin_create", error))?;
    audit::commit(transaction, &entry(&user, AuditAction::SiteCreated, None, id)).await?;
    Ok((StatusCode::CREATED, Json(id)))
}

/// Admins send back the details they saw, because the carrier can still change its suggestion.
async fn approve(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, Ids(site_id): Ids<Uuid>, JsonBody(seen): JsonBody<SiteDetails>) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let approval = sites::approve(&mut transaction, site_id, &seen).await.map_err(|error| fail!("sites.approve", error, %site_id))?;
    if approval == Approval::Outdated {
        return Err(ErrorCode::Outdated.into());
    }
    commit(transaction, approval == Approval::Approved, &entry(&user, AuditAction::PickupPointApproved, None, site_id)).await
}

async fn reject(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, Ids(site_id): Ids<Uuid>) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let rejected = sites::reject(&mut *transaction, site_id).await.map_err(|error| fail!("sites.reject", error, %site_id))?;
    let entry = NewAuditEntry {
        // The site is gone, so the log could not show its name otherwise.
        detail: rejected.as_deref().unwrap_or_default(),
        ..entry(&user, AuditAction::PickupPointRejected, None, site_id)
    };
    commit(transaction, rejected.is_some(), &entry).await
}

async fn link(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, Ids((organisation_id, site_id)): Ids<(Uuid, Uuid)>) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let shared = sites::is_shared(&mut *transaction, site_id).await.map_err(|error| fail!("sites.link.check", error, %site_id))?;
    valid(shared)?;
    let linked = sites::link(&mut *transaction, organisation_id, site_id).await.map_err(|error| fail!("sites.link", error, %site_id))?;
    commit(transaction, linked, &entry(&user, AuditAction::CarrierSiteLinked, Some(organisation_id), site_id)).await
}

async fn unlink(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, Ids((organisation_id, site_id)): Ids<(Uuid, Uuid)>) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let unlinked = sites::unlink(&mut transaction, organisation_id, site_id)
        .await
        .map_err(|error| fail!("sites.unlink", error, %site_id))?;
    commit(transaction, unlinked, &entry(&user, AuditAction::CarrierSiteUnlinked, Some(organisation_id), site_id)).await
}
