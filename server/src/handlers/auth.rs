use crate::auth::middleware::require_user;
use crate::auth::password;
use crate::auth::session::{self, Claims};
use crate::auth::token::{self, Purpose};
use crate::email::{self, checked_email};
use crate::error::{ApiError, JsonBody};
use crate::services::Services;
use crate::whatsapp::new_code;
use crate::{audit, fail, outbox, ratelimit};
use app::paths::Page;
use axum::extract::Extension;
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::from_fn;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use common::dal::audit::NewAuditEntry;
use common::dal::phone_verifications;
use common::dal::users::{self, Account, NewUser};
use common::model::audit::AuditAction;
use common::model::auth::{AuthUser, ConfirmRequest, EmailRequest, LoginRequest, PhoneStatus, PhoneVerification, RegisterRequest, ResetPasswordRequest, UpdatePhoneRequest};
use common::model::enums::Locale;
use common::model::error::ErrorCode;
use common::model::phone::Phone;
use common::model::validation::{is_valid_name, is_valid_password};
use common::routes::*;
use rust_i18n::t;
use uuid::Uuid;

pub fn auth_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(PATH_REGISTER, post(register))
        .route(PATH_CONFIRM, post(confirm))
        .route(PATH_RESEND_CONFIRMATION, post(resend_confirmation))
        .route(PATH_LOGIN, post(login))
        .route(PATH_LOGOUT, post(logout))
        .route(PATH_FORGOT_PASSWORD, post(forgot_password))
        .route(PATH_RESET_PASSWORD, post(reset_password))
        .merge(phone_routes())
}

fn phone_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(PATH_PHONE, get(phone_status).put(update_phone))
        .route(PATH_PHONE_VERIFICATION, post(verify_phone))
        .layer(from_fn(require_user))
}

fn link(services: &Services, page: Page, locale: Locale, token: &str) -> String {
    format!("{}{}?token={token}", services.base_url, page.path(locale.into()))
}

fn check_password(password: &str) -> Result<(), ApiError> {
    if is_valid_password(password) { Ok(()) } else { Err(ErrorCode::InvalidPassword.into()) }
}

async fn hash(password: String) -> Result<String, ApiError> {
    password::hash(password).await.map_err(|error| fail!("auth.hash_password", error))
}

async fn find_account(services: &Services, email: &str) -> Result<Option<Account>, ApiError> {
    users::find_by_email(&services.pool, email).await.map_err(|error| fail!("auth.find_account", error))
}

/// Answers the same whether or not the address has an account. Its owner is told by email.
async fn register(Extension(services): Extension<Services>, headers: HeaderMap, JsonBody(request): JsonBody<RegisterRequest>) -> Result<StatusCode, ApiError> {
    let email = checked_email(&request.email)?;
    let (first_name, last_name) = (request.first_name.trim(), request.last_name.trim());
    if !is_valid_name(first_name) || !is_valid_name(last_name) {
        return Err(ErrorCode::InvalidName.into());
    }
    check_password(&request.password)?;
    let phone = Phone::parse(&request.phone).ok_or(ErrorCode::InvalidPhone)?;
    ratelimit::check_mail(&services, &headers, email).await?;

    let password_hash = hash(request.password).await?;
    let user = NewUser {
        id: Uuid::new_v4(),
        email,
        password_hash: &password_hash,
        first_name,
        last_name,
        phone: &phone,
        locale: request.locale,
    };
    let created = users::register(&services.pool, &user).await.map_err(|error| fail!("auth.register", error))?;
    let message = match created {
        Some(subject) => {
            let token = token::issue(&services.token_secret, Purpose::ConfirmEmail, subject.id, subject.auth_version);
            email::confirmation(email, first_name, &link(&services, Page::Confirm, request.locale, &token), request.locale)
        }
        None => {
            let Some(account) = find_account(&services, email).await? else {
                outbox::queue_decoy(&services).await?;
                return Ok(StatusCode::ACCEPTED);
            };
            let link = format!("{}{}", services.base_url, Page::ForgotPassword.path(account.locale.into()));
            email::already_registered(&account.email, &account.first_name, &link, account.locale)
        }
    };
    outbox::queue(&services, &message).await?;
    Ok(StatusCode::ACCEPTED)
}

async fn resend_confirmation(Extension(services): Extension<Services>, headers: HeaderMap, JsonBody(request): JsonBody<EmailRequest>) -> Result<StatusCode, ApiError> {
    let email = checked_email(&request.email)?;
    ratelimit::check_mail(&services, &headers, email).await?;
    if let Some(account) = find_account(&services, email).await?.filter(|account| !account.confirmed) {
        let token = token::issue(&services.token_secret, Purpose::ConfirmEmail, account.id, account.auth_version);
        let link = link(&services, Page::Confirm, account.locale, &token);
        outbox::queue(&services, &email::confirmation(&account.email, &account.first_name, &link, account.locale)).await?;
    } else {
        outbox::queue_decoy(&services).await?;
    }
    Ok(StatusCode::ACCEPTED)
}

