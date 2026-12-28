mod test_utils;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::model::enums::{InboundStatus, ParcelStatus, TrackingProvider};
use common::model::error::ErrorCode;
use common::model::order::Order;
use common::model::parcel::{AdminParcel, CustomerParcel, ShopperParcel};
use common::model::request::{AdminRequestDetail, RequestHistory};
use common::model::tracking::{TrackingLink, TrackingOverride};
use common::routes::*;
use server::handlers::tracking::update_due;
use server::tracking::stub::{Event, KEY, KEY_HEADER, Stub, id_of};
use server::tracking::{Provider, Tracking};
use std::sync::Arc;
use test_utils::*;
use uuid::Uuid;

fn tracking() -> Option<Arc<Tracking>> {
    Tracking::new(vec![Provider::Stub(Stub::default())], TrackingProvider::Stub, true).map(Arc::new)
}

fn link(number: &str) -> TrackingLink {
    TrackingLink {
        url: format!("https://parcel.example/track?n={number}"),
        number: Some(number.into()),
        carrier: "Stub Post".into(),
    }
}

/// What the provider's webhook says.
async fn news(app: &TestApp, number: &str, status: InboundStatus, key: &str) -> StatusCode {
    let body = serde_json::to_vec(&Event { id: id_of(number), status }).unwrap();
    let request = Request::post(abs_tracking_webhook(TrackingProvider::Stub)).header(KEY_HEADER, key);
    app.send(request.body(Body::from(body)).unwrap()).await.status()
}

async fn of_shopper(app: &TestApp, market: &Market, request: Uuid) -> ShopperParcel {
    let orders: Vec<Order> = json(app.get(&abs_orders(market.shopper.id), Some(&market.shopper.owner)).await).await;
    orders.into_iter().find(|order| order.request_id == request).unwrap().parcel.unwrap()
}

async fn of_customer(app: &TestApp, market: &Market, request: Uuid) -> CustomerParcel {
    json::<RequestHistory>(app.get(&abs_request(request), Some(&market.customer)).await).await.parcel.unwrap()
}

