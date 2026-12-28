mod test_utils;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::model::audit::{AuditAction, AuditEntry};
use common::model::enums::{Locale, OfferStatus, PaymentProvider, PaymentStatus, PayoutKind, PayoutStatus, RequestStatus};
use common::model::error::ErrorCode;
use common::model::offer::OwnOffer;
use common::model::payment::{AdminPayment, Checkout, PaymentStarted, Payout, Receipt};
use common::model::request::{OpenRequest, RequestHistory};
use common::model::shopper::Suspension;
use common::routes::*;
use rust_decimal::{Decimal, dec};
use server::handlers::requests::expire_due;
use server::payments::Payments;
use server::payments::stub::{Event, SIGNATURE, Stub, sign};
use std::sync::Arc;
use test_utils::*;
use uuid::Uuid;

const HOUR: i64 = 3600;

async fn begin(app: &TestApp, market: &Market, request: Uuid, option: Uuid) -> PaymentStarted {
    json(start(app, market, request, option).await).await
}

async fn own_payment(app: &TestApp, market: &Market, request: Uuid) -> Option<PaymentStatus> {
    let history: RequestHistory = json(app.get(&abs_request(request), Some(&market.customer)).await).await;
    history.payment.map(|payment| payment.status)
}

async fn own_offers(app: &TestApp, shopper: &Buyer) -> Vec<OfferStatus> {
    let own: Vec<OwnOffer> = json(app.get(&abs_own_offers(shopper.id), Some(&shopper.owner)).await).await;
    own.into_iter().map(|offer| offer.status).collect()
}

async fn payouts(app: &TestApp, market: &Market, status: PayoutStatus) -> Vec<Payout> {
    json(app.get(&abs_payouts(status), Some(&market.admin)).await).await
}

