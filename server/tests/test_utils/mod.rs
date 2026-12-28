#![allow(dead_code)] // Each test binary uses a part of this module.

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post as post_route;
use axum::{Json, Router};
use axum_extra::extract::cookie::Key;
use common::dal::users::{self, NewUser};
use common::model::access::{Access, SiteScope};
use common::model::carrier::{CarrierStatus, DeliveryZone};
use common::model::enums::{DeliveryMode, LedgerAccount, Locale, OrganisationRole, RateMethod, RequestStatus, ShopperStatus, SiteKind, TransportMode};
use common::model::error::{ErrorCode, ErrorResponse};
use common::model::expedition::ExpeditionDetails;
use common::model::offer::{NewOffer, ReceivedOffer};
use common::model::order::{ItemPrice, Purchase};
use common::model::organisation::{BackofficeMe, CreateOrganisationRequest, InviteMemberRequest, InviteRequest, Team};
use common::model::parcel::{Contents, ParcelCheck};
use common::model::payment::{Declaration, PaymentStarted, Receipt, StartPayment, TransferAccount};
use common::model::phone::Phone;
use common::model::places::{NewCity, Places};
use common::model::pricing::{Catalogue, RateCardDetails, RateRule};
use common::model::request::{Address, Destination, NewRequest, Position, RequestHistory};
use common::model::shipping::Assignment;
use common::model::shopper::{Shopper, ShopperApplication, ShopperDecision};
use common::model::site::SiteDetails;
use common::model::store::Store;
use common::routes::*;
use hmac::{Hmac, KeyInit, Mac};
use http_body_util::BodyExt;
use leptos::prelude::LeptosOptions;
use rust_decimal::{Decimal, dec};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json as value};
use server::auth::session::{self, Claims};
use server::auth::token::now_secs;
use server::db::MIGRATOR;
use server::email::{Email, Mailer};
use server::outbox::deliver_due;
use server::payments::Payments;
use server::payments::manual::Manual;
use server::router::build_router;
use server::services::Services;
use server::whatsapp::{Settings, WhatsApp};
use sha2::Sha256;
use sqlx::postgres::PgPoolOptions;
use sqlx::{AssertSqlSafe, Connection, PgConnection, PgPool};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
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
        payments: Some(Arc::new(Payments::Manual(Manual::new(vec![TransferAccount {
            name: "Wave".into(),
            number: Phone::parse("+221770000000").unwrap(),
        }])))),
        tracking: None,
        is_test: false,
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

/// What the fake Meta server received, and whether it accepts more.
#[derive(Clone, Default)]
pub struct Replies {
    pub messages: Arc<Mutex<Vec<Value>>>,
    pub refuses: Arc<AtomicBool>,
}

