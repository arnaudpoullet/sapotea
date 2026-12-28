mod test_utils;

use axum::http::StatusCode;
use common::model::enums::{InboundStatus, Locale, ParcelStatus, PaymentStatus, PayoutKind, PayoutStatus, RequestStatus, TrackingProvider};
use common::model::error::ErrorCode;
use common::model::order::Order;
use common::model::payment::{PaymentStarted, Payout, StartPayment};
use common::model::request::{AdminRequestDetail, RequestHistory};
use common::model::testing::{TestPayment, Testing};
use common::model::tracking::TrackingLink;
use common::routes::*;
use rust_decimal::{Decimal, dec};
use server::tracking::stub::Stub;
use server::tracking::{Provider, Tracking};
use std::sync::Arc;
use test_utils::*;
use uuid::Uuid;

async fn begin(app: &TestApp, customer: &str, request: Uuid, option_id: Uuid) -> PaymentStarted {
    json(post(app, &abs_request_payments(request), customer, &StartPayment { option_id, locale: Locale::En }).await).await
}

#[tokio::test(flavor = "multi_thread")]
async fn an_admin_pretends_only_in_a_test_environment() {
    let mut app = TestApp::new().await;
    let market = market(&app).await;
    let Market { admin, customer, shopper, .. } = &market;
    let id = ask(&app, &market).await;
    offer(&app, &market, shopper, id).await;
    let option = received(&app, &market, id).await[0].options[0].id;
    let payment = begin(&app, customer, id, option).await;
    let (bought, real) = (ordered(&app, &market).await, ordered(&app, &market).await);

    let tools = async |app: &TestApp| json::<Testing>(app.get(ABS_TESTING, Some(admin)).await).await;
    let pay = async |app: &TestApp, cookie: &str, amount: Decimal| post(app, &abs_test_payment(payment.payment_id), cookie, &TestPayment { amount }).await;
    let proposed = async |app: &TestApp| {
        let orders: Vec<Order> = json(app.get(&abs_orders(shopper.id), Some(&shopper.owner)).await).await;
        let order = orders.into_iter().find(|order| order.request_id == bought).unwrap();
        (order.test_number, order.reference.replace("FRSN-", "TEST"))
    };
    let news = async |app: &TestApp, request: Uuid, status: InboundStatus| post(app, &abs_test_tracking(request), admin, &status).await;

    // In production, even with the fake provider. The real one is chosen, but does not answer.
    app.services.tracking = Tracking::new(vec![Provider::Stub(Stub::default())], TrackingProvider::Trackingmore, true).map(Arc::new);
    assert_eq!(tools(&app).await, Testing::default());
    assert_eq!(proposed(&app).await.0, None);
    assert_error(pay(&app, admin, payment.total).await, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    assert_error(news(&app, bought, InboundStatus::Delivered).await, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;

    app.services.is_test = true;
    assert_eq!(tools(&app).await, Testing { payments: true, tracking: true });
    assert_status(&pay(&app, customer, payment.total).await, StatusCode::FORBIDDEN);

    // The wrong amount goes back, then the right one of a new payment accepts the offer.
    assert_error(pay(&app, admin, dec!(-1)).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidValue).await;
    assert_status(&pay(&app, admin, payment.total - dec!(1000)).await, StatusCode::NO_CONTENT);
    let history = async || json::<RequestHistory>(app.get(&abs_request(id), Some(customer)).await).await;
    let refunded = history().await;
    assert_eq!((refunded.request.status, refunded.payment.unwrap().status), (RequestStatus::Open, PaymentStatus::Refunded));
    let due: Vec<Payout> = json(app.get(&abs_payouts(PayoutStatus::Due), Some(admin)).await).await;
    assert!(due.iter().any(|payout| payout.request_id == id && payout.kind == PayoutKind::Refund));
    let again = begin(&app, customer, id, option).await;
    let paid = post(&app, &abs_test_payment(again.payment_id), admin, &TestPayment { amount: again.total }).await;
    assert_status(&paid, StatusCode::NO_CONTENT);
    assert_eq!(history().await.request.status, RequestStatus::Paid);

    // Nobody follows it yet.
    assert_error(news(&app, bought, InboundStatus::Moving).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    // The number decides who follows a parcel: the fake provider, or the real one.
    let (test_number, expected) = proposed(&app).await;
    assert_eq!(test_number.as_ref(), Some(&expected));
    for (request, number) in [(bought, expected.as_str()), (real, "AB12345678")] {
        let link = TrackingLink {
            url: "https://parcel.example/track".into(),
            number: Some(number.into()),
            carrier: "Stub Post".into(),
        };
        assert_status(&put(&app, &abs_order_tracking(shopper.id, request), &shopper.owner, &link).await, StatusCode::NO_CONTENT);
    }
    let parcel_of = async |request: Uuid| {
        let detail: AdminRequestDetail = json(app.get(&abs_admin_request(request), Some(admin)).await).await;
        detail.order.unwrap().parcel.unwrap()
    };
    assert_eq!((parcel_of(bought).await.is_pretend, parcel_of(real).await.is_pretend), (true, false));
    assert_error(news(&app, real, InboundStatus::Moving).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    let parcel = async || {
        let parcel = parcel_of(bought).await;
        (parcel.status, parcel.inbound.unwrap().status)
    };
    for (status, expected) in [
        (InboundStatus::Problem, ParcelStatus::AwaitingReception),
        (InboundStatus::Moving, ParcelStatus::AwaitingReception),
        (InboundStatus::Delivered, ParcelStatus::DeliveredToWarehouse),
    ] {
        assert_status(&news(&app, bought, status).await, StatusCode::NO_CONTENT);
        assert_eq!(parcel().await, (expected, status));
    }
}
