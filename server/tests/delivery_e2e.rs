mod test_utils;

use axum::http::StatusCode;
use axum::response::Response;
use common::model::access::SiteScope;
use common::model::enums::{AttemptReason, LedgerAccount, OrganisationRole, PayoutKind, PayoutStatus, ProblemKind, ProblemOutcome, RequestStatus, ShippingStatus};
use common::model::error::ErrorCode;
use common::model::order::Order;
use common::model::parcel::NewProblem;
use common::model::payment::{Payout, Recovery};
use common::model::phone::Phone;
use common::model::request::{AdminRequest, Destination, RequestFlag};
use common::model::shipping::{Delivery, DeliveryCode, DeliveryProblem, FailedDelivery, Hold, Override, Retry};
use common::routes::*;
use rust_decimal::dec;
use test_utils::*;
use uuid::Uuid;

async fn deliver(app: &TestApp, carrier: &Carrier, shipping: Uuid, cookie: &str, code: &str) -> Response {
    post(app, &abs_shipping_delivery(carrier.id, shipping), cookie, &DeliveryCode { code: code.into() }).await
}

async fn blocked(app: &TestApp, admin: &str) -> Vec<Uuid> {
    let list: Vec<AdminRequest> = json(app.get(&abs_admin_requests(None, Some(RequestFlag::DeliveryBlocked), 0), Some(admin)).await).await;
    list.into_iter().map(|request| request.id).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pickup_point_hands_a_parcel_over() {
    let app = TestApp::new().await;
    let mut market = market(&app).await;
    let kiosk = pickup_point(&app, &market.admin, &market.acme, market.dakar).await;
    let elsewhere = pickup_point(&app, &market.admin, &market.acme, market.dakar).await;
    serve(&app, &market.admin, &market.acme, market.dakar, common::model::enums::DeliveryMode::PickupPoint).await;
    market.request.destination = Destination::PickupPoint(kiosk);
    let Market { admin, acme, .. } = &market;
    let depot = warehouse(&app, &market, "Depot").await;
    let staff = member(&app, acme, "kiosk@example.com", OrganisationRole::PickupPoint, SiteScope::Only(vec![kiosk])).await;
    let others = member(&app, acme, "other@example.com", OrganisationRole::PickupPoint, SiteScope::Only(vec![elsewhere])).await;
    let requests = [checked(&app, &market, depot).await, checked(&app, &market, depot).await];
    let [first, second] = requests;
    let [shipping, next] = fly(&app, &market, &requests).await[..] else { unreachable!() };

    // The code exists for the customer once the parcel waits for them.
    let ready = async |id: Uuid, cookie: &str| post(&app, &abs_shipping_ready(acme.id, id), cookie, &()).await;
    assert_error(ready(shipping, &staff).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    for id in [shipping, next] {
        assert_status(&post(&app, &abs_shipping_transfer(acme.id, id), &acme.owner, &()).await, StatusCode::NO_CONTENT);
    }
    assert_eq!(code(&app, &market, first).await, None);
    assert_status(&ready(shipping, &others).await, StatusCode::NOT_FOUND);
    clear_emails(&app).await;
    for id in [shipping, next] {
        assert_status(&ready(id, &staff).await, StatusCode::NO_CONTENT);
    }
    let right = code(&app, &market, first).await.unwrap();
    let other = code(&app, &market, second).await.unwrap();
    assert_eq!(right.len(), 4);
    let told = [app.next_email().await.body, app.next_email().await.body];
    assert!(told.iter().any(|body| body.contains(&right) && body.contains("Kiosk")), "{told:?}");

    // The staff see who comes, and nothing else about them.
    assert_eq!(json::<Vec<Delivery>>(app.get(&abs_pickups(acme.id), Some(&others)).await).await, []);
    let page = text(app.get(&abs_pickups(acme.id), Some(&staff)).await).await;
    assert!(page.contains("Ada Lovelace") && !page.contains("22177") && !page.contains(&format!("\"{right}\"")), "{page}");
    assert_status(&app.get(&abs_shippings(acme.id), Some(&staff)).await, StatusCode::FORBIDDEN);

    // Three tries in all, even at the same time.
    let wrong = another(&right);
    assert_status(&deliver(&app, acme, shipping, &others, &right).await, StatusCode::NOT_FOUND);
    let tries = tokio::join!(
        deliver(&app, acme, shipping, &staff, &wrong),
        deliver(&app, acme, shipping, &staff, &wrong),
        deliver(&app, acme, shipping, &staff, &wrong),
        deliver(&app, acme, shipping, &staff, &wrong),
    );
    assert!([tries.0, tries.1, tries.2, tries.3].iter().all(|answer| answer.status() == StatusCode::CONFLICT));
    let saved: i64 = sqlx::query_scalar("SELECT count(*) FROM code_attempts").fetch_one(&app.services.pool).await.unwrap();
    assert_eq!(saved, 3);
    assert_error(deliver(&app, acme, shipping, &staff, &right).await, StatusCode::CONFLICT, ErrorCode::CodeLocked).await;
    assert_eq!(blocked(&app, admin).await, [first]);

    // An admin sends another code. The old one is worth nothing.
    clear_emails(&app).await;
    assert_status(&post(&app, &abs_request_code(first), admin, &()).await, StatusCode::NO_CONTENT);
    let renewed = code(&app, &market, first).await.unwrap();
    assert!(app.next_email().await.body.contains(&renewed));
    if renewed != right {
        assert_error(deliver(&app, acme, shipping, &staff, &right).await, StatusCode::CONFLICT, ErrorCode::WrongCode).await;
    }
    assert_status(&deliver(&app, acme, shipping, &staff, &renewed).await, StatusCode::NO_CONTENT);
    assert_eq!(status(&app, &market, first).await, RequestStatus::Closed);
    assert_eq!(code(&app, &market, first).await, None);
    assert_error(deliver(&app, acme, shipping, &staff, &renewed).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;

    // The staff report a damaged parcel of their own pickup point, which stops it until an admin decides.
    let report = async |cookie: &str, kind: ProblemKind| {
        let problem = DeliveryProblem {
            kind,
            note: "The box is open.".into(),
        };
        post(&app, &abs_shipping_problem(acme.id, next), cookie, &problem).await
    };
    assert_status(&report(&others, ProblemKind::Damaged).await, StatusCode::NOT_FOUND);
    assert_status(&report(&staff, ProblemKind::WrongItem).await, StatusCode::UNPROCESSABLE_ENTITY);
    assert_status(&report(&staff, ProblemKind::Damaged).await, StatusCode::NO_CONTENT);
    assert_error(deliver(&app, acme, next, &staff, &other).await, StatusCode::CONFLICT, ErrorCode::ParcelHeld).await;
    assert_status(&post(&app, &abs_request_problem_end(second), admin, &()).await, StatusCode::NO_CONTENT);

    // Or says that it was delivered, and why.
    let overridden = Override {
        reason: "The customer lost their phone.".into(),
    };
    assert_status(
        &post(&app, &abs_request_delivery(second), admin, &Override { reason: " ".into() }).await,
        StatusCode::UNPROCESSABLE_ENTITY,
    );
    assert_status(&post(&app, &abs_request_delivery(second), admin, &overridden).await, StatusCode::NO_CONTENT);
    assert_eq!(status(&app, &market, second).await, RequestStatus::Closed);
    let audit = text(app.get(&abs_audit(0, None), Some(admin)).await).await;
    for private in [&right, &renewed, &other] {
        assert!(!audit.contains(&format!("\"{private}\"")), "{audit}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_courier_delivers_at_home() {
    let app = TestApp::new().await;
    let market = market(&app).await;
    let Market { admin, acme, .. } = &market;
    let depot = warehouse(&app, &market, "Depot").await;
    let courier = member(&app, acme, "courier@example.com", OrganisationRole::Courier, SiteScope::All).await;
    let rival = member(&app, acme, "rival@example.com", OrganisationRole::Courier, SiteScope::All).await;
    let support = member(&app, acme, "support@example.com", OrganisationRole::Support, SiteScope::All).await;
    let request = checked(&app, &market, depot).await;
    let shipping = fly(&app, &market, &[request]).await[0];
    let assign = async |email: &str| {
        let courier_id = user_id(&app, email).await;
        put(&app, &abs_shipping_courier(acme.id, shipping), &acme.owner, &common::model::shipping::Assignment { courier_id }).await
    };
    assert_status(&assign("support@example.com").await, StatusCode::UNPROCESSABLE_ENTITY);
    clear_emails(&app).await;
    leave_with(&app, acme, shipping, user_id(&app, "courier@example.com").await, &courier).await;
    let right = code(&app, &market, request).await.unwrap();
    assert!(app.next_email().await.body.contains(&right));

    // Only the courier in charge has the address.
    let [own] = &json::<Vec<Delivery>>(app.get(&abs_deliveries(acme.id), Some(&courier)).await).await[..] else {
        panic!("one delivery")
    };
    assert_eq!(own.phone, Phone::parse("+221771234567"));
    assert_eq!(json::<Vec<Delivery>>(app.get(&abs_deliveries(acme.id), Some(&rival)).await).await, []);
    assert_status(&app.get(&abs_shippings(acme.id), Some(&support)).await, StatusCode::FORBIDDEN);
    assert_status(&deliver(&app, acme, shipping, &rival, &right).await, StatusCode::NOT_FOUND);

    // Nobody home, twice: an admin decides.
    let fail = async || {
        let failure = FailedDelivery {
            reason: AttemptReason::Absent,
            note: String::new(),
        };
        post(&app, &abs_shipping_failure(acme.id, shipping), &courier, &failure).await
    };
    for _ in 0..2 {
        assert_status(&fail().await, StatusCode::NO_CONTENT);
    }
    assert_eq!(sent_emails(&app).await.len(), 2);
    assert_error(fail().await, StatusCode::CONFLICT, ErrorCode::ParcelHeld).await;
    assert_error(deliver(&app, acme, shipping, &courier, &right).await, StatusCode::CONFLICT, ErrorCode::ParcelHeld).await;
    let held: Vec<Delivery> = json(app.get(&abs_shippings(acme.id), Some(&acme.owner)).await).await;
    assert_eq!((held[0].hold, held[0].failed_attempts), (Some(Hold::Attempts), 2));
    assert_eq!(blocked(&app, admin).await, [request]);

    // With a better address, but not in another city.
    let Destination::Home(mut address) = home(market.dakar) else { unreachable!() };
    address.landmarks = "Opposite the pharmacy".into();
    let mut away = address.clone();
    away.city_id = Uuid::new_v4();
    let retry = async |address| post(&app, &abs_request_retry(request), admin, &Retry { address: Some(address) }).await;
    assert_status(&retry(away).await, StatusCode::UNPROCESSABLE_ENTITY);
    assert_status(&retry(address).await, StatusCode::NO_CONTENT);
    // Another courier takes over.
    assert_status(&assign("rival@example.com").await, StatusCode::NO_CONTENT);
    assert_status(&deliver(&app, acme, shipping, &courier, &right).await, StatusCode::NOT_FOUND);
    let lost = DeliveryProblem {
        kind: ProblemKind::Lost,
        note: "It fell off the scooter.".into(),
    };
    let report = async |cookie: &str| post(&app, &abs_shipping_problem(acme.id, shipping), cookie, &lost).await;
    assert_status(&report(&courier).await, StatusCode::NOT_FOUND);
    assert_status(&report(&support).await, StatusCode::NOT_FOUND);
    assert_status(&report(&rival).await, StatusCode::NO_CONTENT);
    assert_error(deliver(&app, acme, shipping, &rival, &right).await, StatusCode::CONFLICT, ErrorCode::ParcelHeld).await;
    assert_status(&post(&app, &abs_request_problem_end(request), admin, &()).await, StatusCode::NO_CONTENT);
    let page = text(app.get(&abs_deliveries(acme.id), Some(&rival)).await).await;
    assert!(page.contains("Opposite the pharmacy"), "{page}");
    assert_status(&deliver(&app, acme, shipping, &rival, &right).await, StatusCode::NO_CONTENT);
    assert_eq!(status(&app, &market, request).await, RequestStatus::Closed);
    assert_error(report(&rival).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_eq!(json::<Vec<Delivery>>(app.get(&abs_deliveries(acme.id), Some(&rival)).await).await, []);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_admin_resolves_a_problem() {
    let app = TestApp::new().await;
    let market = market(&app).await;
    let Market { admin, acme, shopper, .. } = &market;
    let depot = warehouse(&app, &market, "Depot").await;
    let courier = member(&app, acme, "courier@example.com", OrganisationRole::Courier, SiteScope::All).await;
    let [lost, damaged] = [checked(&app, &market, depot).await, checked(&app, &market, depot).await];
    let refund = async |request: Uuid| post(&app, &abs_request_loss_refund(request), admin, &()).await;
    let end = async |request: Uuid| post(&app, &abs_request_problem_end(request), admin, &()).await;
    assert_error(refund(lost).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    // Before the check, it is the shopper's to solve.
    let unchecked = ordered(&app, &market).await;
    let shippings = fly(&app, &market, &[lost, damaged]).await;
    let courier_id = user_id(&app, "courier@example.com").await;
    leave_with(&app, acme, shippings[1], courier_id, &courier).await;
    for (request, kind) in [(lost, ProblemKind::Lost), (damaged, ProblemKind::Damaged), (unchecked, ProblemKind::Lost)] {
        let problem = NewProblem {
            kind,
            note: "See the photos.".into(),
            site_id: None,
        };
        assert_status(
            &post(&app, &abs_parcel_problem(acme.id, item(&app, request).await), &acme.owner, &problem).await,
            StatusCode::NO_CONTENT,
        );
    }
    assert_error(refund(unchecked).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_error(end(unchecked).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;

    // Delivered anyway.
    let right = code(&app, &market, damaged).await.unwrap();
    assert_error(deliver(&app, acme, shippings[1], &courier, &right).await, StatusCode::CONFLICT, ErrorCode::ParcelHeld).await;
    assert_status(&end(damaged).await, StatusCode::NO_CONTENT);
    assert_status(&deliver(&app, acme, shippings[1], &courier, &right).await, StatusCode::NO_CONTENT);

    let outcome = async |request: Uuid| {
        let query = sqlx::query_scalar::<_, Option<ProblemOutcome>>("SELECT outcome FROM problems WHERE item_id = $1");
        query.bind(item(&app, request).await).fetch_one(&app.services.pool).await.unwrap()
    };
    assert_eq!(outcome(damaged).await, Some(ProblemOutcome::DeliveredAnyway));

    // Or refunded: the shopper keeps their money, and the carrier earns nothing.
    assert_status(&refund(lost).await, StatusCode::NO_CONTENT);
    assert_error(refund(lost).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_eq!(status(&app, &market, lost).await, RequestStatus::Refunded);
    assert_eq!(outcome(lost).await, Some(ProblemOutcome::Refunded));
    assert_eq!(balance(&app, lost, LedgerAccount::Carrier).await, dec!(0));
    assert_eq!(balance(&app, lost, LedgerAccount::Shopper).await, dec!(-73.60));
    assert_eq!(balance(&app, lost, LedgerAccount::Customer).await, dec!(-100));
    let due: Vec<Payout> = json(app.get(&abs_payouts(PayoutStatus::Due), Some(admin)).await).await;
    let refunds: Vec<_> = due
        .iter()
        .filter(|payout| payout.request_id == lost && payout.kind == PayoutKind::Refund)
        .map(|payout| payout.amount)
        .collect();
    assert_eq!(refunds, [dec!(65596)]);
    let orders: Vec<Order> = json(app.get(&abs_orders(shopper.id), Some(&shopper.owner)).await).await;
    let order = orders.into_iter().find(|order| order.request_id == lost).unwrap();
    assert_eq!((order.status, order.balance.unwrap().status), (RequestStatus::Closed, PayoutStatus::Due));
    assert_eq!(json::<Vec<Recovery>>(app.get(ABS_ADMIN_RECOVERIES, Some(admin)).await).await, []);
    assert!(json::<Vec<Delivery>>(app.get(&abs_shippings(acme.id), Some(&acme.owner)).await).await.is_empty());
    assert_eq!(history(&app, &market, damaged).await.parcel.unwrap().shipping.unwrap().status, ShippingStatus::Delivered);
}
