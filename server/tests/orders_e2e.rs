mod test_utils;

use axum::http::StatusCode;
use axum::response::Response;
use common::model::enums::{LedgerAccount, PayoutKind, PayoutStatus, RequestStatus, ShopperStatus, SiteKind};
use common::model::error::ErrorCode;
use common::model::order::{Advance, ItemPrice, Order, Purchase};
use common::model::payment::{Payout, PayoutSent, Recovery};
use common::model::request::AdminRequestDetail;
use common::routes::*;
use rust_decimal::{Decimal, dec};
use server::handlers::orders::refund_late;
use test_utils::*;
use uuid::Uuid;

async fn confirm(app: &TestApp, shopper: &Buyer, request: Uuid) -> Response {
    post(app, &abs_order_confirmation(shopper.id, request), &shopper.owner, &ItemPrice { price: dec!(35) }).await
}

async fn purchase(app: &TestApp, shopper: &Buyer, request: Uuid) -> Response {
    let order = Purchase { store_reference: "FR-1234".into() };
    post(app, &abs_order_purchase(shopper.id, request), &shopper.owner, &order).await
}

/// A request that the customer paid 100 euros for: 80 to the shopper and 20 to Acme, by air.
async fn paid(app: &TestApp, market: &Market) -> Uuid {
    let id = ask(app, market).await;
    offer(app, market, &market.shopper, id).await;
    let offers = received(app, market, id).await;
    let option = offers[0].options.iter().find(|option| option.total_euros == dec!(100)).unwrap().id;
    assert_status(&pay(app, market, id, option).await, StatusCode::NO_CONTENT);
    id
}

async fn payouts(app: &TestApp, market: &Market, status: PayoutStatus) -> Vec<Payout> {
    json(app.get(&abs_payouts(status), Some(&market.admin)).await).await
}

