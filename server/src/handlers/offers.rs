use crate::error::{ApiError, Ids, JsonBody};
use crate::fail;
use crate::handlers::requests::{begin, commit, lock};
use crate::notifications::{self, Notification};
use crate::services::Services;
use axum::Json;
use axum::extract::Extension;
use axum::http::StatusCode;
use common::dal::offers::{self, NewOption, Target};
use common::dal::{carriers, pricing, requests, settings, users};
use common::model::auth::AuthUser;
use common::model::enums::{RequestStatus, TransportMode};
use common::model::error::ErrorCode;
use common::model::offer::{AcceptOffer, NewOffer, OwnOffer, ReceivedOffer};
use common::model::pricing::Parcel;
use common::model::settings::Settings;
use sqlx::PgConnection;
use strum::IntoEnumIterator;
use uuid::Uuid;

pub async fn terms(Extension(services): Extension<Services>) -> Result<Json<Settings>, ApiError> {
    let settings = settings::get(&services.pool).await.map_err(|error| fail!("offers.terms", error))?;
    Ok(Json(settings))
}

pub async fn own(Extension(services): Extension<Services>, Ids(shopper_id): Ids<Uuid>) -> Result<Json<Vec<OwnOffer>>, ApiError> {
    let own = offers::of_shopper(&services.pool, shopper_id).await.map_err(|error| fail!("offers.own", error))?;
    Ok(Json(own))
}

async fn lock_target(connection: &mut PgConnection, request_id: Uuid) -> Result<Target, ApiError> {
    let target = offers::lock_target(connection, request_id).await.map_err(|error| fail!("offers.lock", error, %request_id))?;
    Ok(target.ok_or(ErrorCode::NotFound)?)
}

/// The parcel, if the shopper chose things that are still in the lists.
async fn parcel(connection: &mut PgConnection, offer: &NewOffer) -> Result<Parcel, ApiError> {
    let catalogue = pricing::catalogue(connection).await.map_err(|error| fail!("offers.catalogue", error))?;
    let has_goods = catalogue.goods_types.iter().any(|goods| goods.active && goods.id == offer.goods_type_id);
    let size = catalogue.package_sizes.into_iter().find(|size| size.active && size.id == offer.package_size_id);
    match size.filter(|size| has_goods && offer.is_valid(size)) {
        Some(size) => Ok(size.parcel(offer.goods_type_id, offer.weight_g)),
        None => Err(ErrorCode::InvalidValue.into()),
    }
}

pub async fn create(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids((shopper_id, request_id)): Ids<(Uuid, Uuid)>,
    JsonBody(offer): JsonBody<NewOffer>,
) -> Result<(StatusCode, Json<Uuid>), ApiError> {
    let mut transaction = begin(&services).await?;
    let target = lock_target(&mut transaction, request_id).await?;
    // First of all: only an open request may be locked before its shopper.
    if !target.open {
        return Err(ErrorCode::Outdated.into());
    }
    let allowed = offers::may_offer(&mut transaction, request_id, shopper_id, user.id)
        .await
        .map_err(|error| fail!("offers.may_offer", error, %request_id))?;
    if !allowed {
        return Err(ErrorCode::Forbidden.into());
    }
    let parcel = parcel(&mut transaction, &offer).await?;
    if !offer.covers(target.quantity) {
        return Err(ErrorCode::OfferTooLow.into());
    }
    let id = Uuid::new_v4();
    let created = offers::create(&mut transaction, id, request_id, shopper_id, user.id, &offer)
        .await
        .map_err(|error| fail!("offers.create", error, %request_id))?;
    if !created {
        return Err(ErrorCode::OfferExists.into());
    }
    if add_options(&mut transaction, id, &target, &parcel, &offer).await? == 0 {
        return Err(ErrorCode::NoCarrier.into());
    }
    let notification = Notification::OfferReceived { request_id, product: target.product };
    notifications::queue(&services, &mut transaction, target.customer_id, &notification).await?;
    commit(transaction).await?;
    Ok((StatusCode::CREATED, Json(id)))
}

