use crate::auth::middleware::require_permission;
use crate::error::{ApiError, Ids, JsonBody};
use crate::services::Services;
use crate::{audit, fail};
use axum::extract::Extension;
use axum::http::StatusCode;
use axum::middleware::from_fn_with_state;
use axum::routing::{get, put};
use axum::{Json, Router};
use common::dal::audit::NewAuditEntry;
use common::dal::pricing::{self, Saved};
use common::model::access::Permission;
use common::model::audit::AuditAction;
use common::model::auth::AuthUser;
use common::model::error::ErrorCode;
use common::model::pricing::{Catalogue, GoodsType, PackageSize, RateCard, RateCardDetails, UpdateRateCard};
use common::routes::{PATH_ADMIN_RATE_CARD, PATH_ADMIN_RATE_CARDS, PATH_CATALOGUE, PATH_GOODS_TYPES, PATH_PACKAGE_SIZES, PATH_RATE_CARDS};
use sqlx::PgConnection;
use uuid::Uuid;

pub fn catalogue_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_CATALOGUE, get(catalogue))
}

/// Nested in an organisation, behind `require_member`.
pub fn rate_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_RATE_CARDS, get(cards)).layer(from_fn_with_state(Permission::RatesView, require_permission))
}

pub fn admin_pricing_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(PATH_ADMIN_RATE_CARDS, get(cards).post(create_card))
        .route(PATH_ADMIN_RATE_CARD, put(update_card))
        .route(PATH_GOODS_TYPES, put(save_goods_type))
        .route(PATH_PACKAGE_SIZES, put(save_package_size))
}

async fn catalogue(Extension(services): Extension<Services>) -> Result<Json<Catalogue>, ApiError> {
    let mut connection = services.pool.acquire().await.map_err(|error| fail!("pricing.catalogue.connect", error))?;
    let catalogue = pricing::catalogue(&mut connection).await.map_err(|error| fail!("pricing.catalogue", error))?;
    Ok(Json(catalogue))
}

async fn cards(Extension(services): Extension<Services>, Ids(organisation_id): Ids<Uuid>) -> Result<Json<Vec<RateCard>>, ApiError> {
    let mut connection = services.pool.acquire().await.map_err(|error| fail!("pricing.cards.connect", error))?;
    let cards = pricing::cards(&mut connection, organisation_id)
        .await
        .map_err(|error| fail!("pricing.cards", error, %organisation_id))?;
    Ok(Json(cards))
}

fn accepted(accepted: bool) -> Result<(), ApiError> {
    if accepted { Ok(()) } else { Err(ErrorCode::InvalidValue.into()) }
}

async fn check(connection: &mut PgConnection, organisation_id: Uuid, details: &RateCardDetails) -> Result<(), ApiError> {
    accepted(details.is_valid())?;
    let known = pricing::is_known(connection, organisation_id, details)
        .await
        .map_err(|error| fail!("pricing.check", error, %organisation_id))?;
    accepted(known)
}

fn describe(details: &RateCardDetails) -> String {
    let RateCardDetails { origin, destination, mode, rules, .. } = details;
    format!("{origin} - {destination}, {}, {} rules", mode.as_ref(), rules.len())
}

async fn create_card(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids(organisation_id): Ids<Uuid>,
    JsonBody(details): JsonBody<RateCardDetails>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    check(&mut transaction, organisation_id, &details).await?;
    pricing::create_card(&mut transaction, Uuid::new_v4(), organisation_id, &details)
        .await
        .map_err(|error| fail!("pricing.create_card", error, %organisation_id))?;
    let entry = NewAuditEntry {
        organisation_id: Some(organisation_id),
        detail: &describe(&details),
        ..NewAuditEntry::new(user.id, AuditAction::RateCardCreated)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::CREATED)
}

async fn update_card(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids((organisation_id, rate_card_id)): Ids<(Uuid, Uuid)>,
    JsonBody(UpdateRateCard { version, details }): JsonBody<UpdateRateCard>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    check(&mut transaction, organisation_id, &details).await?;
    let saved = pricing::update_card(&mut transaction, rate_card_id, organisation_id, version, &details)
        .await
        .map_err(|error| fail!("pricing.update_card", error, %rate_card_id))?;
    match saved {
        Saved::Yes => {}
        Saved::Outdated => return Err(ErrorCode::Outdated.into()),
        Saved::NotFound => return Err(ErrorCode::NotFound.into()),
    }
    let entry = NewAuditEntry {
        organisation_id: Some(organisation_id),
        detail: &describe(&details),
        ..NewAuditEntry::new(user.id, AuditAction::RateCardChanged)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn save_goods_type(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, JsonBody(request): JsonBody<GoodsType>) -> Result<StatusCode, ApiError> {
    accepted(request.is_valid())?;
    let mut transaction = audit::begin(&services).await?;
    pricing::save_goods_type(&mut transaction, &request).await.map_err(|error| fail!("pricing.save_goods_type", error))?;
    let entry = NewAuditEntry {
        detail: &format!("{}, active: {}", request.name_en, request.active),
        ..NewAuditEntry::new(user.id, AuditAction::GoodsTypeSaved)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn save_package_size(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, JsonBody(request): JsonBody<PackageSize>) -> Result<StatusCode, ApiError> {
    accepted(request.is_valid())?;
    let mut transaction = audit::begin(&services).await?;
    let is_used = pricing::changes_used_size(&mut transaction, &request)
        .await
        .map_err(|error| fail!("pricing.save_package_size.used", error))?;
    if is_used {
        return Err(ErrorCode::SizeUsed.into());
    }
    pricing::save_package_size(&mut transaction, &request)
        .await
        .map_err(|error| fail!("pricing.save_package_size", error))?;
    let PackageSize {
        name_en,
        length_mm,
        width_mm,
        height_mm,
        max_weight_g,
        active,
        ..
    } = &request;
    let entry = NewAuditEntry {
        detail: &format!("{name_en}: {length_mm} x {width_mm} x {height_mm} mm, {max_weight_g} g, active: {active}"),
        ..NewAuditEntry::new(user.id, AuditAction::PackageSizeSaved)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}