/// An app whose WhatsApp messages go to a server on this machine. Ids count from `wamid.1`.
pub async fn app_with_whatsapp(support_email: Option<&str>) -> (TestApp, Replies) {
    async fn receive(State(replies): State<Replies>, Path(id): Path<String>, headers: HeaderMap, Json(reply): Json<Value>) -> Response {
        if id != "our-id" || headers[header::AUTHORIZATION] != "Bearer token" {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        if replies.refuses.load(Ordering::Relaxed) {
            return StatusCode::BAD_REQUEST.into_response();
        }
        let mut messages = replies.messages.lock().unwrap();
        messages.push(reply);
        Json(value!({ "messages": [{ "id": format!("wamid.{}", messages.len()) }] })).into_response()
    }
    let replies = Replies::default();
    let router = Router::new().route("/{id}/messages", post_route(receive)).with_state(replies.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api_url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let mut app = TestApp::new().await;
    app.services.whatsapp = Some(Arc::new(WhatsApp::new(Settings {
        api_url,
        number: Phone::parse("+33100000000").unwrap(),
        phone_number_id: "our-id".into(),
        access_token: "token".into(),
        app_secret: "secret".into(),
        verify_token: "chosen".into(),
        support_email: support_email.map(Into::into),
    })));
    (app, replies)
}

pub fn sign(body: &str, secret: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body.as_bytes());
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

/// Posts a notification to our webhook, as Meta does.
pub async fn deliver(app: &TestApp, body: &str, signature: &str) -> StatusCode {
    let request = Request::post(ABS_WHATSAPP_WEBHOOK).header("X-Hub-Signature-256", signature);
    app.send(request.body(Body::from(body.to_owned())).unwrap()).await.status()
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

/// From France to Senegal, at one price per kilogram, since 1970.
pub fn rate_card(mode: TransportMode, price: Decimal) -> RateCardDetails {
    let (lead_days_min, lead_days_max) = match mode {
        TransportMode::Air => (2, 4),
        TransportMode::Sea => (30, 45),
    };
    RateCardDetails {
        origin: "FR".into(),
        destination: "SN".into(),
        mode,
        currency: "EUR".into(),
        valid_from: 0,
        valid_until: None,
        lead_days_min,
        lead_days_max,
        rules: vec![RateRule {
            goods_type_id: None,
            max_weight_g: None,
            max_side_mm: None,
            method: RateMethod::Weight,
            price,
            divisor: None,
            minimum: Decimal::ZERO,
            round_up_to_g: 1,
        }],
        surcharges: Vec::new(),
    }
}

pub async fn store(app: &TestApp, admin: &str) -> Store {
    let store = Store {
        id: Uuid::new_v4(),
        name: "Shop".into(),
        country: "FR".into(),
        domain: "shop.example".into(),
        active: true,
    };
    assert_status(&put(app, ABS_ADMIN_STORES, admin, &store).await, StatusCode::NO_CONTENT);
    store
}

/// Activates a carrier that delivers in a city, in 1 to 2 days after the parcel's arrival.
pub async fn serve(app: &TestApp, admin: &str, carrier: &Carrier, city_id: Uuid, mode: DeliveryMode) {
    let zone = DeliveryZone {
        city_id,
        mode,
        lead_days_min: 1,
        lead_days_max: 2,
    };
    assert_status(&post(app, &abs_delivery_zones(carrier.id), &carrier.owner, &zone).await, StatusCode::NO_CONTENT);
    let status = CarrierStatus { active: true, preferred: false };
    assert_status(&put(app, &abs_carrier_status(carrier.id), admin, &status).await, StatusCode::NO_CONTENT);
}

/// An approved pickup point that a carrier uses.
pub async fn pickup_point(app: &TestApp, admin: &str, carrier: &Carrier, city: Uuid) -> Uuid {
    let details = site(SiteKind::PickupPoint, "Kiosk", city);
    let suggestion = post(app, &abs_sites(carrier.id), &carrier.owner, &details).await;
    let id: Uuid = serde_json::from_str(&text(suggestion).await).unwrap();
    assert_status(&put(app, &abs_site_approval(id), admin, &details).await, StatusCode::NO_CONTENT);
    id
}

/// A shopper organisation.
pub struct Buyer {
    pub id: Uuid,
    /// The owner's cookie.
    pub owner: String,
}

pub async fn user_id(app: &TestApp, email: &str) -> Uuid {
    users::find_by_email(&app.services.pool, email).await.unwrap().unwrap().id
}

pub async fn decide(app: &TestApp, admin: &str, shopper: Uuid, status: ShopperStatus) -> Response {
    let shoppers: Vec<Shopper> = json(app.get(ABS_ADMIN_SHOPPERS, Some(admin)).await).await;
    let application = shoppers.into_iter().find(|listed| listed.organisation_id == shopper).unwrap().application;
    put(app, &abs_shopper_status(shopper), admin, &ShopperDecision { status, application }).await
}

/// Applies and is approved.
pub async fn approve(app: &TestApp, admin: &str, owner: String) -> Buyer {
    let application = ShopperApplication {
        country: "FR".into(),
        presentation: "I live near the shops.".into(),
    };
    assert_status(&post(app, ABS_SHOPPER_APPLICATION, &owner, &application).await, StatusCode::NO_CONTENT);
    let id = me(app, &owner).await.own_shopper().unwrap().organisation_id;
    assert_status(&decide(app, admin, id, ShopperStatus::Approved).await, StatusCode::NO_CONTENT);
    Buyer { id, owner }
}

pub async fn approve_shopper(app: &TestApp, admin: &str, email: &str) -> Buyer {
    let owner = user(app, email).await;
    approve(app, admin, owner).await
}

/// Joins a shopper organisation, and returns their cookie.
pub async fn associate(app: &TestApp, shopper: &Buyer, email: &str) -> String {
    let invited = post(app, &abs_invitations(shopper.id), &shopper.owner, &invite_as(email, &[OrganisationRole::Associate])).await;
    assert_status(&invited, StatusCode::ACCEPTED);
    let cookie = user(app, email).await;
    let invitation = me(app, &cookie).await.invitations[0].id;
    assert_status(&post(app, &abs_accept_invitation(invitation), &cookie, &()).await, StatusCode::NO_CONTENT);
    cookie
}

/// Everything that an offer needs. Acme delivers by air and sea, Globex by air only.
pub struct Market {
    pub admin: String,
    pub acme: Carrier,
    pub globex: Carrier,
    pub dakar: Uuid,
    pub customer: String,
    pub shopper: Buyer,
    pub request: NewRequest,
    /// 80 euros for two items at 35, weighing 2 kg together.
    pub offer: NewOffer,
}

pub async fn market(app: &TestApp) -> Market {
    let Carriers { admin, acme, globex, dakar } = carriers(app).await;
    let cards = [
        (&acme, rate_card(TransportMode::Air, dec!(10))),
        (&acme, rate_card(TransportMode::Sea, dec!(2))),
        (&globex, rate_card(TransportMode::Air, dec!(12))),
    ];
    for (carrier, card) in cards {
        assert_status(&post(app, &abs_admin_rate_cards(carrier.id), &admin, &card).await, StatusCode::CREATED);
    }
    for carrier in [&acme, &globex] {
        serve(app, &admin, carrier, dakar, DeliveryMode::Home).await;
    }
    let shop = store(app, &admin).await;
    let catalogue: Catalogue = json(app.get(ABS_CATALOGUE, None).await).await;
    let customer = user(app, "ada@example.com").await;
    let shopper = approve_shopper(app, &admin, "shopper@example.com").await;
    Market {
        admin,
        acme,
        globex,
        dakar,
        customer,
        shopper,
        request: request(shop.id, home(dakar)),
        offer: NewOffer {
            price: dec!(80),
            item_price: dec!(35),
            goods_type_id: catalogue.goods_types[0].id,
            package_size_id: catalogue.package_sizes[0].id,
            weight_g: 2000,
        },
    }
}

/// Opens the market's request.
pub async fn ask(app: &TestApp, market: &Market) -> Uuid {
    let created = post(app, ABS_REQUESTS, &market.customer, &market.request).await;
    assert_status(&created, StatusCode::CREATED);
    serde_json::from_str(&text(created).await).unwrap()
}

/// Offers for a request, with this shopper's price. Returns the offer.
pub async fn offer(app: &TestApp, market: &Market, shopper: &Buyer, request: Uuid) -> Uuid {
    let made = post(app, &abs_shopper_offers(shopper.id, request), &shopper.owner, &market.offer).await;
    assert_status(&made, StatusCode::CREATED);
    serde_json::from_str(&text(made).await).unwrap()
}

pub async fn received(app: &TestApp, market: &Market, request: Uuid) -> Vec<ReceivedOffer> {
    json(app.get(&abs_request_offers(request), Some(&market.customer)).await).await
}

pub async fn status(app: &TestApp, market: &Market, request: Uuid) -> RequestStatus {
    json::<RequestHistory>(app.get(&abs_request(request), Some(&market.customer)).await).await.request.status
}

pub async fn start(app: &TestApp, market: &Market, request: Uuid, option_id: Uuid) -> Response {
    post(app, &abs_request_payments(request), &market.customer, &StartPayment { option_id, locale: Locale::En }).await
}

pub async fn declare(app: &TestApp, market: &Market, request: Uuid, payment_id: Uuid) -> Response {
    let payer_phone = Phone::parse("+221785556677").unwrap();
    post(app, &abs_payment_declaration(request, payment_id), &market.customer, &Declaration { payer_phone }).await
}

/// A transfer that an admin finds now.
pub fn found(amount: Decimal) -> Receipt {
    Receipt {
        amount,
        paid_at: i64::try_from(now_secs()).unwrap(),
        reference: Uuid::new_v4().to_string(),
        another: false,
    }
}

/// Pays an option as the customer, and finds the money as an admin. Returns the first refusal, else the last answer.
pub async fn pay(app: &TestApp, market: &Market, request: Uuid, option_id: Uuid) -> Response {
    let started = start(app, market, request, option_id).await;
    if started.status() != StatusCode::OK {
        return started;
    }
    let started: PaymentStarted = json(started).await;
    assert_status(&declare(app, market, request, started.payment_id).await, StatusCode::NO_CONTENT);
    post(app, &abs_payment_receipt(started.payment_id), &market.admin, &found(started.total)).await
}

/// The shopper finds the goods at 35 euros each.
pub async fn confirm(app: &TestApp, shopper: &Buyer, request: Uuid) -> Response {
    post(app, &abs_order_confirmation(shopper.id, request), &shopper.owner, &ItemPrice { price: dec!(35) }).await
}

pub async fn purchase(app: &TestApp, shopper: &Buyer, request: Uuid) -> Response {
    let order = Purchase { store_reference: "FR-1234".into() };
    post(app, &abs_order_purchase(shopper.id, request), &shopper.owner, &order).await
}

/// A request that the customer paid 100 euros for: 80 to the shopper and 20 to Acme, by air.
pub async fn paid(app: &TestApp, market: &Market) -> Uuid {
    let id = ask(app, market).await;
    offer(app, market, &market.shopper, id).await;
    let offers = received(app, market, id).await;
    let option = offers[0].options.iter().find(|option| option.total_euros == dec!(100)).unwrap().id;
    assert_status(&pay(app, market, id, option).await, StatusCode::NO_CONTENT);
    id
}

/// A request whose goods are bought.
pub async fn ordered(app: &TestApp, market: &Market) -> Uuid {
    let id = paid(app, market).await;
    assert_status(&confirm(app, &market.shopper, id).await, StatusCode::NO_CONTENT);
    assert_status(&purchase(app, &market.shopper, id).await, StatusCode::NO_CONTENT);
    id
}

/// A warehouse of Acme in Paris, where the store's country is.
pub async fn warehouse(app: &TestApp, market: &Market, name: &str) -> Uuid {
    sqlx::query("INSERT INTO cities (id, country, name) VALUES ($1, 'FR', 'Paris') ON CONFLICT DO NOTHING")
        .bind(Uuid::new_v4())
        .execute(&app.services.pool)
        .await
        .unwrap();
    let paris: Uuid = sqlx::query_scalar("SELECT id FROM cities WHERE name = 'Paris'").fetch_one(&app.services.pool).await.unwrap();
    let created = post(app, &abs_sites(market.acme.id), &market.acme.owner, &site(SiteKind::Warehouse, name, paris)).await;
    assert_status(&created, StatusCode::CREATED);
    serde_json::from_str(&text(created).await).unwrap()
}

/// Forgets the emails that were sent so far.
pub async fn clear_emails(app: &TestApp) {
    while app.email_count().await > 0 {
        app.next_email().await;
    }
}

/// Every email that waits, as its receiver and subject, sorted.
pub async fn sent_emails(app: &TestApp) -> Vec<(String, String)> {
    let mut sent = Vec::new();
    for _ in 0..app.email_count().await {
        let email = app.next_email().await;
        sent.push((email.to, email.subject));
    }
    sent.sort();
    sent
}

pub async fn run(app: &TestApp, sql: &'static str) {
    sqlx::query(sql).execute(&app.services.pool).await.unwrap();
}

pub fn home(city_id: Uuid) -> Destination {
    Destination::Home(Address {
        city_id,
        district: "Plateau".into(),
        description: "Blue door, second floor".into(),
        landmarks: "Behind the market".into(),
        position: Some(Position {
            latitude_e6: 14_716_677,
            longitude_e6: -17_467_686,
        }),
        phone: Phone::parse("+221771234567").unwrap(),
    })
}

pub fn request(store_id: Uuid, destination: Destination) -> NewRequest {
    NewRequest {
        store_id,
        url: "https://www.shop.example/shoes".into(),
        product: "Running shoes".into(),
        variant: "Size 42, black".into(),
        quantity: 2,
        destination,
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

pub async fn item(app: &TestApp, request: Uuid) -> Uuid {
    sqlx::query_scalar("SELECT i.id FROM items i JOIN transport_orders t ON t.id = i.transport_order_id WHERE t.request_id = $1")
        .bind(request)
        .fetch_one(&app.services.pool)
        .await
        .unwrap()
}

/// What Acme's staff finds in a parcel, whose announced weight is 2 kg.
pub fn found_in(market: &Market, site_id: Uuid, weight_g: i32) -> ParcelCheck {
    ParcelCheck {
        site_id,
        contents: Contents {
            goods_type_id: market.offer.goods_type_id,
            package_size_id: market.offer.package_size_id,
            weight_g,
        },
    }
}

pub async fn check(app: &TestApp, market: &Market, site: Uuid, request: Uuid, weight_g: i32) -> Response {
    let item = item(app, request).await;
    post(app, &abs_parcel_check(market.acme.id, item), &market.acme.owner, &found_in(market, site, weight_g)).await
}

pub async fn history(app: &TestApp, market: &Market, request: Uuid) -> RequestHistory {
    json(app.get(&abs_request(request), Some(&market.customer)).await).await
}

pub async fn balance(app: &TestApp, request: Uuid, account: LedgerAccount) -> Decimal {
    sqlx::query_scalar("SELECT coalesce(sum(euros), 0) FROM ledger_entries WHERE request_id = $1 AND account = $2")
        .bind(request)
        .bind(account)
        .fetch_one(&app.services.pool)
        .await
        .unwrap()
}

/// Joins a carrier, and returns their cookie.
pub async fn member(app: &TestApp, carrier: &Carrier, email: &str, role: OrganisationRole, sites: SiteScope) -> String {
    let mut invitation = invite_as(email, &[role]);
    invitation.access = Access { roles: vec![role], sites };
    assert_status(&post(app, &abs_invitations(carrier.id), &carrier.owner, &invitation).await, StatusCode::ACCEPTED);
    let cookie = user(app, email).await;
    accept_only_invitation(app, &cookie).await;
    cookie
}

/// A checked parcel, which waits in a warehouse for its expedition.
pub async fn checked(app: &TestApp, market: &Market, site: Uuid) -> Uuid {
    let request = ordered(app, market).await;
    assert_status(&check(app, market, site, request, 2000).await, StatusCode::NO_CONTENT);
    request
}

/// Plans an expedition from France to Senegal.
pub async fn plan(app: &TestApp, carrier: &Carrier, mode: TransportMode) -> Uuid {
    let details = ExpeditionDetails {
        mode,
        origin: "FR".into(),
        destination: "SN".into(),
        reference: "AF 718".into(),
        departs_at: 1_800_000_000,
        arrives_at: 1_800_100_000,
    };
    let planned = post(app, &abs_expeditions(carrier.id), &carrier.owner, &details).await;
    assert_status(&planned, StatusCode::CREATED);
    serde_json::from_str(&text(planned).await).unwrap()
}

pub async fn join(app: &TestApp, carrier: &Carrier, expedition: Uuid, request: Uuid) -> Response {
    let item = item(app, request).await;
    put(app, &abs_expedition_parcel(carrier.id, expedition, item), &carrier.owner, &()).await
}

/// Flies checked parcels to Dakar. Returns their shippings.
pub async fn fly(app: &TestApp, market: &Market, requests: &[Uuid]) -> Vec<Uuid> {
    let Market { acme, .. } = market;
    let expedition = plan(app, acme, TransportMode::Air).await;
    let mut shippings = Vec::new();
    for request in requests {
        assert_status(&join(app, acme, expedition, *request).await, StatusCode::NO_CONTENT);
        shippings.push(shipping(app, *request).await);
    }
    for path in [abs_expedition_departure(acme.id, expedition), abs_expedition_arrival(acme.id, expedition)] {
        assert_status(&post(app, &path, &acme.owner, &()).await, StatusCode::NO_CONTENT);
    }
    shippings
}

pub async fn shipping(app: &TestApp, request: Uuid) -> Uuid {
    sqlx::query_scalar("SELECT s.id FROM shippings s JOIN transport_orders t ON t.id = s.transport_order_id WHERE t.request_id = $1")
        .bind(request)
        .fetch_one(&app.services.pool)
        .await
        .unwrap()
}

/// The code that the customer reads on their page.
pub async fn code(app: &TestApp, market: &Market, request: Uuid) -> Option<String> {
    history(app, market, request).await.parcel.unwrap().shipping.unwrap().code
}

/// A code of the same length that is not this one.
pub fn another(code: &str) -> String {
    code.chars().map(|digit| if digit == '9' { '0' } else { char::from(digit as u8 + 1) }).collect()
}

/// Gives it to a courier, who leaves with it.
pub async fn leave_with(app: &TestApp, carrier: &Carrier, shipping: Uuid, courier_id: Uuid, courier: &str) {
    let given = put(app, &abs_shipping_courier(carrier.id, shipping), &carrier.owner, &Assignment { courier_id }).await;
    assert_status(&given, StatusCode::NO_CONTENT);
    assert_status(&post(app, &abs_shipping_start(carrier.id, shipping), courier, &()).await, StatusCode::NO_CONTENT);
}
