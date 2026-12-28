//! Paying an offer accepts it, and a heavier parcel is paid in the same way. `settle` is the only place
//! that decides what money does.

use crate::auth::middleware::require_user;
use crate::auth::token::now_secs;
use crate::error::{ApiError, Ids, JsonBody, Params};
use crate::handlers::requests::{begin, commit, lock};
use crate::notifications::{self, Notification};
use crate::payments::{Collected, NewPayment, Payments};
use crate::services::Services;
use crate::{audit, fail};
use axum::extract::Extension;
use axum::http::StatusCode;
use axum::middleware::from_fn;
use axum::routing::{get, post};
use axum::{Json, Router};
use common::dal::audit::NewAuditEntry;
use common::dal::payments::{self, Payment, Received};
use common::dal::{differences, offers, orders, payouts, requests, users};
use common::model::audit::AuditAction;
use common::model::auth::AuthUser;
use common::model::enums::{Locale, PaymentProvider, PaymentStatus, PayoutKind, PayoutStatus, RequestStatus};
use common::model::error::ErrorCode;
use common::model::payment::{AdminPayment, Declaration, PaymentStarted, Payout, PayoutSent, Receipt, Recovery, StartDifference, StartPayment, is_payable, is_valid_reference};
use common::routes::{
    PATH_DIFFERENCE_PAYMENTS, PATH_PAYMENT_DECLARATION, PATH_PAYMENT_RECEIPT, PATH_PAYMENT_REJECTION, PATH_PAYMENTS, PATH_PAYOUT_SENT, PATH_PAYOUTS, PATH_RECOVERIES, PATH_REQUEST_PAYMENTS,
    page_request,
};
use serde::Deserialize;
use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;

const PAGE_SIZE: i64 = 50;
/// Of any currency.
const MAX_DECIMALS: u32 = 3;
/// Keeps the offset from overflowing.
const MAX_PAGE: i64 = 1_000_000;

pub fn payment_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(PATH_REQUEST_PAYMENTS, post(start))
        .route(PATH_DIFFERENCE_PAYMENTS, post(start_difference))
        .route(PATH_PAYMENT_DECLARATION, post(declare))
        .layer(from_fn(require_user))
}

pub fn admin_payment_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(PATH_PAYMENTS, get(list))
        .route(PATH_PAYMENT_RECEIPT, post(receipt))
        .route(PATH_PAYMENT_REJECTION, post(reject))
        .route(PATH_PAYOUTS, get(list_payouts))
        .route(PATH_PAYOUT_SENT, post(send_payout))
        .route(PATH_RECOVERIES, get(recoveries))
}

/// Tells the customer how to pay an option. Asking again gives the same payment, and choosing
/// another option replaces it.
async fn start(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids(request_id): Ids<Uuid>,
    JsonBody(StartPayment { option_id, locale }): JsonBody<StartPayment>,
) -> Result<Json<PaymentStarted>, ApiError> {
    let Some(provider) = services.payments.as_deref() else {
        return Err(ErrorCode::PaymentUnavailable.into());
    };
    let mut transaction = begin(&services).await?;
    if lock(&mut transaction, &user, request_id).await? != RequestStatus::Open {
        return Err(ErrorCode::Outdated.into());
    }
    // Whoever is suspending this customer must either find the payment, or stop it here.
    let standing = users::lock_standing(&mut *transaction, user.id).await.map_err(|error| fail!("payments.start.standing", error))?;
    if standing.is_none_or(|standing| standing.suspended) {
        return Err(ErrorCode::AccountSuspended.into());
    }
    let payable = offers::is_payable(&mut transaction, request_id, option_id)
        .await
        .map_err(|error| fail!("payments.start.offer", error, %request_id))?;
    let active = payments::lock_active(&mut transaction, request_id)
        .await
        .map_err(|error| fail!("payments.start.active", error, %request_id))?;
    let is_checking = active.as_ref().is_some_and(|active| active.status == PaymentStatus::Declared);
    if !payable || is_checking {
        return Err(ErrorCode::Outdated.into());
    }
    let payment_id = match active.filter(|active| active.option_id == option_id && active.provider == provider.provider()) {
        Some(same) => same.id,
        None => {
            let id = Uuid::new_v4();
            payments::cancel_active(&mut transaction, request_id)
                .await
                .map_err(|error| fail!("payments.start.replace", error, %request_id))?;
            payments::create(&mut *transaction, id, request_id, option_id, None, provider.provider())
                .await
                .map_err(|error| fail!("payments.start", error, %request_id))?;
            id
        }
    };
    checkout(transaction, provider, payment_id, locale).await
}

