use super::session::{self, Claims};
use crate::error::ApiError;
use crate::services::Services;
use crate::{fail, observe};
use axum::extract::{Extension, RawPathParams, Request, State};
use axum::http::HeaderValue;
use axum::http::header::{CACHE_CONTROL, SET_COOKIE};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use common::dal::{organisations, users};
use common::model::access::Permission;
use common::model::auth::AuthUser;
use common::model::enums::ShopperStatus;
use common::model::error::ErrorCode;
use common::model::organisation::Membership;

/// Adds the signed-in `AuthUser`, if any, to the request, and renews an ageing session.
pub async fn load_session(State(services): State<Services>, mut request: Request, next: Next) -> Result<Response, ApiError> {
    let jar = session::jar(request.headers(), &services.cookie_key);
    let Some(claims) = session::read(&jar) else {
        return Ok(next.run(request).await);
    };
    let user = users::find_for_session(&services.pool, claims.user_id, claims.auth_version)
        .await
        .map_err(|error| fail!("auth.load_session", error))?;
    let Some(user) = user else {
        return Ok(next.run(request).await);
    };
    observe::record_actor(user.id);
    request.extensions_mut().insert(user);

    let mut response = next.run(request).await;
    // The page names the user, so no shared cache may keep it.
    response.headers_mut().entry(CACHE_CONTROL).or_insert(HeaderValue::from_static("private, no-cache"));
    if claims.should_renew() && !sets_session(&response) {
        let renewed = session::start(jar, &Claims::new(claims.user_id, claims.auth_version)).into_response();
        for cookie in renewed.headers().get_all(SET_COOKIE) {
            response.headers_mut().append(SET_COOKIE, cookie.clone());
        }
    }
    Ok(response)
}

/// Signing in or out already decided the session's fate.
fn sets_session(response: &Response) -> bool {
    let prefix = format!("{}=", session::COOKIE_NAME);
    response.headers().get_all(SET_COOKIE).iter().any(|cookie| cookie.as_bytes().starts_with(prefix.as_bytes()))
}

pub async fn require_user(request: Request, next: Next) -> Result<Response, ApiError> {
    match request.extensions().get::<AuthUser>() {
        Some(_) => Ok(next.run(request).await),
        None => Err(ErrorCode::Unauthorized.into()),
    }
}

pub async fn require_admin(request: Request, next: Next) -> Result<Response, ApiError> {
    match request.extensions().get::<AuthUser>() {
        Some(user) if user.admin => Ok(next.run(request).await),
        Some(_) => Err(ErrorCode::Forbidden.into()),
        None => Err(ErrorCode::Unauthorized.into()),
    }
}

/// For routes under `{organisation_id}`. Adds the user's `Membership` to it. Read from
/// the database each time, so removing a member or suspending a shopper takes effect at once.
pub async fn require_member(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, parameters: RawPathParams, mut request: Request, next: Next) -> Result<Response, ApiError> {
    let organisation_id = parameters.iter().find(|(name, _)| *name == "organisation_id").and_then(|(_, value)| value.parse().ok());
    let organisation_id = organisation_id.ok_or(ErrorCode::NotFound)?;
    let membership = organisations::membership(&services.pool, user.id, organisation_id)
        .await
        .map_err(|error| fail!("auth.require_member", error, %organisation_id))?
        .ok_or(ErrorCode::Forbidden)?;
    request.extensions_mut().insert(membership);
    Ok(next.run(request).await)
}

/// For routes behind `require_member`: `.layer(from_fn_with_state(Permission::TeamManage, require_permission))`.
pub async fn require_permission(State(permission): State<Permission>, Extension(membership): Extension<Membership>, request: Request, next: Next) -> Result<Response, ApiError> {
    if membership.allows(permission) {
        Ok(next.run(request).await)
    } else {
        Err(ErrorCode::Forbidden.into())
    }
}

/// For routes behind `require_member`: members of an approved shopper organisation.
pub async fn require_shopper(Extension(membership): Extension<Membership>, request: Request, next: Next) -> Result<Response, ApiError> {
    if membership.shopper == Some(ShopperStatus::Approved) && membership.allows(Permission::OffersManage) {
        Ok(next.run(request).await)
    } else {
        Err(ErrorCode::Forbidden.into())
    }
}
