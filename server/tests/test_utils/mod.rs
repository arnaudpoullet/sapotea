#![allow(dead_code)] // Each test binary uses a part of this module.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use axum_extra::extract::cookie::Key;
use http_body_util::BodyExt;
use leptos::prelude::LeptosOptions;
use serde::Serialize;
use server::db::MIGRATOR;
use server::email::{Email, Mailer};
use server::router::build_router;
use server::services::Services;
use sqlx::postgres::PgPoolOptions;
use sqlx::{AssertSqlSafe, Connection, PgConnection, PgPool};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};
use std::time::Duration;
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
        social: Arc::default(),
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

    pub fn email_count(&self) -> usize {
        self.emails().lock().unwrap().len()
    }

    /// Emails are sent in the background, so wait for the next one and take it.
    pub async fn next_email(&self) -> Email {
        for _ in 0..200 {
            if let Some(email) = self.emails().lock().unwrap().pop() {
                return email;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("no email was sent");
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
