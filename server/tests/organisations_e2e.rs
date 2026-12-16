mod test_utils;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use axum::response::Response;
use common::dal::users::{self, NewUser};
use common::model::enums::{Locale, OrganisationRole};
use common::model::error::{ErrorCode, ErrorResponse};
use common::model::organisation::{BackofficeMe, CreateOrganisationRequest, InviteRequest, OrganisationSummary, Team};
use common::routes::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use server::auth::session::{self, Claims};
use test_utils::{TestApp, assert_status, session_cookie, text};
use uuid::Uuid;

/// Creates a confirmed user and returns their session cookie.
async fn user(app: &TestApp, email: &str) -> String {
    use axum::response::IntoResponse;
    let pool = &app.services.pool;
    let user = NewUser {
        id: Uuid::new_v4(),
        email,
        password_hash: "-",
        first_name: "Ada",
        last_name: "Lovelace",
        locale: Locale::Fr,
    };
    let subject = users::register(pool, &user).await.unwrap().unwrap();
    users::confirm(pool, subject.id, subject.auth_version).await.unwrap();
    let jar = session::jar(&Default::default(), &app.services.cookie_key);
    session_cookie(&session::start(jar, &Claims::new(subject.id, subject.auth_version)).into_response())
}

async fn admin(app: &TestApp) -> String {
    let cookie = user(app, "admin@example.com").await;
    users::make_admin(&app.services.pool, "admin@example.com").await.unwrap();
    cookie
}

async fn send(app: &TestApp, method: Method, path: &str, cookie: &str, body: &impl Serialize) -> Response {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, "application/json");
    app.send(request.body(Body::from(serde_json::to_vec(body).unwrap())).unwrap()).await
}

async fn post(app: &TestApp, path: &str, cookie: &str, body: &impl Serialize) -> Response {
    send(app, Method::POST, path, cookie, body).await
}

async fn delete(app: &TestApp, path: &str, cookie: &str) -> Response {
    send(app, Method::DELETE, path, cookie, &()).await
}

async fn json<T: DeserializeOwned>(response: Response) -> T {
    assert_status(&response, StatusCode::OK);
    serde_json::from_str(&text(response).await).unwrap()
}

async fn assert_error(response: Response, status: StatusCode, code: ErrorCode) {
    assert_eq!(response.status(), status);
    assert_eq!(serde_json::from_str::<ErrorResponse>(&text(response).await).unwrap().code, code);
}

async fn me(app: &TestApp, cookie: &str) -> BackofficeMe {
    json(app.get(ABS_BACKOFFICE_ME, Some(cookie)).await).await
}

async fn team(app: &TestApp, organisation: Uuid, cookie: &str) -> Team {
    json(app.get(&abs_team(organisation), Some(cookie)).await).await
}

fn invite(email: &str) -> InviteRequest {
    InviteRequest {
        email: email.into(),
        locale: Locale::En,
    }
}

async fn create(app: &TestApp, admin: &str, owner: &str) -> Response {
    let request = CreateOrganisationRequest {
        name: "Acme".into(),
        owner: invite(owner),
    };
    post(app, ABS_ADMIN_ORGANISATIONS, admin, &request).await
}

async fn accept_only_invitation(app: &TestApp, cookie: &str) -> Uuid {
    let invitation = me(app, cookie).await.invitations[0].id;
    assert_status(&post(app, &abs_accept_invitation(invitation), cookie, &()).await, StatusCode::NO_CONTENT);
    me(app, cookie).await.memberships[0].organisation_id
}