async fn refunds(app: &TestApp, request: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM payouts WHERE request_id = $1 AND kind = 'refund'")
        .bind(request)
        .fetch_one(&app.services.pool)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shopper_confirms_and_orders_in_time() {
    let app = TestApp::new().await;
    let market = market(&app).await;
    let Market { admin, acme, customer, shopper, .. } = &market;
    let rival = approve_shopper(&app, admin, "rival@example.com").await;
    let outdated = async |response: Response| assert_error(response, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    // Acme receives parcels in Paris, and has an office in Dakar.
    let city = common::model::places::NewCity {
        country: "FR".into(),
        name: "Paris".into(),
    };
    assert_status(&post(&app, ABS_ADMIN_CITIES, admin, &city).await, StatusCode::CREATED);
    let paris: Uuid = sqlx::query_scalar("SELECT id FROM cities WHERE name = 'Paris'").fetch_one(&app.services.pool).await.unwrap();
    for (name, city) in [("Depot", paris), ("Bureau", market.dakar)] {
        let created = post(&app, &abs_sites(acme.id), &acme.owner, &site(SiteKind::Warehouse, name, city)).await;
        assert_status(&created, StatusCode::CREATED);
    }

    let id = paid(&app, &market).await;
    let page = text(app.get(&abs_orders(shopper.id), Some(&shopper.owner)).await).await;
    for private in ["Lovelace", "ada@example.com", "771234567", "785556677", "Plateau", "Blue door"] {
        assert!(!page.contains(private), "{private}: {page}");
    }
    let orders: Vec<Order> = serde_json::from_str(&page).unwrap();
    let order = &orders[0];
    assert!(order.request_id == id && order.reference.starts_with("SPT-") && order.carrier == "Acme" && order.advance.is_none());
    assert_eq!(order.ship_to.iter().map(|place| (place.name.as_str(), place.city.as_str())).collect::<Vec<_>>(), [("Depot", "Paris")]);
    assert_eq!(json::<Vec<Order>>(app.get(&abs_orders(rival.id), Some(&rival.owner)).await).await, []);
    assert_status(&confirm(&app, &rival, id).await, StatusCode::NOT_FOUND);
    outdated(purchase(&app, shopper, id).await).await;
    assert_status(&confirm(&app, shopper, id).await, StatusCode::NO_CONTENT);
    outdated(confirm(&app, shopper, id).await).await;
    assert_eq!(status(&app, &market, id).await, RequestStatus::Confirmed);
    clear_emails(&app).await;
    assert_status(&purchase(&app, shopper, id).await, StatusCode::NO_CONTENT);
    assert_eq!(sent_emails(&app).await, [("ada@example.com".into(), "Running shoes : c'est acheté".into())]);
    // The time no longer matters, nor does the shopper's.
    run(&app, "UPDATE orders SET deadline = now()").await;
    refund_late(&app.services).await.unwrap();
    assert_eq!(status(&app, &market, id).await, RequestStatus::Ordered);
    outdated(post(&app, &abs_order_unavailability(shopper.id, id), &shopper.owner, &()).await).await;

    // Out of stock, or out of time: the customer gets everything back, and can ask again.
    let (missing, unconfirmed, unbought) = (paid(&app, &market).await, paid(&app, &market).await, paid(&app, &market).await);
    assert_status(&confirm(&app, shopper, unbought).await, StatusCode::NO_CONTENT);
    clear_emails(&app).await;
    assert_status(&post(&app, &abs_order_unavailability(shopper.id, missing), &shopper.owner, &()).await, StatusCode::NO_CONTENT);
    run(&app, "UPDATE orders SET deadline = now()").await;
    outdated(confirm(&app, shopper, unconfirmed).await).await;
    outdated(purchase(&app, shopper, unbought).await).await;
    let (first, second) = tokio::join!(refund_late(&app.services), refund_late(&app.services));
    first.and(second).unwrap();
    for id in [missing, unconfirmed, unbought] {
        assert_eq!((status(&app, &market, id).await, refunds(&app, id).await), (RequestStatus::Refunded, 1));
    }
    let told = sent_emails(&app).await;
    assert_eq!(told.iter().filter(|(to, _)| to == "ada@example.com").count(), 3, "{told:?}");
    assert_eq!(told.iter().filter(|(to, _)| to == "shopper@example.com").count(), 3, "{told:?}");
    let due = payouts(&app, &market, PayoutStatus::Due).await;
    // The advance of the first order is still due, and the one of `unbought` is not.
    assert_eq!(due.iter().filter(|payout| payout.kind == PayoutKind::Advance).map(|payout| payout.request_id).collect::<Vec<_>>(), [id]);
    assert!(due.iter().filter(|payout| payout.kind == PayoutKind::Refund).all(|payout| payout.amount == dec!(65596)), "{due:?}");
    assert_status(&post(&app, &abs_request_resubmission(missing), customer, &()).await, StatusCode::CREATED);

    // A shopper who is stopped leaves nothing unfinished.
    let (waiting, confirmed) = (paid(&app, &market).await, paid(&app, &market).await);
    assert_status(&confirm(&app, shopper, confirmed).await, StatusCode::NO_CONTENT);
    let checking = ask(&app, &market).await;
    offer(&app, &market, shopper, checking).await;
    let option = received(&app, &market, checking).await[0].options[0].id;
    let started: common::model::payment::PaymentStarted = json(start(&app, &market, checking, option).await).await;
    assert_status(&declare(&app, &market, checking, started.payment_id).await, StatusCode::NO_CONTENT);
    clear_emails(&app).await;
    assert_status(&decide(&app, admin, shopper.id, ShopperStatus::Suspended).await, StatusCode::NO_CONTENT);
    for (request, expected) in [
        (waiting, RequestStatus::Refunded),
        (confirmed, RequestStatus::Refunded),
        (id, RequestStatus::Ordered),
        (checking, RequestStatus::Open),
    ] {
        assert_eq!(status(&app, &market, request).await, expected);
    }
    let told = sent_emails(&app).await;
    assert!(told.iter().any(|(to, subject)| to == "ada@example.com" && subject.contains("n'est plus disponible")), "{told:?}");
    assert_status(&decide(&app, admin, shopper.id, ShopperStatus::Approved).await, StatusCode::NO_CONTENT);
    // The customer can choose someone else while the admin still looks for the first payment.
    offer(&app, &market, &rival, checking).await;
    let option = received(&app, &market, checking).await[0].options[0].id;
    assert_status(&pay(&app, &market, checking, option).await, StatusCode::NO_CONTENT);

    // Buying, running out of time and being suspended at the same moment.
    for round in 0..20 {
        let id = paid(&app, &market).await;
        assert_status(&confirm(&app, shopper, id).await, StatusCode::NO_CONTENT);
        let expire = async {
            if round % 2 == 0 {
                run(&app, "UPDATE orders SET deadline = now()").await;
                refund_late(&app.services).await.unwrap();
            } else {
                assert_status(&decide(&app, admin, shopper.id, ShopperStatus::Suspended).await, StatusCode::NO_CONTENT);
            }
        };
        let (bought, ()) = tokio::join!(purchase(&app, shopper, id), expire);
        assert!(!bought.status().is_server_error(), "round {round}");
        // The task leaves out an order that the shopper is using at that moment, until its next run.
        refund_late(&app.services).await.unwrap();
        let expected = if bought.status().is_success() {
            (RequestStatus::Ordered, 0)
        } else {
            (RequestStatus::Refunded, 1)
        };
        assert_eq!((status(&app, &market, id).await, refunds(&app, id).await), expected, "round {round}");
        if round % 2 == 1 {
            assert_status(&decide(&app, admin, shopper.id, ShopperStatus::Approved).await, StatusCode::NO_CONTENT);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn money_is_sent_once_and_the_books_balance() {
    let app = TestApp::new().await;
    let market = market(&app).await;
    let Market { admin, customer, shopper, .. } = &market;
    let id = paid(&app, &market).await;
    // Later changes of the rates do not touch what is paid.
    run(&app, "UPDATE settings SET commission_bps = 2000, advance_bps = 100, price_tolerance_bps = 9000").await;
    let verify = async |request: Uuid, price: Decimal| post(&app, &abs_order_price(request), admin, &ItemPrice { price }).await;
    let send = async |payout: Uuid, amount: Decimal| {
        let sent = PayoutSent { amount, transaction: "T-1".into() };
        post(&app, &abs_payout_sent(payout), admin, &sent).await
    };
    let advance = async |request: Uuid| {
        let detail: AdminRequestDetail = json(app.get(&abs_admin_request(request), Some(admin)).await).await;
        detail.order.unwrap().advance
    };
    let due = |euros: Decimal| Some(Advance { euros, status: PayoutStatus::Due });
    assert_error(verify(id, dec!(35)).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_status(&confirm(&app, shopper, id).await, StatusCode::NO_CONTENT);
    assert_eq!(advance(id).await, due(dec!(64)));
    // 35 is 2.1% above 34.28, and 2% of 34.32 reaches it.
    assert_error(verify(id, dec!(34.28)).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::PriceDiffers).await;
    assert_eq!(advance(id).await, due(dec!(64)));
    assert_status(&verify(id, dec!(34.32)).await, StatusCode::NO_CONTENT);
    assert_eq!(advance(id).await, due(dec!(70)));

    let [payout] = &payouts(&app, &market, PayoutStatus::Due).await[..] else { panic!("one payout") };
    assert_eq!((payout.kind, payout.amount, payout.phone.as_ref().unwrap().as_str()), (PayoutKind::Advance, dec!(70), "+221771234567"));
    clear_emails(&app).await;
    let (one, two) = tokio::join!(send(payout.id, dec!(70)), send(payout.id, dec!(70)));
    let mut statuses = [one.status(), two.status()];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::NO_CONTENT, StatusCode::CONFLICT]);
    assert_eq!(sent_emails(&app).await, [("shopper@example.com".into(), "Votre avance pour Running shoes est envoyée".into())]);
    assert_error(verify(id, dec!(35)).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_status(&purchase(&app, shopper, id).await, StatusCode::NO_CONTENT);

    let balance = async |request: Uuid, account: LedgerAccount| -> Decimal {
        sqlx::query_scalar("SELECT coalesce(sum(euros), 0) FROM ledger_entries WHERE request_id = $1 AND account = $2")
            .bind(request)
            .bind(account)
            .fetch_one(&app.services.pool)
            .await
            .unwrap()
    };
    let balances = async |request: Uuid| {
        [
            balance(request, LedgerAccount::Cash).await,
            balance(request, LedgerAccount::Customer).await,
            balance(request, LedgerAccount::Shopper).await,
            balance(request, LedgerAccount::Carrier).await,
            balance(request, LedgerAccount::Commission).await,
        ]
    };
    // As in the specification: 3.60 are left for the shopper and 18.40 for the carrier.
    assert_eq!(balances(id).await, [dec!(30), dec!(0), dec!(-3.60), dec!(-18.40), dec!(-8)]);

    // The shopper has the advance, and then finds nothing to buy.
    run(&app, "UPDATE settings SET commission_bps = 800, advance_bps = 8000, price_tolerance_bps = 200").await;
    let lost = paid(&app, &market).await;
    assert_status(&confirm(&app, shopper, lost).await, StatusCode::NO_CONTENT);
    let payout = payouts(&app, &market, PayoutStatus::Due).await[0].id;
    assert_status(&send(payout, dec!(64)).await, StatusCode::NO_CONTENT);
    assert_status(&post(&app, &abs_order_unavailability(shopper.id, lost), &shopper.owner, &()).await, StatusCode::NO_CONTENT);
    let [refund] = &payouts(&app, &market, PayoutStatus::Due).await[..] else { panic!("one refund") };
    assert_eq!((refund.kind, refund.amount), (PayoutKind::Refund, dec!(65596)));
    assert_error(send(refund.id, dec!(65000)).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    clear_emails(&app).await;
    assert_status(&send(refund.id, dec!(65596)).await, StatusCode::NO_CONTENT);
    assert_eq!(app.next_email().await.to, "ada@example.com");
    assert_eq!(balances(lost).await, [dec!(-64), dec!(0), dec!(64), dec!(0), dec!(0)]);
    let owed: Vec<Recovery> = json(app.get(ABS_ADMIN_RECOVERIES, Some(admin)).await).await;
    assert_eq!(owed.iter().map(|owed| (owed.request_id, owed.euros)).collect::<Vec<_>>(), [(lost, dec!(64))]);

    // The admin sends an advance, and something changes before they enter it. It is recorded as it was sent.
    let changed = paid(&app, &market).await;
    assert_status(&confirm(&app, shopper, changed).await, StatusCode::NO_CONTENT);
    let payout = payouts(&app, &market, PayoutStatus::Due).await[0].id;
    assert_status(&verify(changed, dec!(35)).await, StatusCode::NO_CONTENT);
    assert_status(&send(payout, dec!(64)).await, StatusCode::NO_CONTENT);
    let sent = Some(Advance {
        euros: dec!(64),
        status: PayoutStatus::Sent,
    });
    assert_eq!((advance(changed).await, balance(changed, LedgerAccount::Shopper).await), (sent.clone(), dec!(64)));
    // Even at the same moment.
    for round in 0..15 {
        let request = paid(&app, &market).await;
        assert_status(&confirm(&app, shopper, request).await, StatusCode::NO_CONTENT);
        let due = payouts(&app, &market, PayoutStatus::Due).await;
        let payout = due.iter().find(|payout| payout.request_id == request).unwrap().id;
        clear_emails(&app).await;
        let path = abs_order_unavailability(shopper.id, request);
        let (sending, lost) = tokio::join!(send(payout, dec!(64)), post(&app, &path, &shopper.owner, &()));
        assert_eq!((sending.status(), lost.status()), (StatusCode::NO_CONTENT, StatusCode::NO_CONTENT), "round {round}");
        assert_eq!((advance(request).await, balance(request, LedgerAccount::Shopper).await), (sent.clone(), dec!(64)), "round {round}");
    }
    let owed: Vec<Recovery> = json(app.get(ABS_ADMIN_RECOVERIES, Some(admin)).await).await;
    assert_eq!(owed.len(), 16);
    let unbalanced: i64 = sqlx::query_scalar("SELECT count(*) FROM (SELECT 1 FROM ledger_entries GROUP BY movement_id HAVING sum(euros) <> 0) m")
        .fetch_one(&app.services.pool)
        .await
        .unwrap();
    assert_eq!(unbalanced, 0);
    assert_status(&app.get(&abs_payouts(PayoutStatus::Sent), Some(customer)).await, StatusCode::FORBIDDEN);
}
