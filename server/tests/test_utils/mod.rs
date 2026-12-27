#![allow(dead_code)] // Each test binary uses a part of this module.

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum_extra::extract::cookie::Key;
use common::dal::users::{self, NewUser};
use common::model::access::{Access, SiteScope};
use common::model::enums::{Locale, OrganisationRole, SiteKind};
use common::model::error::{ErrorCode, ErrorResponse};
use common::model::organisation::{BackofficeMe, CreateOrganisationRequest, InviteMemberRequest, InviteRequest, Team};
use common::model::phone::Phone;
use common::model::places::{NewCity, Places};
use common::model::site::SiteDetails;
use common::routes::*;
use http_body_util::BodyExt;
use leptos::prelude::LeptosOptions;
use serde::Serialize;
use serde::de::DeserializeOwned;
use server::auth::session::{self, Claims};
use server::db::MIGRATOR;
use server::email::{Email, Mailer};
use server::outbox::deliver_due;
use server::router::build_router;
use server::services::Services;
use sqlx::postgres::PgPoolOptions;
use sqlx::{AssertSqlSafe, Connection, PgConnection, PgPool};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;
use uuid::Uuid;

/// Built files do not exist in tests, so the site root is the source assets directory.
pub const SITE_ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../public");
const DEFAULT_SERVER_URL: &str = "postgres://postgres:postgres@localhost:5498/postgres";

pub fn services(pool: PgPool) -> Services {
    Services {
        pool,
        cookie_key: Key::from(&[7; 64]),
        token_secret: b"a secret of at least thirty-two bytes".as_slice().into(),
        base_url: "http://localhost:3000".into(),
        mailer: Mailer::Memory(Arc::default()),
        scheduler: None,
        social: Arc::default(),
        whatsapp: None,
    }
}

/// For requests that never reach the database.
pub fn services_without_database() -> Services {
    services(PgPool::connect_lazy("postgres://unused").unwrap())
}

pub fn options() -> LeptosOptions {
    LeptosOptions::builder().output_name("sapotea").site_root(SITE_ROOT).build()
}

pub async fn text(response: Response) -> String {
    String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap()
}

fn server_url() -> String {
    std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| DEFAULT_SERVER_URL.into())
}

fn database_url(name: &str) -> String {
    format!("{}/{name}", server_url().rsplit_once('/').unwrap().0)
}

async fn connect_to_server() -> PgConnection {
    PgConnection::connect(&server_url()).await.expect("cannot reach the test Postgres: run ./scripts/db.sh test")
}

async fn execute(connection: &mut PgConnection, sql: String) {
    sqlx::query(AssertSqlSafe(sql)).execute(connection).await.unwrap();
}

/// A migrated database to clone, named after the migrations so that changing them makes a new one.
async fn template(connection: &mut PgConnection) -> String {
    let mut hasher = DefaultHasher::new();
    for migration in MIGRATOR.iter() {
        (migration.version, &migration.checksum).hash(&mut hasher);
    }
    let name = format!("template_{:016x}", hasher.finish());
    // Held until the connection closes: tests run in parallel processes.
    execute(connection, "SELECT pg_advisory_lock(1)".into()).await;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
        .bind(&name)
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    if !exists {
        // Renamed once complete, so that a failed migration leaves no usable template.
        let building = format!("{name}_building");
        execute(connection, format!("DROP DATABASE IF EXISTS {building}")).await;
        execute(connection, format!("CREATE DATABASE {building}")).await;
        let mut target = PgConnection::connect(&database_url(&building)).await.unwrap();
        MIGRATOR.run(&mut target).await.unwrap();
        target.close().await.unwrap();
        execute(connection, format!("ALTER DATABASE {building} RENAME TO {name}")).await;
    }
    name
}

/// The whole server with its own database, which is dropped with it.
pub struct TestApp {
    pub services: Services,
    database: String,
}

impl TestApp {
    pub async fn new() -> Self {
        let database = format!("test_{}", Uuid::new_v4().simple());
        let mut connection = connect_to_server().await;
        let template = template(&mut connection).await;
        execute(&mut connection, format!("CREATE DATABASE {database} TEMPLATE {template}")).await;
        connection.close().await.unwrap();
        let pool = PgPoolOptions::new().max_connections(2).connect(&database_url(&database)).await.unwrap();
        Self { services: services(pool), database }
    }