/// Tells the customer how to pay for a heavier parcel. Asking again gives the same payment.
async fn start_difference(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids(request_id): Ids<Uuid>,
    JsonBody(StartDifference { locale }): JsonBody<StartDifference>,
) -> Result<Json<PaymentStarted>, ApiError> {
    let Some(provider) = services.payments.as_deref() else {
        return Err(ErrorCode::PaymentUnavailable.into());
    };
    let mut transaction = begin(&services).await?;
    lock(&mut transaction, &user, request_id).await?;
    let due = differences::due(&mut *transaction, request_id)
        .await
        .map_err(|error| fail!("payments.start_difference.due", error, %request_id))?;
    let order = orders::lock(&mut transaction, request_id)
        .await
        .map_err(|error| fail!("payments.start_difference.order", error, %request_id))?;
    let (difference_id, order) = due.zip(order).ok_or(ErrorCode::Outdated)?;
    let active = payments::lock_active(&mut transaction, request_id)
        .await
        .map_err(|error| fail!("payments.start_difference.active", error, %request_id))?;
    let payment_id = match active {
        Some(active) if active.status == PaymentStatus::Declared => return Err(ErrorCode::Outdated.into()),
        Some(same) if same.provider == provider.provider() => same.id,
        _ => {
            let id = Uuid::new_v4();
            payments::cancel_active(&mut transaction, request_id)
                .await
                .map_err(|error| fail!("payments.start_difference.replace", error, %request_id))?;
            payments::create(&mut *transaction, id, request_id, order.option_id, Some(difference_id), provider.provider())
                .await
                .map_err(|error| fail!("payments.start_difference", error, %request_id))?;
            id
        }
    };
    checkout(transaction, provider, payment_id, locale).await
}

async fn checkout(mut transaction: Transaction<'static, Postgres>, provider: &Payments, payment_id: Uuid, locale: Locale) -> Result<Json<PaymentStarted>, ApiError> {
    let payment = find(&mut transaction, payment_id).await?;
    commit(transaction).await?;
    let return_path = page_request(locale, payment.request_id);
    let checkout = provider.checkout(&NewPayment {
        id: payment_id,
        return_path: &return_path,
    });
    Ok(Json(PaymentStarted {
        payment_id,
        option_id: payment.option_id,
        checkout,
        total: payment.total,
        currency: payment.currency,
    }))
}

/// Locks the payment, and what decides its outcome.
pub async fn find(connection: &mut PgConnection, payment_id: Uuid) -> Result<Payment, ApiError> {
    let payment = payments::lock(connection, payment_id).await.map_err(|error| fail!("payments.lock", error, %payment_id))?;
    Ok(payment.ok_or(ErrorCode::NotFound)?)
}