async fn of_admin(app: &TestApp, market: &Market, request: Uuid) -> AdminParcel {
    let detail: AdminRequestDetail = json(app.get(&abs_admin_request(request), Some(&market.admin)).await).await;
    detail.order.unwrap().parcel.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_parcel_is_followed_to_the_warehouse() {
    let mut app = TestApp::new().await;
    app.services.tracking = tracking();
    let market = market(&app).await;
    let Market { admin, shopper, .. } = &market;
    let rival = approve_shopper(&app, admin, "rival@example.com").await;
    let (one, two) = (ordered(&app, &market).await, ordered(&app, &market).await);
    let created = of_shopper(&app, &market, one).await;
    assert_eq!((created.status, created.inbound), (ParcelStatus::Created, None));

    let save = async |buyer: &Buyer, request: Uuid, link: &TrackingLink| put(&app, &abs_order_tracking(buyer.id, request), &buyer.owner, link).await;
    assert_error(save(&rival, one, &link("AB12345678")).await, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    let paid = paid(&app, &market).await;
    assert_error(save(shopper, paid, &link("AB12345678")).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    for url in ["http://parcel.example/AB12345678", "javascript:alert(1)"] {
        let unsafe_link = TrackingLink {
            url: url.into(),
            ..link("AB12345678")
        };
        assert_error(save(shopper, one, &unsafe_link).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidUrl).await;
    }
    assert_error(save(shopper, one, &link("12-34")).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidValue).await;

    let nameless = TrackingLink {
        carrier: " ".into(),
        ..link("AB12345678")
    };
    assert_error(save(shopper, one, &nameless).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidValue).await;
    let suggested: Vec<String> = json(post(&app, &abs_shopper_tracking_carriers(shopper.id), &shopper.owner, &"AB12345678").await).await;
    assert_eq!(suggested, ["Stub Express", "Stub Post"]);

    // Both orders are in one parcel.
    let spaced = TrackingLink {
        number: Some("ab 12345678".into()),
        ..link("AB12345678")
    };
    for request in [one, two] {
        assert_status(&save(shopper, request, &spaced).await, StatusCode::NO_CONTENT);
    }
    let sent = of_shopper(&app, &market, one).await;
    let inbound = sent.inbound.unwrap();
    assert_eq!((sent.status, inbound.followed), (ParcelStatus::AwaitingReception, true));
    assert_eq!((inbound.number.as_deref(), inbound.carrier.as_deref()), (Some("AB12345678"), Some("Stub Post")));
    // Only an admin may change it.
    assert_error(save(shopper, one, &link("CD12345678")).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    let seen = of_customer(&app, &market, one).await;
    assert_eq!(
        (seen.tracking_url.as_deref(), seen.inbound),
        (Some("https://parcel.example/track?n=AB12345678"), Some(InboundStatus::Waiting))
    );

    assert_eq!(news(&app, "AB12345678", InboundStatus::Delivered, "forged").await, StatusCode::UNAUTHORIZED);
    assert_eq!(news(&app, "ZZ99999999", InboundStatus::Delivered, KEY).await, StatusCode::OK);
    assert_eq!(news(&app, "AB12345678", InboundStatus::Moving, KEY).await, StatusCode::OK);
    assert_eq!(of_customer(&app, &market, one).await.inbound, Some(InboundStatus::Moving));

    // An admin stops one of them: the other still gets its news.
    assert_status(&delete(&app, &abs_request_tracking(two), admin).await, StatusCode::NO_CONTENT);
    assert!(!of_shopper(&app, &market, two).await.inbound.unwrap().followed);
    for _ in 0..2 {
        assert_eq!(news(&app, "AB12345678", InboundStatus::Delivered, KEY).await, StatusCode::OK);
    }
    // Late, or a mistake: nothing goes back.
    assert_eq!(news(&app, "AB12345678", InboundStatus::Moving, KEY).await, StatusCode::OK);
    // Another link for the same parcel: what we know about it stays.
    let same_parcel = TrackingOverride {
        url: Some("https://parcel.example/again".into()),
        number: inbound.number,
        carrier: inbound.carrier,
    };
    assert_status(&put(&app, &abs_request_tracking(one), admin, &same_parcel).await, StatusCode::NO_CONTENT);
    let arrived = of_admin(&app, &market, one).await;
    let statuses: Vec<_> = arrived.events.iter().map(|event| event.status).collect();
    assert_eq!(statuses, [ParcelStatus::Created, ParcelStatus::AwaitingReception, ParcelStatus::DeliveredToWarehouse]);
    assert_eq!(arrived.inbound.unwrap().status, InboundStatus::Delivered);
    assert_eq!(of_shopper(&app, &market, two).await.status, ParcelStatus::AwaitingReception);

    // The admin corrects a number. The old parcel no longer counts.
    let correction = TrackingOverride {
        url: None,
        number: Some("CD12345678".into()),
        carrier: Some("Stub Post".into()),
    };
    assert_status(&put(&app, &abs_request_tracking(two), admin, &correction).await, StatusCode::NO_CONTENT);
    assert_eq!(news(&app, "AB12345678", InboundStatus::Delivered, KEY).await, StatusCode::OK);
    assert_eq!(of_shopper(&app, &market, two).await.status, ParcelStatus::AwaitingReception);
    let names: Vec<String> = json(post(&app, ABS_TRACKING_CARRIERS, admin, &"CD12345678").await).await;
    assert_eq!(names, ["Stub Express", "Stub Post"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_parcel_is_followed_once_the_provider_is_back() {
    let mut app = TestApp::new().await;
    let market = market(&app).await;
    let shopper = &market.shopper;
    let (one, two) = (ordered(&app, &market).await, ordered(&app, &market).await);
    let without_number = TrackingLink {
        url: "https://shop.example/my-orders/latest".into(),
        number: None,
        carrier: "The store's van".into(),
    };
    assert_status(&put(&app, &abs_order_tracking(shopper.id, one), &shopper.owner, &link("EF12345678")).await, StatusCode::NO_CONTENT);
    assert_status(&put(&app, &abs_order_tracking(shopper.id, two), &shopper.owner, &without_number).await, StatusCode::NO_CONTENT);
    let followed = async |app: &TestApp, request: Uuid| of_shopper(app, &market, request).await.inbound.unwrap().followed;
    assert!(!followed(&app, one).await && !followed(&app, two).await);

    app.services.tracking = tracking();
    update_due(&app.services).await.unwrap();
    assert!(followed(&app, one).await && !followed(&app, two).await);
    assert_eq!(of_customer(&app, &market, two).await.tracking_url, Some(without_number.url));

    // Its webhook was lost. The next day brings the news.
    app.services
        .tracking
        .as_ref()
        .unwrap()
        .read_webhook(
            TrackingProvider::Stub,
            &[(KEY_HEADER, KEY)].into_iter().map(|(name, value)| (name.parse().unwrap(), value.parse().unwrap())).collect(),
            &serde_json::to_vec(&Event {
                id: id_of("EF12345678"),
                status: InboundStatus::Delivered,
            })
            .unwrap(),
            0,
        )
        .unwrap();
    update_due(&app.services).await.unwrap();
    assert_eq!(of_shopper(&app, &market, one).await.status, ParcelStatus::AwaitingReception);
    run(&app, "UPDATE trackers SET checked_at = now() - interval '25 hours'").await;
    update_due(&app.services).await.unwrap();
    assert_eq!(of_shopper(&app, &market, one).await.status, ParcelStatus::DeliveredToWarehouse);

    // Each suggestion calls the provider.
    let suggest = async || post(&app, &abs_shopper_tracking_carriers(shopper.id), &shopper.owner, &"EF12345678").await;
    assert_status(&suggest().await, StatusCode::OK);
    run(&app, "UPDATE rate_limits SET hits = 60 WHERE bucket = 'tracking-carriers'").await;
    assert_error(suggest().await, StatusCode::TOO_MANY_REQUESTS, ErrorCode::TooManyRequests).await;
}