    pub async fn send(&self, request: Request<Body>) -> Response {
        build_router(options(), self.services.clone()).oneshot(request).await.unwrap()
    }

    pub async fn get(&self, path: &str, cookie: Option<&str>) -> Response {
        let request = Request::get(path).header(header::COOKIE, cookie.unwrap_or_default());
        self.send(request.body(Body::empty()).unwrap()).await
    }

    pub async fn post(&self, path: &str, body: &impl Serialize) -> Response {
        let request = Request::post(path).header(header::CONTENT_TYPE, "application/json");
        self.send(request.body(Body::from(serde_json::to_vec(body).unwrap())).unwrap()).await
    }

    fn emails(&self) -> Arc<Mutex<Vec<Email>>> {
        match &self.services.mailer {
            Mailer::Memory(emails) => emails.clone(),
            _ => unreachable!("tests keep emails in memory"),
        }
    }

    pub async fn email_count(&self) -> usize {
        deliver_due(&self.services).await.unwrap();
        self.emails().lock().unwrap().len()
    }

    /// Does the work of the scheduled task, and takes the last email.
    pub async fn next_email(&self) -> Email {
        deliver_due(&self.services).await.unwrap();
        self.emails().lock().unwrap().pop().expect("no email was sent")
    }
}

impl Drop for TestApp {
    /// On its own thread, because dropping cannot wait for async work.
    fn drop(&mut self) {
        let sql = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.database);
        let cleanup = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            runtime.block_on(async { execute(&mut connect_to_server().await, sql).await });
        });
        let _ = cleanup.join();
    }
}

/// The `name=value` part of the session cookie a response sets.
pub fn session_cookie(response: &Response) -> String {
    let cookies = response.headers().get_all(header::SET_COOKIE).iter().map(|cookie| cookie.to_str().unwrap());
    let cookie = cookies.into_iter().find(|cookie| cookie.starts_with("session=")).expect("no session cookie");
    cookie.split(';').next().unwrap().to_owned()
}

pub fn token_in(email: &Email) -> String {
    email.body.split("token=").nth(1).expect("no link in the email").split_whitespace().next().unwrap().to_owned()
}

#[track_caller]
pub fn assert_status(response: &Response, status: StatusCode) {
    assert_eq!(response.status(), status);
}

/// Creates a confirmed user and returns their session cookie.
pub async fn user(app: &TestApp, email: &str) -> String {
    let pool = &app.services.pool;
    let user = NewUser {
        id: Uuid::new_v4(),
        email,
        password_hash: "-",
        first_name: "Ada",
        last_name: "Lovelace",
        phone: &Phone::parse("+221771234567").unwrap(),
        locale: Locale::Fr,
    };
    let subject = users::register(pool, &user).await.unwrap().unwrap();
    users::confirm(pool, subject.id, subject.auth_version).await.unwrap();
    let jar = session::jar(&Default::default(), &app.services.cookie_key);
    session_cookie(&session::start(jar, &Claims::new(subject.id, subject.auth_version)).into_response())
}

pub async fn admin(app: &TestApp) -> String {
    let cookie = user(app, "admin@example.com").await;
    users::make_admin(&app.services.pool, "admin@example.com").await.unwrap();
    cookie
}

pub async fn send(app: &TestApp, method: Method, path: &str, cookie: &str, body: &impl Serialize) -> Response {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, "application/json");
    app.send(request.body(Body::from(serde_json::to_vec(body).unwrap())).unwrap()).await
}

pub async fn post(app: &TestApp, path: &str, cookie: &str, body: &impl Serialize) -> Response {
    send(app, Method::POST, path, cookie, body).await
}

pub async fn put(app: &TestApp, path: &str, cookie: &str, body: &impl Serialize) -> Response {
    send(app, Method::PUT, path, cookie, body).await
}

pub async fn delete(app: &TestApp, path: &str, cookie: &str) -> Response {
    send(app, Method::DELETE, path, cookie, &()).await
}