/// "I have paid". Never refused because the offer is gone: the money may be on its way, and has to be
/// looked for.
async fn declare(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids((request_id, payment_id)): Ids<(Uuid, Uuid)>,
    JsonBody(Declaration { payer_phone }): JsonBody<Declaration>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = begin(&services).await?;
    let payment = find(&mut transaction, payment_id).await?;
    if payment.customer_id != user.id || payment.request_id != request_id {
        return Err(ErrorCode::NotFound.into());
    }
    if payment.provider != PaymentProvider::Manual {
        return Err(ErrorCode::InvalidValue.into());
    }
    // A repeated click. After a rejection, the customer may insist.
    if payment.declared && matches!(payment.status, PaymentStatus::Declared | PaymentStatus::Cancelled) {
        return Ok(StatusCode::NO_CONTENT);
    }
    if !matches!(payment.status, PaymentStatus::Started | PaymentStatus::Cancelled | PaymentStatus::Rejected) {
        return Err(ErrorCode::Outdated.into());
    }
    payments::declare(&mut transaction, &payment, &payer_phone)
        .await
        .map_err(|error| fail!("payments.declare", error, %payment_id))?;
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settled {
    Accepted,
    Refunded,
    /// This transaction was recorded before.
    AlreadyDone,
}

/// Decides what money that arrived does: it accepts the offer, pays for a heavier parcel, or goes back. Call with the payment locked
/// in this transaction. `actor_id` is the admin who found it, if any. More money for a payment that had
/// its own goes back, unless the price difference is still due.
pub async fn settle(services: &Services, connection: &mut PgConnection, payment: Payment, received: &Received<'_>, actor_id: Option<Uuid>) -> Result<Settled, ApiError> {
    let payment = if matches!(payment.status, PaymentStatus::Accepted | PaymentStatus::Refunded) {
        let payment_id = payment.id;
        let known = payments::has_transaction(&mut *connection, &payment, received.reference)
            .await
            .map_err(|error| fail!("payments.settle.known", error, %payment_id))?;
        if known {
            return Ok(Settled::AlreadyDone);
        }
        payments::create_extra(&mut *connection, payment)
            .await
            .map_err(|error| fail!("payments.settle.extra", error, %payment_id))?
    } else {
        payment
    };
    let payment = &payment;
    let Payment {
        id: payment_id,
        request_id,
        customer_id,
        shopper_id,
        ..
    } = *payment;
    let in_time = match &payment.difference {
        // It has no time limit.
        Some(difference) => differences::is_payable(&mut *connection, difference.id)
            .await
            .map_err(|error| fail!("payments.settle.payable", error, %payment_id))?,
        None => payments::is_in_time(&mut *connection, payment_id, received.paid_at)
            .await
            .map_err(|error| fail!("payments.settle.in_time", error, %payment_id))?,
    };
    let accepted = in_time && received.amount == payment.total;
    let stored = payments::receive(connection, payment, received, accepted)
        .await
        .map_err(|error| fail!("payments.settle.receive", error, %payment_id))?;
    if !stored {
        return Err(ErrorCode::ReferenceUsed.into());
    }
    let product = payment.product.clone();
    if !accepted {
        payouts::refund(&mut *connection, payment_id)
            .await
            .map_err(|error| fail!("payments.settle.refund", error, %payment_id))?;
        if payment.status == PaymentStatus::Declared && payment.difference.is_none() {
            offers::release(&mut *connection, request_id)
                .await
                .map_err(|error| fail!("payments.settle.release", error, %payment_id))?;
        }
        notifications::queue(services, connection, customer_id, &Notification::PaymentRefunded { request_id, product }).await?;
        return Ok(Settled::Refunded);
    }
    // Of another option, if the customer changed their mind after paying this one.
    payments::cancel_active(connection, request_id)
        .await
        .map_err(|error| fail!("payments.settle.cancel_others", error, %payment_id))?;
    if let Some(difference) = &payment.difference {
        let order = orders::lock(connection, request_id)
            .await
            .map_err(|error| fail!("payments.settle.difference.order", error, %payment_id))?
            .ok_or(ErrorCode::NotFound)?;
        differences::set_paid(connection, &order, difference.id, payment.total_euros)
            .await
            .map_err(|error| fail!("payments.settle.difference", error, %payment_id))?;
        notifications::queue(services, connection, customer_id, &Notification::DifferencePaid { request_id, product }).await?;
        return Ok(Settled::Accepted);
    }
    offers::accept(connection, request_id, payment.offer_id)
        .await
        .map_err(|error| fail!("payments.settle.accept", error, %payment_id))?;
    requests::set_paid(connection, request_id, payment.option_id, actor_id)
        .await
        .map_err(|error| fail!("payments.settle.paid", error, %payment_id))?;
    let hours = orders::create(&mut *connection, request_id, shopper_id)
        .await
        .map_err(|error| fail!("payments.settle.order", error, %payment_id))?;
    notifications::queue(services, connection, customer_id, &Notification::PaymentReceived { request_id, product: product.clone() }).await?;
    notifications::queue_for_shopper(services, connection, shopper_id, &Notification::OfferAccepted { shopper_id, product, hours }).await?;
    Ok(Settled::Accepted)
}

/// What a provider collected. Repeating it changes nothing.
pub async fn collect(services: &Services, provider: PaymentProvider, collected: &Collected) -> Result<(), ApiError> {
    let payment_id = collected.payment_id;
    let mut transaction = begin(services).await?;
    let payment = payments::lock(&mut transaction, payment_id).await.map_err(|error| fail!("payments.collect", error, %payment_id))?;
    let Some(payment) = payment.filter(|payment| payment.provider == provider) else {
        tracing::error!(action = "payments.collect", %payment_id, "a provider collected money for an unknown payment");
        return Ok(());
    };
    let received = Received {
        amount: collected.amount,
        paid_at: collected.paid_at,
        reference: &collected.reference,
    };
    match settle(services, &mut transaction, payment, &received, None).await {
        Ok(_) => commit(transaction).await,
        Err(ApiError(ErrorCode::ReferenceUsed)) => {
            tracing::error!(action = "payments.collect", %payment_id, "a provider used one transaction for two payments");
            Ok(())
        }
        Err(error) => Err(error),
    }
}

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    search: String,
    #[serde(default)]
    page: i64,
}