/// Prices the offer for each carrier and transport mode that can deliver it, and returns how many can.
async fn add_options(connection: &mut PgConnection, offer_id: Uuid, target: &Target, parcel: &Parcel, offer: &NewOffer) -> Result<usize, ApiError> {
    let carriers = carriers::serving(&mut *connection, target.city_id, target.delivery_mode, target.pickup_point_id)
        .await
        .map_err(|error| fail!("offers.serving", error))?;
    let mut count = 0;
    for carrier in &carriers {
        for mode in TransportMode::iter() {
            let card = pricing::current_card(connection, carrier.organisation_id, &target.origin, &target.destination, mode)
                .await
                .map_err(|error| fail!("offers.current_card", error))?;
            let Some(card) = card else { continue };
            let Some(quote) = card.details.quote(parcel, target.delivery_mode, target.city_id) else {
                continue;
            };
            let total_euros = offer.price + quote.total();
            let option = NewOption {
                organisation_id: carrier.organisation_id,
                mode,
                rate_card_id: card.id,
                rate_card_version: card.version,
                quote: &quote,
                total_euros,
                total: target.currency.from_euros(total_euros),
                currency: &target.currency,
                lead_days_min: card.details.lead_days_min + carrier.lead_days_min,
                lead_days_max: card.details.lead_days_max + carrier.lead_days_max,
            };
            offers::add_option(&mut *connection, offer_id, &option).await.map_err(|error| fail!("offers.add_option", error))?;
            count += 1;
        }
    }
    Ok(count)
}

pub async fn withdraw(Extension(services): Extension<Services>, Ids((shopper_id, offer_id)): Ids<(Uuid, Uuid)>) -> Result<StatusCode, ApiError> {
    let mut transaction = begin(&services).await?;
    let request_id = offers::request_of(&mut *transaction, offer_id, shopper_id)
        .await
        .map_err(|error| fail!("offers.request_of", error, %offer_id))?
        .ok_or(ErrorCode::NotFound)?;
    lock_target(&mut transaction, request_id).await?;
    let withdrawn = offers::withdraw(&mut *transaction, offer_id).await.map_err(|error| fail!("offers.withdraw", error, %offer_id))?;
    if !withdrawn {
        return Err(ErrorCode::Outdated.into());
    }
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn received(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, Ids(request_id): Ids<Uuid>) -> Result<Json<Vec<ReceivedOffer>>, ApiError> {
    let mut transaction = begin(&services).await?;
    requests::find(&mut *transaction, user.id, request_id)
        .await
        .map_err(|error| fail!("offers.received.request", error, %request_id))?
        .ok_or(ErrorCode::NotFound)?;
    let received = offers::received(&mut transaction, request_id).await.map_err(|error| fail!("offers.received", error, %request_id))?;
    Ok(Json(received))
}

pub async fn accept(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids(request_id): Ids<Uuid>,
    JsonBody(AcceptOffer { option_id }): JsonBody<AcceptOffer>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = begin(&services).await?;
    if lock(&mut transaction, &user, request_id).await? != RequestStatus::Open {
        return Err(ErrorCode::Outdated.into());
    }
    // Whoever is suspending this customer must either find the request unpaid, or stop it here.
    let standing = users::lock_standing(&mut *transaction, user.id).await.map_err(|error| fail!("offers.accept.standing", error))?;
    if standing.is_none_or(|standing| standing.suspended) {
        return Err(ErrorCode::AccountSuspended.into());
    }
    let shopper_id = offers::accept(&mut transaction, request_id, option_id)
        .await
        .map_err(|error| fail!("offers.accept", error, %request_id))?
        .ok_or(ErrorCode::Outdated)?;
    requests::set_status(&mut transaction, request_id, RequestStatus::AwaitingPayment, Some(user.id))
        .await
        .map_err(|error| fail!("offers.accept.status", error, %request_id))?;
    let product = lock_target(&mut transaction, request_id).await?.product;
    notifications::queue_for_shopper(&services, &mut transaction, shopper_id, &Notification::OfferAccepted { shopper_id, product }).await?;
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}