pub async fn json<T: DeserializeOwned>(response: Response) -> T {
    assert_status(&response, StatusCode::OK);
    serde_json::from_str(&text(response).await).unwrap()
}

pub async fn assert_error(response: Response, status: StatusCode, code: ErrorCode) {
    assert_eq!(response.status(), status);
    assert_eq!(serde_json::from_str::<ErrorResponse>(&text(response).await).unwrap().code, code);
}

pub async fn me(app: &TestApp, cookie: &str) -> BackofficeMe {
    json(app.get(ABS_BACKOFFICE_ME, Some(cookie)).await).await
}

pub async fn team(app: &TestApp, organisation: Uuid, cookie: &str) -> Team {
    json(app.get(&abs_team(organisation), Some(cookie)).await).await
}

pub fn invite(email: &str) -> InviteRequest {
    InviteRequest {
        email: email.into(),
        locale: Locale::En,
    }
}

pub fn access(roles: &[OrganisationRole]) -> Access {
    Access {
        roles: roles.to_vec(),
        sites: SiteScope::All,
    }
}

pub fn invite_as(email: &str, roles: &[OrganisationRole]) -> InviteMemberRequest {
    InviteMemberRequest {
        email: email.into(),
        locale: Locale::En,
        access: access(roles),
    }
}

pub async fn create(app: &TestApp, admin: &str, owner: &str) -> Response {
    let request = CreateOrganisationRequest {
        name: "Acme".into(),
        owner: invite(owner),
    };
    post(app, ABS_ADMIN_ORGANISATIONS, admin, &request).await
}

pub async fn accept_only_invitation(app: &TestApp, cookie: &str) -> Uuid {
    let invitation = me(app, cookie).await.invitations[0].id;
    assert_status(&post(app, &abs_accept_invitation(invitation), cookie, &()).await, StatusCode::NO_CONTENT);
    me(app, cookie).await.memberships[0].organisation_id
}

/// An organisation, its owner's cookie, and a member's.
pub async fn organisation(app: &TestApp) -> (Uuid, String, String) {
    let admin = admin(app).await;
    assert_status(&create(app, &admin, "owner@example.com").await, StatusCode::CREATED);
    let owner = user(app, "owner@example.com").await;
    let id = accept_only_invitation(app, &owner).await;
    assert_status(
        &post(app, &abs_invitations(id), &owner, &invite_as("member@example.com", &[OrganisationRole::Support])).await,
        StatusCode::ACCEPTED,
    );
    let member = user(app, "member@example.com").await;
    accept_only_invitation(app, &member).await;
    (id, owner, member)
}

pub struct Carrier {
    pub id: Uuid,
    /// The owner's cookie.
    pub owner: String,
}

/// Two carriers, and a city to deliver to.
pub struct Carriers {
    pub admin: String,
    pub acme: Carrier,
    pub globex: Carrier,
    pub dakar: Uuid,
}

pub async fn carriers(app: &TestApp) -> Carriers {
    let admin = admin(app).await;
    let mut created = Vec::new();
    for name in ["Acme", "Globex"] {
        let email = format!("{}@example.com", name.to_lowercase());
        let request = CreateOrganisationRequest {
            name: name.into(),
            owner: invite(&email),
        };
        assert_status(&post(app, ABS_ADMIN_ORGANISATIONS, &admin, &request).await, StatusCode::CREATED);
        let owner = user(app, &email).await;
        let id = accept_only_invitation(app, &owner).await;
        created.push(Carrier { id, owner });
    }
    let city = NewCity {
        country: "SN".into(),
        name: "Dakar".into(),
    };
    assert_status(&post(app, ABS_ADMIN_CITIES, &admin, &city).await, StatusCode::CREATED);
    let places: Places = json(app.get(ABS_PLACES, None).await).await;
    let globex = created.pop().unwrap();
    Carriers {
        admin,
        acme: created.pop().unwrap(),
        globex,
        dakar: places.cities[0].id,
    }
}

pub fn site(kind: SiteKind, name: &str, city_id: Uuid) -> SiteDetails {
    SiteDetails {
        kind,
        name: name.into(),
        city_id,
        address: "12 rue de la Paix".into(),
        landmarks: "Near the pharmacy".into(),
        phone: Phone::parse("+221771234567"),
    }
}