/// An organisation, its owner's cookie, and a member's.
async fn organisation(app: &TestApp) -> (Uuid, String, String) {
    let admin = admin(app).await;
    assert_status(&create(app, &admin, "owner@example.com").await, StatusCode::CREATED);
    let owner = user(app, "owner@example.com").await;
    let id = accept_only_invitation(app, &owner).await;
    assert_status(&post(app, &abs_invitations(id), &owner, &invite("member@example.com")).await, StatusCode::ACCEPTED);
    let member = user(app, "member@example.com").await;
    accept_only_invitation(app, &member).await;
    (id, owner, member)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_admin_creates_an_organisation_by_inviting_its_owner() {
    let app = TestApp::new().await;
    let admin = admin(&app).await;
    assert_status(&create(&app, &admin, " Owner@Example.com").await, StatusCode::CREATED);
    let email = app.next_email().await;
    assert_eq!((&*email.kind, email.to.as_str()), ("invitation", "Owner@Example.com"));
    assert!(email.body.contains("join Acme") && email.body.contains("http://localhost:3000/backoffice/"), "{}", email.body);

    let list: Vec<OrganisationSummary> = json(app.get(ABS_ADMIN_ORGANISATIONS, Some(&admin)).await).await;
    assert_eq!(
        (list[0].owner_email.as_deref(), list[0].invited_owner_email.as_deref(), list[0].member_count),
        (None, Some("Owner@Example.com"), 0)
    );

    let owner = user(&app, "owner@example.com").await;
    accept_only_invitation(&app, &owner).await;
    let me = me(&app, &owner).await;
    assert_eq!(me.memberships[0].role, OrganisationRole::Owner);
    assert!(me.invitations.is_empty());
    let list: Vec<OrganisationSummary> = json(app.get(ABS_ADMIN_ORGANISATIONS, Some(&admin)).await).await;
    assert_eq!(
        (list[0].owner_email.as_deref(), list[0].invited_owner_email.as_deref(), list[0].member_count),
        (Some("owner@example.com"), None, 1)
    );

    let again = post(&app, &abs_owner_invitation(list[0].id), &admin, &invite("other@example.com")).await;
    assert_error(again, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_an_admin_creates_organisations() {
    let app = TestApp::new().await;
    let cookie = user(&app, "ada@example.com").await;
    assert_status(&create(&app, &cookie, "ada@example.com").await, StatusCode::FORBIDDEN);
    assert_status(&create(&app, "", "ada@example.com").await, StatusCode::UNAUTHORIZED);
    assert!(me(&app, &cookie).await.invitations.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_owner_address_can_be_corrected() {
    let app = TestApp::new().await;
    let admin = admin(&app).await;
    create(&app, &admin, "wrong@example.com").await;
    let list: Vec<OrganisationSummary> = json(app.get(ABS_ADMIN_ORGANISATIONS, Some(&admin)).await).await;
    let response = post(&app, &abs_owner_invitation(list[0].id), &admin, &invite("right@example.com")).await;
    assert_status(&response, StatusCode::ACCEPTED);
    let wrong = user(&app, "wrong@example.com").await;
    let right = user(&app, "right@example.com").await;
    assert!(me(&app, &wrong).await.invitations.is_empty());
    accept_only_invitation(&app, &right).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_accepts_someone_elses_invitation() {
    let app = TestApp::new().await;
    let admin = admin(&app).await;
    create(&app, &admin, "owner@example.com").await;
    let owner = user(&app, "owner@example.com").await;
    let invitation = abs_accept_invitation(me(&app, &owner).await.invitations[0].id);
    assert_error(post(&app, &invitation, &admin, &()).await, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    assert_status(&post(&app, &invitation, &owner, &()).await, StatusCode::NO_CONTENT);
    assert_status(&post(&app, &invitation, &owner, &()).await, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_member_sees_the_team_but_cannot_manage_it() {
    let app = TestApp::new().await;
    let (id, owner, member) = organisation(&app).await;
    let people = team(&app, id, &member).await.members;
    assert_eq!(people.iter().map(|person| person.role).collect::<Vec<_>>(), [OrganisationRole::Owner, OrganisationRole::Member]);

    post(&app, &abs_invitations(id), &owner, &invite("new@example.com")).await;
    let invitation = team(&app, id, &owner).await.invitations[0].id;
    for response in [
        post(&app, &abs_invitations(id), &member, &invite("friend@example.com")).await,
        delete(&app, &abs_invitation(id, invitation), &member).await,
        delete(&app, &abs_member(id, people[1].user_id), &member).await,
    ] {
        assert_error(response, StatusCode::FORBIDDEN, ErrorCode::Forbidden).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_owner_manages_the_team() {
    let app = TestApp::new().await;
    let (id, owner, member) = organisation(&app).await;
    let already = post(&app, &abs_invitations(id), &owner, &invite("MEMBER@example.com")).await;
    assert_error(already, StatusCode::CONFLICT, ErrorCode::AlreadyMember).await;

    // Inviting twice sends a reminder, not a second invitation.
    for _ in 0..2 {
        assert_status(&post(&app, &abs_invitations(id), &owner, &invite("new@example.com")).await, StatusCode::ACCEPTED);
    }
    let Team { members, invitations } = team(&app, id, &owner).await;
    assert_eq!(invitations.len(), 1);
    assert_status(&delete(&app, &abs_invitation(id, invitations[0].id), &owner).await, StatusCode::NO_CONTENT);
    let invited = user(&app, "new@example.com").await;
    assert!(me(&app, &invited).await.invitations.is_empty());

    assert_status(&delete(&app, &abs_member(id, members[0].user_id), &owner).await, StatusCode::NOT_FOUND);
    assert_status(&delete(&app, &abs_member(id, members[1].user_id), &owner).await, StatusCode::NO_CONTENT);
    assert_status(&app.get(&abs_team(id), Some(&member)).await, StatusCode::FORBIDDEN);
}

#[tokio::test(flavor = "multi_thread")]
async fn organisations_are_isolated() {
    let app = TestApp::new().await;
    let (id, _, member) = organisation(&app).await;
    // The member owns another organisation, which gives no power over the first.
    let admin = user(&app, "admin2@example.com").await;
    users::make_admin(&app.services.pool, "admin2@example.com").await.unwrap();
    create(&app, &admin, "outsider@example.com").await;
    let outsider = user(&app, "outsider@example.com").await;
    let other = accept_only_invitation(&app, &outsider).await;
    let target = team(&app, id, &member).await.members[1].user_id;

    for response in [
        app.get(&abs_team(id), Some(&outsider)).await,
        app.get(&abs_team(id), Some(&admin)).await,
        post(&app, &abs_invitations(id), &outsider, &invite("spy@example.com")).await,
        delete(&app, &abs_member(id, target), &outsider).await,
    ] {
        assert_error(response, StatusCode::FORBIDDEN, ErrorCode::Forbidden).await;
    }
    assert_status(&delete(&app, &abs_member(other, target), &outsider).await, StatusCode::NOT_FOUND);
    assert_status(&app.get(&abs_team(id), None).await, StatusCode::UNAUTHORIZED);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_malformed_id_reveals_nothing() {
    let app = TestApp::new().await;
    let cookie = user(&app, "ada@example.com").await;
    for path in ["/api/backoffice/invitations/nope/accept", "/api/backoffice/organisations/nope/invitations"] {
        let response = post(&app, path, &cookie, &invite("a@example.com")).await;
        assert_status(&response, StatusCode::NOT_FOUND);
        assert_eq!(text(response).await, r#"{"code":"not_found"}"#);
    }
}
