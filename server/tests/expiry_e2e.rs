mod test_utils;

use axum::http::StatusCode;
use common::model::enums::{OfferStatus, RequestStatus};
use common::model::error::ErrorCode;
use common::model::offer::{AcceptOffer, OwnOffer, ReceivedOffer};
use common::model::request::{AdminRequest, AdminRequestDetail, RequestHistory};
use common::routes::*;
use server::handlers::requests::expire_due;
use test_utils::*;
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread")]
async fn a_request_expires_only_after_its_last_offer() {
    let app = TestApp::new().await;
    let market = market(&app).await;
    let Market { admin, customer, shopper, offer, .. } = &market;
    let (answered, unanswered) = (ask(&app, &market).await, ask(&app, &market).await);
    let status = async |id: Uuid| json::<RequestHistory>(app.get(&abs_request(id), Some(customer)).await).await.request.status;
    let set = async |sql: &'static str| sqlx::query(sql).execute(&app.services.pool).await.unwrap();
    assert_status(&post(&app, &abs_shopper_offers(shopper.id, answered), &shopper.owner, offer).await, StatusCode::CREATED);
    expire_due(&app.services).await.unwrap();
    assert_eq!((status(answered).await, status(unanswered).await), (RequestStatus::Open, RequestStatus::Open));

    // The 7 days are over. The offer keeps its 24 hours.
    set("UPDATE requests SET open_until = now()").await;
    let late = approve_shopper(&app, admin, "late@example.com").await;
    assert_error(post(&app, &abs_shopper_offers(late.id, answered), &late.owner, offer).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    let emails = app.email_count().await;
    let (first, second) = tokio::join!(expire_due(&app.services), expire_due(&app.services));
    first.and(second).unwrap();
    assert_eq!((status(answered).await, status(unanswered).await), (RequestStatus::Open, RequestStatus::Expired));
    assert_eq!(app.email_count().await, emails + 1);
    assert!(app.next_email().await.subject.contains("expiré"));

    // An old offer cannot be accepted, even before the task runs.
    let offers = async || json::<Vec<ReceivedOffer>>(app.get(&abs_request_offers(answered), Some(customer)).await).await;
    let option_id = offers().await[0].options[0].id;
    set("UPDATE offers SET expires_at = now()").await;
    assert_eq!(offers().await, []);
    assert_error(
        post(&app, &abs_request_acceptance(answered), customer, &AcceptOffer { option_id }).await,
        StatusCode::CONFLICT,
        ErrorCode::Outdated,
    )
    .await;
    for _ in 0..2 {
        expire_due(&app.services).await.unwrap();
    }
    assert_eq!(status(answered).await, RequestStatus::Expired);
    let own: Vec<OwnOffer> = json(app.get(&abs_own_offers(shopper.id), Some(&shopper.owner)).await).await;
    assert_eq!(own[0].status, OfferStatus::Expired);
    let events = json::<RequestHistory>(app.get(&abs_request(answered), Some(customer)).await).await.events;
    assert_eq!(events.iter().map(|event| event.status).collect::<Vec<_>>(), [RequestStatus::Open, RequestStatus::Expired]);

    // Admins see what has waited longest first.
    let open = ask(&app, &market).await;
    let list = async |status: Option<RequestStatus>| json::<Vec<AdminRequest>>(app.get(&abs_admin_requests(status, 0), Some(admin)).await).await;
    assert_eq!(list(None).await.iter().map(|request| request.id).collect::<Vec<_>>(), [unanswered, answered, open]);
    assert_eq!(list(Some(RequestStatus::Open)).await.iter().map(|request| request.id).collect::<Vec<_>>(), [open]);
    let detail: AdminRequestDetail = json(app.get(&abs_admin_request(answered), Some(admin)).await).await;
    assert_eq!((detail.customer.as_str(), detail.events.len(), detail.offers.len()), ("Ada Lovelace", 2, 1));
    assert_eq!((detail.offers[0].price, detail.offers[0].options.len()), (offer.price, 3));
    assert_status(&app.get(ABS_ADMIN_REQUESTS, Some(customer)).await, StatusCode::FORBIDDEN);
    assert_status(&post(&app, ABS_EXPIRE_REQUESTS, admin, &()).await, StatusCode::UNAUTHORIZED);
}