async fn confirm(Extension(services): Extension<Services>, JsonBody(request): JsonBody<ConfirmRequest>) -> Result<StatusCode, ApiError> {
    let claims = token::verify(&services.token_secret, Purpose::ConfirmEmail, &request.token).ok_or(ErrorCode::InvalidToken)?;
    let confirmed = users::confirm(&services.pool, claims.user_id, claims.auth_version)
        .await
        .map_err(|error| fail!("auth.confirm", error))?;
    if confirmed { Ok(StatusCode::NO_CONTENT) } else { Err(ErrorCode::InvalidToken.into()) }
}

async fn login(Extension(services): Extension<Services>, headers: HeaderMap, JsonBody(request): JsonBody<LoginRequest>) -> Result<impl IntoResponse, ApiError> {
    let email = request.email.trim();
    ratelimit::check_login(&services, &headers, email).await?;
    let account = find_account(&services, email).await?;
    let password_hash = account.as_ref().and_then(|account| account.password_hash.clone());
    let matches = password::verify(request.password, password_hash).await;
    let Some(account) = account.filter(|_| matches) else {
        ratelimit::record_login_failure(&services, email).await?;
        return Err(ErrorCode::InvalidCredentials.into());
    };
    // Only someone who knows the password learns the account's state.
    if !account.confirmed {
        return Err(ErrorCode::EmailUnconfirmed.into());
    }
    if account.suspended {
        return Err(ErrorCode::AccountSuspended.into());
    }
    let jar = session::jar(&headers, &services.cookie_key);
    let jar = session::start(jar, &Claims::new(account.id, account.auth_version));
    Ok((jar, Json(AuthUser::from(account))))
}

async fn logout(Extension(services): Extension<Services>, headers: HeaderMap) -> impl IntoResponse {
    (session::end(session::jar(&headers, &services.cookie_key)), StatusCode::NO_CONTENT)
}

/// Answers the same whether or not the address has an account.
async fn forgot_password(Extension(services): Extension<Services>, headers: HeaderMap, JsonBody(request): JsonBody<EmailRequest>) -> Result<StatusCode, ApiError> {
    let email = checked_email(&request.email)?;
    ratelimit::check_mail(&services, &headers, email).await?;
    if let Some(account) = find_account(&services, email).await? {
        let token = token::issue(&services.token_secret, Purpose::ResetPassword, account.id, account.auth_version);
        let link = link(&services, Page::ResetPassword, account.locale, &token);
        outbox::queue(&services, &email::password_reset(&account.email, &account.first_name, &link, account.locale)).await?;
    } else {
        outbox::queue_decoy(&services).await?;
    }
    Ok(StatusCode::ACCEPTED)
}

async fn reset_password(Extension(services): Extension<Services>, JsonBody(request): JsonBody<ResetPasswordRequest>) -> Result<StatusCode, ApiError> {
    check_password(&request.password)?;
    let claims = token::verify(&services.token_secret, Purpose::ResetPassword, &request.token).ok_or(ErrorCode::InvalidToken)?;
    let password_hash = hash(request.password).await?;
    let reset = users::reset_password(&services.pool, claims.user_id, claims.auth_version, &password_hash)
        .await
        .map_err(|error| fail!("auth.reset_password", error))?;
    if reset { Ok(StatusCode::NO_CONTENT) } else { Err(ErrorCode::InvalidToken.into()) }
}

async fn update_phone(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, JsonBody(request): JsonBody<UpdatePhoneRequest>) -> Result<StatusCode, ApiError> {
    let phone = Phone::parse(&request.phone).ok_or(ErrorCode::InvalidPhone)?;
    let mut transaction = audit::begin(&services).await?;
    let changed = users::set_phone(&mut transaction, user.id, &phone).await.map_err(|error| fail!("auth.update_phone", error))?;
    if changed {
        audit::commit(transaction, &NewAuditEntry::new(user.id, AuditAction::PhoneChanged)).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn phone_status(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>) -> Result<Json<PhoneStatus>, ApiError> {
    let (phone, verified) = users::phone(&services.pool, user.id).await.map_err(|error| fail!("auth.phone_status", error))?;
    Ok(Json(PhoneStatus {
        phone,
        verified,
        can_verify: services.whatsapp.is_some(),
    }))
}

/// The user proves that a number is theirs by sending us the message behind this link.
async fn verify_phone(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>) -> Result<Json<PhoneVerification>, ApiError> {
    let whatsapp = services.whatsapp.as_ref().ok_or(ErrorCode::NotFound)?;
    let code = phone_verifications::start(&services.pool, user.id, &new_code())
        .await
        .map_err(|error| fail!("auth.verify_phone", error))?;
    let text = t!("phone_verification.message", locale = user.locale.as_ref(), code = code);
    Ok(Json(PhoneVerification { url: whatsapp.link(&text) }))
}