async fn list(Extension(services): Extension<Services>, Params(Search { search, page }): Params<Search>) -> Result<Json<Vec<AdminPayment>>, ApiError> {
    // Postgres refuses this character with an error.
    if search.contains('\0') {
        return Err(ErrorCode::InvalidValue.into());
    }
    let list = payments::for_admin(&services.pool, search.trim(), page.clamp(0, MAX_PAGE), PAGE_SIZE)
        .await
        .map_err(|error| fail!("payments.list", error))?;
    Ok(Json(list))
}

/// An admin found the money of a transfer.
async fn receipt(Extension(services): Extension<Services>, Extension(admin): Extension<AuthUser>, Ids(payment_id): Ids<Uuid>, JsonBody(receipt): JsonBody<Receipt>) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let payment = find(&mut transaction, payment_id).await?;
    let now = i64::try_from(now_secs()).unwrap_or(i64::MAX);
    if payment.provider != PaymentProvider::Manual || !receipt.is_valid(payment.decimals(), now) {
        return Err(ErrorCode::InvalidValue.into());
    }
    let received = Received {
        amount: receipt.amount,
        paid_at: receipt.paid_at,
        reference: receipt.reference.trim(),
    };
    // Two admins may enter the same transfer, with a mistake in its number.
    let had_money = matches!(payment.status, PaymentStatus::Accepted | PaymentStatus::Refunded);
    if had_money != receipt.another {
        return Err(ErrorCode::Outdated.into());
    }
    let (customer_id, request_reference) = (payment.customer_id, payment.reference.clone());
    if settle(&services, &mut transaction, payment, &received, Some(admin.id)).await? == Settled::AlreadyDone {
        return Err(ErrorCode::ReferenceUsed.into());
    }
    let entry = NewAuditEntry {
        subject_id: Some(customer_id),
        detail: &request_reference,
        ..NewAuditEntry::new(admin.id, AuditAction::PaymentReceived)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// An admin found no money. The customer may pay again.
async fn reject(Extension(services): Extension<Services>, Extension(admin): Extension<AuthUser>, Ids(payment_id): Ids<Uuid>) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let payment = find(&mut transaction, payment_id).await?;
    let waits = payment.declared && matches!(payment.status, PaymentStatus::Declared | PaymentStatus::Cancelled);
    if !waits {
        return Err(ErrorCode::Outdated.into());
    }
    payments::reject(&mut *transaction, payment_id).await.map_err(|error| fail!("payments.reject", error, %payment_id))?;
    if payment.status == PaymentStatus::Declared && payment.difference.is_none() {
        offers::release(&mut *transaction, payment.request_id)
            .await
            .map_err(|error| fail!("payments.reject.release", error, %payment_id))?;
    }
    let notification = Notification::PaymentMissing {
        request_id: payment.request_id,
        product: payment.product,
    };
    notifications::queue(&services, &mut transaction, payment.customer_id, &notification).await?;
    let entry = NewAuditEntry {
        subject_id: Some(payment.customer_id),
        detail: &payment.reference,
        ..NewAuditEntry::new(admin.id, AuditAction::PaymentRejected)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Filter {
    status: PayoutStatus,
    #[serde(default)]
    page: i64,
}

async fn list_payouts(Extension(services): Extension<Services>, Params(Filter { status, page }): Params<Filter>) -> Result<Json<Vec<Payout>>, ApiError> {
    let list = payouts::for_admin(&services.pool, status, page.clamp(0, MAX_PAGE), PAGE_SIZE)
        .await
        .map_err(|error| fail!("payouts.list", error))?;
    Ok(Json(list))
}

/// An admin sent the money, by hand.
async fn send_payout(
    Extension(services): Extension<Services>,
    Extension(admin): Extension<AuthUser>,
    Ids(payout_id): Ids<Uuid>,
    JsonBody(PayoutSent { amount, transaction: reference }): JsonBody<PayoutSent>,
) -> Result<StatusCode, ApiError> {
    if !is_valid_reference(&reference) || !is_payable(amount, MAX_DECIMALS) {
        return Err(ErrorCode::InvalidValue.into());
    }
    let mut transaction = audit::begin(&services).await?;
    let sent = payouts::set_sent(&mut transaction, payout_id, amount, admin.id, reference.trim())
        .await
        .map_err(|error| fail!("payouts.send", error, %payout_id))?
        .ok_or(ErrorCode::Outdated)?;
    let (request_id, product) = (sent.request_id, sent.product);
    let entry = match (sent.kind, sent.shopper_id) {
        (kind, Some(shopper_id)) => {
            let news = if kind == PayoutKind::Balance {
                Notification::BalanceSent { shopper_id, product }
            } else {
                Notification::AdvanceSent { shopper_id, product }
            };
            // Otherwise they were told that they have to give it back.
            if !sent.was_cancelled {
                notifications::queue_for_shopper(&services, &mut transaction, shopper_id, &news).await?;
            }
            NewAuditEntry {
                organisation_id: Some(shopper_id),
                detail: &sent.reference,
                ..NewAuditEntry::new(admin.id, AuditAction::PayoutSent)
            }
        }
        _ => {
            notifications::queue(&services, &mut transaction, sent.customer_id, &Notification::RefundSent { request_id, product }).await?;
            NewAuditEntry {
                subject_id: Some(sent.customer_id),
                detail: &sent.reference,
                ..NewAuditEntry::new(admin.id, AuditAction::PayoutSent)
            }
        }
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn recoveries(Extension(services): Extension<Services>) -> Result<Json<Vec<Recovery>>, ApiError> {
    let list = payouts::recoveries(&services.pool).await.map_err(|error| fail!("payouts.recoveries", error))?;
    Ok(Json(list))
}
