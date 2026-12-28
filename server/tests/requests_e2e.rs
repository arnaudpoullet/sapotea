mod test_utils;

use axum::http::StatusCode;
use common::dal::{requests, users};
use common::model::enums::RequestStatus::*;
use common::model::enums::{DeliveryMode, SiteKind, TransportMode};
use common::model::error::ErrorCode;
use common::model::pricing::RateCardDetails;
use common::model::request::{Destination, DestinationOption, NewRequest, Position, Request, RequestHistory};
use common::model::settings::Settings;
use common::model::store::Store;
use common::routes::*;
use rust_decimal::dec;
use test_utils::*;
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread")]
async fn a_customer_requests_a_product() {
    let app = TestApp::new().await;
    let Carriers { admin, acme, globex, dakar } = carriers(&app).await;
    let (ada, bob) = (user(&app, "ada@example.com").await, user(&app, "bob@example.com").await);
    let shop = store(&app, &admin).await;
    let wanted = request(shop.id, home(dakar));
    let ask = async |request: &NewRequest| post(&app, ABS_REQUESTS, &ada, request).await;
    let refused = async |request: NewRequest| assert_error(ask(&request).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidValue).await;

    // Nobody delivers there yet.
    refused(wanted.clone()).await;
    serve(&app, &admin, &acme, dakar, DeliveryMode::Home).await;
    assert_error(app.get("/api/destinations", None).await, StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest).await;
    // Without prices from the store's country, the city is not available.
    let destinations = async |origin: &str| json::<Vec<DestinationOption>>(app.get(&abs_destinations(origin), None).await).await;
    let price = async |carrier: Uuid, details: RateCardDetails| assert_status(&post(&app, &abs_admin_rate_cards(carrier), &admin, &details).await, StatusCode::CREATED);
    let over = RateCardDetails {
        valid_until: Some(1),
        ..rate_card(TransportMode::Air, dec!(10))
    };
    price(acme.id, over).await;
    assert_eq!(destinations("FR").await, []);
    refused(wanted.clone()).await;
    price(acme.id, rate_card(TransportMode::Air, dec!(10))).await;
    let kiosk = pickup_point(&app, &admin, &globex, dakar).await;
    // Its carrier is not active yet.
    refused(request(shop.id, Destination::PickupPoint(kiosk))).await;
    serve(&app, &admin, &globex, dakar, DeliveryMode::PickupPoint).await;
    // Its city is served, but not by a carrier with prices.
    refused(request(shop.id, Destination::PickupPoint(kiosk))).await;
    price(globex.id, rate_card(TransportMode::Sea, dec!(2))).await;
    let suggestion = post(&app, &abs_sites(globex.id), &globex.owner, &site(SiteKind::PickupPoint, "Pending", dakar)).await;
    let pending: Uuid = serde_json::from_str(&text(suggestion).await).unwrap();
    let [option] = &destinations("FR").await[..] else { panic!("one city") };
    assert!(option.city.id == dakar && option.home);
    assert_eq!(destinations("ES").await, []);
    assert_status(&app.get(&abs_destinations("%00"), None).await, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(option.pickup_points.iter().map(|point| point.id).collect::<Vec<_>>(), [kiosk]);

    let elsewhere = NewRequest {
        url: "https://shop.example.evil.example/shoes".into(),
        ..wanted.clone()
    };
    assert_error(ask(&elsewhere).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidUrl).await;
    for invalid in [
        NewRequest { quantity: 0, ..wanted.clone() },
        NewRequest {
            product: " ".into(),
            ..wanted.clone()
        },
        NewRequest {
            store_id: Uuid::new_v4(),
            ..wanted.clone()
        },
        request(shop.id, home(Uuid::new_v4())),
        request(shop.id, Destination::PickupPoint(pending)),
        request(shop.id, Destination::PickupPoint(Uuid::new_v4())),
    ] {
        refused(invalid).await;
    }
    assert_status(&put(&app, ABS_ADMIN_STORES, &admin, &Store { active: false, ..shop.clone() }).await, StatusCode::NO_CONTENT);
    refused(wanted.clone()).await;
    assert_status(&put(&app, ABS_ADMIN_STORES, &admin, &shop).await, StatusCode::NO_CONTENT);
    assert_status(&put(&app, ABS_ADMIN_STORES, &ada, &shop).await, StatusCode::FORBIDDEN);
    sqlx::query("UPDATE users SET phone = NULL WHERE email = 'bob@example.com'").execute(&app.services.pool).await.unwrap();
    assert_error(post(&app, ABS_REQUESTS, &bob, &wanted).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::PhoneRequired).await;

    let response = ask(&wanted).await;
    assert_status(&response, StatusCode::CREATED);
    let id: Uuid = serde_json::from_str(&text(response).await).unwrap();
    let history = async |id: Uuid| json::<RequestHistory>(app.get(&abs_request(id), Some(&ada)).await).await;
    let created = history(id).await.request;
    assert_eq!((created.status, &created.details, created.store.as_str(), created.city.as_str()), (Open, &wanted, "Shop", "Dakar"));
    assert!(created.reference.starts_with("FRSN-") && created.reference.len() == 11, "{}", created.reference);
    assert_eq!(created.open_until - created.created_at, 7 * 24 * 60 * 60);
    assert_status(&app.get(&abs_request(id), Some(&bob)).await, StatusCode::NOT_FOUND);
    assert_status(&post(&app, &abs_request_cancellation(id), &bob, &()).await, StatusCode::NOT_FOUND);

    let resubmit = async |id: Uuid| post(&app, &abs_request_resubmission(id), &ada, &()).await;
    assert_error(resubmit(id).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_status(&post(&app, &abs_request_cancellation(id), &ada, &()).await, StatusCode::NO_CONTENT);
    assert_error(post(&app, &abs_request_cancellation(id), &ada, &()).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_eq!(history(id).await.events.iter().map(|event| event.status).collect::<Vec<_>>(), [Open, Cancelled]);

    // One click asks again, however often it is clicked.
    let collected = request(shop.id, Destination::PickupPoint(kiosk));
    let id: Uuid = serde_json::from_str(&text(ask(&collected).await).await).unwrap();
    sqlx::query("UPDATE requests SET status = 'expired' WHERE id = $1").bind(id).execute(&app.services.pool).await.unwrap();
    // The code alone tells requests apart, whatever their route.
    let same_code = sqlx::query("UPDATE requests SET reference = replace($2, 'FRSN-', 'ESSN-') WHERE id = $1")
        .bind(id)
        .bind(&created.reference);
    assert!(same_code.execute(&app.services.pool).await.is_err());
    let (first, second) = tokio::join!(resubmit(id), resubmit(id));
    let mut answers = Vec::new();
    for response in [first, second, resubmit(id).await] {
        assert_status(&response, StatusCode::CREATED);
        answers.push(serde_json::from_str::<Uuid>(&text(response).await).unwrap());
    }
    assert!(answers.iter().all(|answer| *answer == answers[0]), "{answers:?}");
    let list: Vec<Request> = json(app.get(ABS_REQUESTS, Some(&ada)).await).await;
    let [again, expired, cancelled] = &list[..] else { panic!("three requests") };
    assert_eq!([again.status, expired.status, cancelled.status], [Open, Expired, Cancelled]);
    assert_eq!((&again.details, again.pickup_point.as_deref()), (&collected, Some("Kiosk")));
    assert_ne!(again.reference, expired.reference);
    let Destination::Home(address) = &cancelled.details.destination else { panic!("home delivery") };
    assert_eq!(
        address.position,
        Some(Position {
            latitude_e6: 14_716_677,
            longitude_e6: -17_467_686
        })
    );

    // One is open. The limit holds even when several come at once.
    let mut settings: Settings = json(app.get(ABS_ADMIN_SETTINGS, Some(&admin)).await).await;
    assert_eq!(settings.max_open_requests, 5);
    settings.max_open_requests = 3;
    assert_status(&put(&app, ABS_ADMIN_SETTINGS, &admin, &settings).await, StatusCode::NO_CONTENT);
    let (a, b, c, d) = tokio::join!(ask(&wanted), ask(&wanted), ask(&wanted), ask(&wanted));
    let (opened, too_many): (Vec<_>, Vec<_>) = [a, b, c, d].into_iter().partition(|response| response.status() == StatusCode::CREATED);
    assert_eq!((opened.len(), too_many.len()), (2, 2));
    for response in too_many {
        assert_error(response, StatusCode::CONFLICT, ErrorCode::TooManyOpenRequests).await;
    }
    assert_status(&post(&app, &abs_request_cancellation(again.id), &ada, &()).await, StatusCode::NO_CONTENT);
    assert_status(&ask(&wanted).await, StatusCode::CREATED);
    // Nobody else can count this customer's requests before the first one is done.
    let mut opening = app.services.pool.begin().await.unwrap();
    let customer = users::find_by_email(&app.services.pool, "ada@example.com").await.unwrap().unwrap().id;
    assert!(!requests::has_room(&mut opening, customer).await.unwrap());
    let other = sqlx::query("SELECT id FROM users WHERE id = $1 FOR NO KEY UPDATE NOWAIT").bind(customer);
    assert!(other.execute(&app.services.pool).await.is_err());
}