async fn receive(app: &TestApp, market: &Market, payment: Uuid, receipt: &Receipt) -> axum::response::Response {
    post(app, &abs_payment_receipt(payment), &market.admin, receipt).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_customer_pays_the_offer_they_choose() {
    let mut app = TestApp::new().await;
    let market = market(&app).await;
    let Market { admin, shopper, .. } = &market;
    let rival = approve_shopper(&app, admin, "rival@example.com").await;
    let id = ask(&app, &market).await;
    let offer_id = offer(&app, &market, shopper, id).await;
    let options = received(&app, &market, id).await.remove(0).options;
    let (first, second) = (options[0].id, options[1].id);

    // Asking again changes nothing. Another option replaces the first, and the request stays open.
    let started = begin(&app, &market, id, first).await;
    assert_eq!((begin(&app, &market, id, first).await, &started.total), (started.clone(), &options[0].total));
    let Checkout::Transfer(accounts) = &started.checkout else { panic!("a transfer") };
    assert_eq!(accounts[0].name, "Wave");
    let chosen = begin(&app, &market, id, second).await;
    assert_ne!(chosen.payment_id, started.payment_id);
    assert_eq!((status(&app, &market, id).await, own_offers(&app, shopper).await), (RequestStatus::Open, vec![OfferStatus::Live]));

    // Only the customer says that they paid.
    let path = abs_payment_declaration(id, chosen.payment_id);
    let declaration = common::model::payment::Declaration {
        payer_phone: common::model::phone::Phone::parse("+221785556677").unwrap(),
    };
    assert_status(&post(&app, &path, &rival.owner, &declaration).await, StatusCode::NOT_FOUND);
    for _ in 0..2 {
        assert_status(&declare(&app, &market, id, chosen.payment_id).await, StatusCode::NO_CONTENT);
    }

    // The offer then waits for the admin, even once every time is over. Nobody else wastes theirs.
    run(&app, "UPDATE requests SET open_until = now()").await;
    run(&app, "UPDATE offers SET expires_at = now()").await;
    expire_due(&app.services).await.unwrap();
    assert_eq!((status(&app, &market, id).await, own_offers(&app, shopper).await), (RequestStatus::Open, vec![OfferStatus::Reserved]));
    assert_eq!(own_payment(&app, &market, id).await, Some(PaymentStatus::Declared));
    assert_eq!(received(&app, &market, id).await[0].accepted_option_id, Some(second));
    run(&app, "UPDATE requests SET open_until = now() + interval '1 day'").await;
    let open: Vec<OpenRequest> = json(app.get(&abs_shopper_requests(rival.id, None, None), Some(&rival.owner)).await).await;
    assert_eq!(open, []);
    for refused in [
        start(&app, &market, id, first).await,
        delete(&app, &abs_shopper_offer(shopper.id, offer_id), &shopper.owner).await,
        post(&app, &abs_shopper_offers(rival.id, id), &rival.owner, &market.offer).await,
    ] {
        assert_error(refused, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    }

    // Without a number to pay to, nobody can pay.
    app.services.payments = None;
    assert_error(start(&app, &market, id, first).await, StatusCode::SERVICE_UNAVAILABLE, ErrorCode::PaymentUnavailable).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn money_accepts_the_offer_or_comes_back() {
    let app = TestApp::new().await;
    let market = market(&app).await;
    let Market { admin, customer, shopper, .. } = &market;
    let rival = approve_shopper(&app, admin, "rival@example.com").await;
    let asked = async || {
        let id = ask(&app, &market).await;
        offer(&app, &market, shopper, id).await;
        (id, received(&app, &market, id).await[0].options[0].id)
    };

    // An admin finds in the evening what was paid in the morning, when the offer was valid.
    let (id, option) = asked().await;
    offer(&app, &market, &rival, id).await;
    let payment = begin(&app, &market, id, option).await;
    assert_status(&declare(&app, &market, id, payment.payment_id).await, StatusCode::NO_CONTENT);
    run(&app, "UPDATE offers SET expires_at = now() - interval '1 hour'").await;
    let list: Vec<AdminPayment> = json(app.get(ABS_ADMIN_PAYMENTS, Some(admin)).await).await;
    assert_eq!(
        (list[0].id, list[0].payer_phone.as_ref().unwrap().as_str(), list[0].total),
        (payment.payment_id, "+221785556677", payment.total)
    );
    let mut morning = found(payment.total);
    morning.paid_at -= 2 * HOUR;
    clear_emails(&app).await;
    let by_customer = post(&app, &abs_payment_receipt(payment.payment_id), customer, &morning).await;
    assert_status(&by_customer, StatusCode::FORBIDDEN);
    for invalid in [
        Receipt { amount: dec!(0), ..morning.clone() },
        Receipt { amount: dec!(0.5), ..morning.clone() },
        Receipt {
            paid_at: morning.paid_at + 9 * HOUR,
            ..morning.clone()
        },
        Receipt {
            reference: " ".into(),
            ..morning.clone()
        },
    ] {
        assert_error(receive(&app, &market, payment.payment_id, &invalid).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidValue).await;
    }
    // Two admins click at once.
    let (one, two) = tokio::join!(receive(&app, &market, payment.payment_id, &morning), receive(&app, &market, payment.payment_id, &morning));
    let mut statuses = [one.status(), two.status()];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::NO_CONTENT, StatusCode::CONFLICT]);
    // Nor does a mistyped number count as another transfer, unless the admin says so. That one goes back.
    assert_error(receive(&app, &market, payment.payment_id, &found(payment.total)).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_eq!(
        (status(&app, &market, id).await, own_payment(&app, &market, id).await),
        (RequestStatus::Paid, Some(PaymentStatus::Accepted))
    );
    assert_eq!(
        (own_offers(&app, shopper).await, own_offers(&app, &rival).await),
        (vec![OfferStatus::Accepted], vec![OfferStatus::Closed])
    );
    let told: Vec<String> = sent_emails(&app).await.into_iter().map(|(to, _)| to).collect();
    assert_eq!(told, ["ada@example.com", "shopper@example.com"]);
    let log: Vec<AuditEntry> = json(app.get(&abs_audit(0, None), Some(admin)).await).await;
    assert!(
        log[0].action == AuditAction::PaymentReceived && log[0].detail.starts_with("FRSN-") && !log[0].detail.contains(&morning.reference),
        "{log:?}"
    );

    // The same transaction never pays twice.
    let (id, option) = asked().await;
    let payment = begin(&app, &market, id, option).await;
    assert_error(receive(&app, &market, payment.payment_id, &morning).await, StatusCode::CONFLICT, ErrorCode::ReferenceUsed).await;

    // No money: the offer is free again, and so is the customer.
    assert_status(&declare(&app, &market, id, payment.payment_id).await, StatusCode::NO_CONTENT);
    clear_emails(&app).await;
    let reject = async |payment: Uuid| post(&app, &abs_payment_rejection(payment), admin, &()).await;
    assert_status(&reject(payment.payment_id).await, StatusCode::NO_CONTENT);
    assert_error(reject(payment.payment_id).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_eq!((own_payment(&app, &market, id).await, app.email_count().await), (Some(PaymentStatus::Rejected), 1));
    assert_eq!(own_offers(&app, shopper).await[0], OfferStatus::Live);
    assert_status(&pay(&app, &market, id, option).await, StatusCode::NO_CONTENT);
    assert_eq!(status(&app, &market, id).await, RequestStatus::Paid);
    // The first transfer turns up after all: it goes back.
    assert_status(&receive(&app, &market, payment.payment_id, &found(payment.total)).await, StatusCode::NO_CONTENT);
    let due = payouts(&app, &market, PayoutStatus::Due).await;
    assert_eq!((due.len(), due[0].kind, due[0].amount), (1, PayoutKind::Refund, payment.total));
    assert_eq!((due[0].phone.as_ref().unwrap().as_str(), due[0].currency.as_str()), ("+221785556677", "XOF"));

    // Everything else that is too late, or not the exact amount.
    let mut expected = 1;
    let mut comes_back = async |id: Uuid, payment: Uuid, receipt: Receipt, after: RequestStatus| {
        clear_emails(&app).await;
        assert_status(&receive(&app, &market, payment, &receipt).await, StatusCode::NO_CONTENT);
        expected += 1;
        let due = payouts(&app, &market, PayoutStatus::Due).await;
        assert_eq!((due.len(), due.last().unwrap().amount), (expected, receipt.amount));
        assert_eq!(status(&app, &market, id).await, after);
    };
    for (difference, late) in [(dec!(-1), false), (dec!(1), false), (Decimal::ZERO, true)] {
        let (id, option) = asked().await;
        let payment = begin(&app, &market, id, option).await;
        assert_status(&declare(&app, &market, id, payment.payment_id).await, StatusCode::NO_CONTENT);
        if late {
            run(&app, "UPDATE offers SET expires_at = now() - interval '1 minute' WHERE status = 'reserved'").await;
        }
        comes_back(id, payment.payment_id, found(payment.total + difference), RequestStatus::Open).await;
        assert_eq!(app.email_count().await, 1);
        let after = if late { OfferStatus::Expired } else { OfferStatus::Live };
        assert_eq!(own_offers(&app, shopper).await[0], after);
        assert_status(&post(&app, &abs_request_cancellation(id), customer, &()).await, StatusCode::NO_CONTENT);
    }
    // They had paid, then cancelled. An admin still has to look for the money.
    let (id, option) = asked().await;
    let payment = begin(&app, &market, id, option).await;
    assert_status(&declare(&app, &market, id, payment.payment_id).await, StatusCode::NO_CONTENT);
    assert_status(&post(&app, &abs_request_cancellation(id), customer, &()).await, StatusCode::NO_CONTENT);
    let list: Vec<AdminPayment> = json(app.get(ABS_ADMIN_PAYMENTS, Some(admin)).await).await;
    assert_eq!((list[0].id, list[0].status), (payment.payment_id, PaymentStatus::Cancelled));
    comes_back(id, payment.payment_id, found(payment.total), RequestStatus::Cancelled).await;
    // They say so after the shopper took the offer back.
    let id = ask(&app, &market).await;
    let offer_id = offer(&app, &market, shopper, id).await;
    let payment = begin(&app, &market, id, received(&app, &market, id).await[0].options[0].id).await;
    assert_status(&delete(&app, &abs_shopper_offer(shopper.id, offer_id), &shopper.owner).await, StatusCode::NO_CONTENT);
    assert_status(&declare(&app, &market, id, payment.payment_id).await, StatusCode::NO_CONTENT);
    assert_eq!(own_payment(&app, &market, id).await, Some(PaymentStatus::Cancelled));
    comes_back(id, payment.payment_id, found(payment.total), RequestStatus::Open).await;
    assert_status(&post(&app, &abs_request_cancellation(id), customer, &()).await, StatusCode::NO_CONTENT);
    // Their account was suspended meanwhile. The offer waits no more.
    let (id, option) = asked().await;
    let payment = begin(&app, &market, id, option).await;
    assert_status(&declare(&app, &market, id, payment.payment_id).await, StatusCode::NO_CONTENT);
    let ada = user_id(&app, "ada@example.com").await;
    let suspend = async |suspended: bool| assert_status(&put(&app, &abs_suspension(ada), admin, &Suspension { suspended }).await, StatusCode::NO_CONTENT);
    suspend(true).await;
    assert_eq!(own_offers(&app, shopper).await[0], OfferStatus::Live);
    suspend(false).await;
    comes_back(id, payment.payment_id, found(payment.total), RequestStatus::Open).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn customers_can_always_say_that_they_paid() {
    let app = TestApp::new().await;
    let market = market(&app).await;
    let Market { admin, customer, shopper, .. } = &market;
    let rival = approve_shopper(&app, admin, "rival@example.com").await;
    let begun = async || {
        let id = ask(&app, &market).await;
        offer(&app, &market, shopper, id).await;
        let option = received(&app, &market, id).await[0].options[0].id;
        (id, begin(&app, &market, id, option).await)
    };
    let last = async |id: Uuid| json::<RequestHistory>(app.get(&abs_request(id), Some(customer)).await).await.payment.unwrap();
    let says = async |id: Uuid, payment: Uuid| assert_status(&declare(&app, &market, id, payment).await, StatusCode::NO_CONTENT);

    // The admin finds nothing, and the offer ends. The customer insists, although the shopper made a new
    // offer, and they had paid in time.
    let (id, payment) = begun().await;
    let mut in_time = found(payment.total);
    says(id, payment.payment_id).await;
    run(&app, "UPDATE offers SET expires_at = now() - interval '1 hour'").await;
    in_time.paid_at -= 2 * HOUR;
    assert_status(&post(&app, &abs_payment_rejection(payment.payment_id), admin, &()).await, StatusCode::NO_CONTENT);
    offer(&app, &market, shopper, id).await;
    assert_eq!((last(id).await.status, last(id).await.declarable), (PaymentStatus::Rejected, true));
    says(id, payment.payment_id).await;
    assert_eq!((last(id).await.status, last(id).await.declarable), (PaymentStatus::Declared, false));
    assert_eq!(own_offers(&app, shopper).await, [OfferStatus::Closed, OfferStatus::Reserved]);
    assert_status(&receive(&app, &market, payment.payment_id, &in_time).await, StatusCode::NO_CONTENT);
    assert_eq!(status(&app, &market, id).await, RequestStatus::Paid);

    // The customer sends more for the same payment. It goes back, once.
    let second = Receipt { another: true, ..found(dec!(500)) };
    assert_status(&receive(&app, &market, payment.payment_id, &second).await, StatusCode::NO_CONTENT);
    assert_error(receive(&app, &market, payment.payment_id, &second).await, StatusCode::CONFLICT, ErrorCode::ReferenceUsed).await;
    let due = payouts(&app, &market, PayoutStatus::Due).await;
    assert_eq!((due.len(), due[0].amount, due[0].phone.as_ref().unwrap().as_str()), (1, dec!(500), "+221785556677"));
    assert_eq!((status(&app, &market, id).await, last(id).await.status), (RequestStatus::Paid, PaymentStatus::Accepted));

    // They paid, left the page, then cancelled.
    let (id, payment) = begun().await;
    assert_status(&post(&app, &abs_request_cancellation(id), customer, &()).await, StatusCode::NO_CONTENT);
    let own = last(id).await;
    assert_eq!((own.id, own.status, own.declarable), (payment.payment_id, PaymentStatus::Cancelled, true));
    says(id, payment.payment_id).await;
    let list: Vec<AdminPayment> = json(app.get(ABS_ADMIN_PAYMENTS, Some(admin)).await).await;
    assert!(list[0].id == payment.payment_id && list[0].declared_at.is_some(), "{list:?}");

    // An offer that arrives while the customer says so must not slip in.
    let (id, _) = begun().await;
    let mut transaction = app.services.pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM requests WHERE id = $1 FOR UPDATE").bind(id).execute(&mut *transaction).await.unwrap();
    let hold = async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        sqlx::query("UPDATE offers SET status = 'reserved' WHERE request_id = $1")
            .bind(id)
            .execute(&mut *transaction)
            .await
            .unwrap();
        transaction.commit().await.unwrap();
    };
    let path = abs_shopper_offers(rival.id, id);
    let (made, ()) = tokio::join!(post(&app, &path, &rival.owner, &market.offer), hold);
    assert_error(made, StatusCode::CONFLICT, ErrorCode::Outdated).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_provider_confirms_payments_by_itself() {
    let mut app = TestApp::new().await;
    app.services.payments = Some(Arc::new(Payments::Stub(Stub)));
    let market = market(&app).await;
    let id = ask(&app, &market).await;
    offer(&app, &market, &market.shopper, id).await;
    let options = received(&app, &market, id).await.remove(0).options;
    let (first, second) = (begin(&app, &market, id, options[0].id).await, begin(&app, &market, id, options[1].id).await);
    let Checkout::Redirect(url) = &second.checkout else { panic!("a page") };
    // Back to the page they were on, whatever the language of their account.
    assert_eq!(*url, format!("{}?next={}", abs_stub_checkout(second.payment_id), page_request(Locale::En, id)));
    // An admin has no say, nor does the customer.
    assert_error(
        receive(&app, &market, second.payment_id, &found(second.total)).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        ErrorCode::InvalidValue,
    )
    .await;
    assert_status(&declare(&app, &market, id, second.payment_id).await, StatusCode::UNPROCESSABLE_ENTITY);

    let notify = async |payment: &PaymentStarted, reference: &str, signature: Option<&str>| {
        let event = Event {
            payment_id: payment.payment_id,
            amount: payment.total,
            paid_at: found(dec!(1)).paid_at,
            reference: reference.into(),
        };
        let body = serde_json::to_vec(&event).unwrap();
        let signature = signature.map_or_else(|| sign(&body), str::to_owned);
        let request = Request::post(abs_payment_webhook(PaymentProvider::Stub)).header(SIGNATURE, signature);
        app.send(request.body(Body::from(body)).unwrap()).await.status()
    };
    assert_eq!(notify(&second, "a", Some("00")).await, StatusCode::UNAUTHORIZED);
    clear_emails(&app).await;
    // The provider repeats itself.
    let answers = tokio::join!(notify(&second, "a", None), notify(&second, "a", None));
    assert_eq!((answers, notify(&second, "a", None).await), ((StatusCode::OK, StatusCode::OK), StatusCode::OK));
    assert_eq!((status(&app, &market, id).await, app.email_count().await), (RequestStatus::Paid, 2));
    assert_eq!(payouts(&app, &market, PayoutStatus::Due).await, []);
    // The customer had pressed twice, and paid twice.
    assert_eq!((notify(&second, "c", None).await, notify(&second, "c", None).await), (StatusCode::OK, StatusCode::OK));
    assert_eq!(payouts(&app, &market, PayoutStatus::Due).await.len(), 1);
    // The customer had really paid the first option too.
    assert_eq!(notify(&first, "b", None).await, StatusCode::OK);
    let due = payouts(&app, &market, PayoutStatus::Due).await;
    assert_eq!((due.len(), due[1].amount), (2, first.total));
    assert_eq!(own_payment(&app, &market, id).await, Some(PaymentStatus::Accepted));
    // Another provider's address, and one that does not exist.
    for path in [abs_payment_webhook(PaymentProvider::Manual), abs_payment_webhook(PaymentProvider::Stub).replace("stub", "other")] {
        assert_eq!(app.send(Request::post(path).body(Body::empty()).unwrap()).await.status(), StatusCode::NOT_FOUND);
    }
}
