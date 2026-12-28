mod test_utils;

use axum::http::StatusCode;
use common::model::access::SiteScope;
use common::model::enums::{DifferenceStatus, LedgerAccount, OrganisationRole, ParcelStatus, PayoutKind, PayoutStatus, ProblemKind, ShopperStatus, SiteKind, TransportMode};
use common::model::error::ErrorCode;
use common::model::order::{ItemPrice, Order, ShopperPayout};
use common::model::parcel::{Arrival, CarrierParcel, Loss, NewProblem, ParcelView};
use common::model::payment::{PaymentStarted, Payout, PayoutSent, Receipt, StartDifference};
use common::model::pricing::{Catalogue, RateCard, UpdateRateCard};
use common::model::request::{AdminRequest, FlagCount, RequestFlag};
use common::model::shopper::Suspension;
use common::routes::*;
use rust_decimal::{Decimal, dec};
use test_utils::*;
use uuid::Uuid;

const NOTE: &str = "Two left shoes.\nThe box is open.";

async fn parcels(app: &TestApp, carrier: Uuid, cookie: &str, view: ParcelView) -> Vec<CarrierParcel> {
    json(app.get(&abs_parcels(carrier, view, "", 0), Some(cookie)).await).await
}

async fn order(app: &TestApp, market: &Market, request: Uuid) -> Order {
    let orders: Vec<Order> = json(app.get(&abs_orders(market.shopper.id), Some(&market.shopper.owner)).await).await;
    orders.into_iter().find(|order| order.request_id == request).unwrap()
}

/// Sends everything that is due for a request.
async fn send_due(app: &TestApp, market: &Market, request: Uuid) -> Vec<(PayoutKind, Decimal)> {
    let due: Vec<Payout> = json(app.get(&abs_payouts(PayoutStatus::Due), Some(&market.admin)).await).await;
    let mut sent = Vec::new();
    for payout in due.into_iter().filter(|payout| payout.request_id == request) {
        let body = PayoutSent {
            amount: payout.amount,
            transaction: "T-1".into(),
        };
        assert_status(&post(app, &abs_payout_sent(payout.id), &market.admin, &body).await, StatusCode::NO_CONTENT);
        sent.push((payout.kind, payout.amount));
    }
    sent
}

fn due(euros: Decimal) -> Option<ShopperPayout> {
    Some(ShopperPayout { euros, status: PayoutStatus::Due })
}

#[tokio::test(flavor = "multi_thread")]
async fn the_check_releases_the_balance() {
    let app = TestApp::new().await;
    let market = market(&app).await;
    let Market { admin, acme, globex, shopper, .. } = &market;
    let depot = warehouse(&app, &market, "Depot").await;
    let annex = warehouse(&app, &market, "Annex").await;
    let office = post(&app, &abs_sites(acme.id), &acme.owner, &site(SiteKind::Office, "Bureau", market.dakar)).await;
    let in_dakar: Uuid = serde_json::from_str(&text(office).await).unwrap();
    let support = member(&app, acme, "support@example.com", OrganisationRole::Support, SiteScope::All).await;
    let clerk = member(&app, acme, "clerk@example.com", OrganisationRole::Operations, SiteScope::Only(vec![annex])).await;

    let verified = paid(&app, &market).await;
    assert_status(&confirm(&app, shopper, verified).await, StatusCode::NO_CONTENT);
    let verify = async |request: Uuid| post(&app, &abs_order_price(request), admin, &ItemPrice { price: dec!(35) }).await;
    assert_status(&verify(verified).await, StatusCode::NO_CONTENT);
    assert_status(&purchase(&app, shopper, verified).await, StatusCode::NO_CONTENT);
    let id = item(&app, verified).await;

    // Who may see and check it.
    let page = text(app.get(&abs_parcels(acme.id, ParcelView::Expected, "", 0), Some(&support)).await).await;
    for private in ["Lovelace", "ada@example.com", "771234567", "Plateau", "Blue door"] {
        assert!(!page.contains(private), "{private}: {page}");
    }
    let [expected] = &serde_json::from_str::<Vec<CarrierParcel>>(&page).unwrap()[..] else {
        panic!("{page}")
    };
    assert_eq!((expected.id, expected.product.as_str(), expected.quantity, expected.announced.weight_g), (id, "Running shoes", 2, 2000));
    let by_reference = |search: &str| abs_parcels(acme.id, ParcelView::Expected, search, 0);
    // By the route, or by the code alone.
    for search in [&expected.reference, "frsn", expected.reference.trim_start_matches("FRSN-")] {
        assert_eq!(json::<Vec<CarrierParcel>>(app.get(&by_reference(search), Some(&support)).await).await.len(), 1, "{search}");
    }
    assert_eq!(json::<Vec<CarrierParcel>>(app.get(&by_reference("FRSN-0000"), Some(&support)).await).await, []);
    let fine = |site: Uuid| found_in(&market, site, 2000);
    let by = async |carrier: Uuid, cookie: &str, site: Uuid| post(&app, &abs_parcel_check(carrier, id), cookie, &fine(site)).await;
    assert_status(&by(acme.id, &support, depot).await, StatusCode::FORBIDDEN);
    assert_status(&by(globex.id, &globex.owner, depot).await, StatusCode::NOT_FOUND);
    assert_eq!(parcels(&app, globex.id, &globex.owner, ParcelView::Expected).await, []);
    // Not their site, or not where the store is.
    assert_status(&by(acme.id, &clerk, depot).await, StatusCode::UNPROCESSABLE_ENTITY);
    assert_status(&by(acme.id, &acme.owner, in_dakar).await, StatusCode::UNPROCESSABLE_ENTITY);

    // The wrong item. Only the shopper learns what is wrong.
    clear_emails(&app).await;
    let report = async |cookie: &str, kind: ProblemKind, site_id: Option<Uuid>| {
        let problem = NewProblem { kind, note: NOTE.into(), site_id };
        post(&app, &abs_parcel_problem(acme.id, id), cookie, &problem).await
    };
    assert_status(&report(&clerk, ProblemKind::WrongItem, None).await, StatusCode::UNPROCESSABLE_ENTITY);
    for _ in 0..2 {
        assert_status(&report(&acme.owner, ProblemKind::WrongItem, Some(depot)).await, StatusCode::NO_CONTENT);
    }
    assert_eq!(app.email_count().await, 1);
    let told = app.next_email().await;
    assert!(told.to == "shopper@example.com" && told.body.contains("Two left shoes. The box is open."), "{}", told.body);
    let seen = history(&app, &market, verified).await.parcel.unwrap();
    assert!(seen.has_problem && seen.status == ParcelStatus::DeliveredToWarehouse);
    assert!(!text(app.get(&abs_request(verified), Some(&market.customer)).await).await.contains("left shoes"));
    let untracked = ordered(&app, &market).await;
    let counts: Vec<FlagCount> = json(app.get(ABS_REQUEST_FLAGS, Some(admin)).await).await;
    assert_eq!(counts.iter().map(|flag| flag.count).collect::<Vec<_>>(), [1, 1, 0, 0], "{counts:?}");
    for (flag, expected) in [(RequestFlag::Problem, verified), (RequestFlag::Untracked, untracked)] {
        let flagged: Vec<AdminRequest> = json(app.get(&abs_admin_requests(None, Some(flag), 0), Some(admin)).await).await;
        assert_eq!(flagged.iter().map(|request| (request.id, request.flag)).collect::<Vec<_>>(), [(expected, Some(flag))]);
    }
    clear_emails(&app).await;
    assert_eq!(parcels(&app, acme.id, &support, ParcelView::Problem).await[0].problem.as_ref().unwrap().note, NOTE);
    // Another site has it now.
    assert_eq!(parcels(&app, acme.id, &clerk, ParcelView::Problem).await, []);
    assert_status(&by(acme.id, &clerk, annex).await, StatusCode::NOT_FOUND);
    assert_eq!(order(&app, &market, verified).await.balance, None);

    // The right one has come. Two members check it at once.
    let (one, two) = tokio::join!(by(acme.id, &acme.owner, depot), by(acme.id, &acme.owner, depot));
    assert_eq!((one.status(), two.status()), (StatusCode::NO_CONTENT, StatusCode::NO_CONTENT));
    let received = order(&app, &market, verified).await;
    let parcel = received.parcel.unwrap();
    assert_eq!((received.balance, parcel.status, parcel.problem), (due(dec!(3.60)), ParcelStatus::Received, None));
    let told = sent_emails(&app).await;
    assert_eq!(told.iter().map(|(to, _)| to.as_str()).collect::<Vec<_>>(), ["ada@example.com", "shopper@example.com"], "{told:?}");
    assert_error(verify(verified).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_error(report(&acme.owner, ProblemKind::WrongItem, Some(depot)).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;

    // From now on it is the carrier's responsibility.
    assert_status(&report(&acme.owner, ProblemKind::Damaged, Some(depot)).await, StatusCode::NO_CONTENT);
    let damaged = order(&app, &market, verified).await;
    let parcel = damaged.parcel.unwrap();
    assert_eq!(
        (damaged.balance, parcel.status, parcel.problem.unwrap().kind),
        (due(dec!(3.60)), ParcelStatus::Received, ProblemKind::Damaged)
    );
    assert_eq!(sent_emails(&app).await.len(), 1);
    assert_eq!(send_due(&app, &market, verified).await, [(PayoutKind::Advance, dec!(70)), (PayoutKind::Balance, dec!(3.60))]);
    assert_eq!(balance(&app, verified, LedgerAccount::Shopper).await, dec!(0));
    assert_eq!(sent_emails(&app).await.iter().filter(|(to, _)| to == "shopper@example.com").count(), 2);

    // Without a verified price. It was lost first, then someone put it down before checking it.
    let unverified = untracked;
    let id = item(&app, unverified).await;
    let loss = Loss {
        note: "The store's courier lost it.".into(),
    };
    assert_status(&post(&app, &abs_request_loss(unverified), admin, &loss).await, StatusCode::NO_CONTENT);
    assert_eq!(order(&app, &market, unverified).await.parcel.unwrap().status, ParcelStatus::Created);
    assert_status(&post(&app, &abs_parcel_arrival(acme.id, id), &clerk, &Arrival { site_id: annex }).await, StatusCode::NO_CONTENT);
    assert_eq!(order(&app, &market, unverified).await.parcel.unwrap().status, ParcelStatus::DeliveredToWarehouse);
    assert_status(&post(&app, &abs_parcel_check(acme.id, id), &clerk, &fine(annex)).await, StatusCode::NO_CONTENT);
    assert_eq!(order(&app, &market, unverified).await.balance, due(dec!(9.60)));
    assert_eq!(parcels(&app, acme.id, &clerk, ParcelView::Received).await.iter().map(|parcel| parcel.id).collect::<Vec<_>>(), [id]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_heavier_parcel_costs_the_difference() {
    let app = TestApp::new().await;
    let mut market = market(&app).await;
    let catalogue: Catalogue = json(app.get(ABS_CATALOGUE, None).await).await;
    market.offer.package_size_id = catalogue.package_sizes.iter().find(|size| size.max_weight_g >= 5000).unwrap().id;
    let Market { admin, acme, customer, shopper, .. } = &market;
    let depot = warehouse(&app, &market, "Depot").await;
    let (light, slight, heavy) = (ordered(&app, &market).await, ordered(&app, &market).await, ordered(&app, &market).await);
    let difference = async |request: Uuid| history(&app, &market, request).await.difference;
    let start = async |request: Uuid| {
        post(
            &app,
            &abs_difference_payments(request),
            customer,
            &StartDifference {
                locale: common::model::enums::Locale::En,
            },
        )
        .await
    };

    // The parcel must be priced with the dimensions of the offer.
    let mut size = catalogue.package_sizes.iter().find(|size| size.id == market.offer.package_size_id).unwrap().clone();
    size.name_en = "Renamed".into();
    assert_status(&put(&app, ABS_ADMIN_PACKAGE_SIZES, admin, &size).await, StatusCode::NO_CONTENT);
    size.length_mm += 10;
    assert_error(put(&app, ABS_ADMIN_PACKAGE_SIZES, admin, &size).await, StatusCode::CONFLICT, ErrorCode::SizeUsed).await;

    // Whatever Acme charges now.
    let cards: Vec<RateCard> = json(app.get(&abs_admin_rate_cards(acme.id), Some(admin)).await).await;
    let card = cards.into_iter().find(|card| card.details.mode == TransportMode::Air).unwrap();
    let update = UpdateRateCard {
        version: card.version,
        details: rate_card(TransportMode::Air, dec!(15)),
    };
    assert_status(&put(&app, &abs_admin_rate_card(acme.id, card.id), admin, &update).await, StatusCode::NO_CONTENT);

    // Lighter gives nothing back, and less than 1,000 francs is not worth a transfer.
    clear_emails(&app).await;
    assert_status(&check(&app, &market, depot, light, 1500).await, StatusCode::NO_CONTENT);
    assert_eq!(difference(light).await, None);
    assert_status(&check(&app, &market, depot, slight, 2100).await, StatusCode::NO_CONTENT);
    assert_eq!(difference(slight).await, None);
    let absorbed = parcels(&app, acme.id, &acme.owner, ParcelView::Received)
        .await
        .into_iter()
        .find_map(|parcel| parcel.difference)
        .unwrap();
    assert_eq!((absorbed.status, absorbed.euros, absorbed.amount), (DifferenceStatus::Absorbed, dec!(1), dec!(656)));
    // 92% of 20 euros, then of 21. The commission is 8% of 100 euros, less 0.92.
    assert_eq!(balance(&app, light, LedgerAccount::Carrier).await, dec!(-18.40));
    assert_eq!(balance(&app, slight, LedgerAccount::Carrier).await, dec!(-19.32));
    assert_eq!(balance(&app, slight, LedgerAccount::Commission).await, dec!(-7.08));
    let told = sent_emails(&app).await;
    assert_eq!(told.iter().filter(|(to, subject)| to == "ada@example.com" && subject.contains("arrivé")).count(), 2, "{told:?}");

    // A rule that prices no such parcel.
    sqlx::query("UPDATE offer_options SET rate_card = jsonb_set(rate_card, '{rules,0,max_weight_g}', '4000')")
        .execute(&app.services.pool)
        .await
        .unwrap();
    assert_error(check(&app, &market, depot, heavy, 5000).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::NoPrice).await;
    let unchanged = order(&app, &market, heavy).await;
    assert_eq!((unchanged.parcel.unwrap().status, unchanged.balance), (ParcelStatus::Created, None));

    // 3 kg instead of 2. The shopper is paid all the same.
    assert_status(&check(&app, &market, depot, heavy, 3000).await, StatusCode::NO_CONTENT);
    let owed = difference(heavy).await.unwrap().difference;
    assert_eq!((owed.status, owed.euros, owed.amount, owed.currency.as_str()), (DifferenceStatus::Due, dec!(10), dec!(6560), "XOF"));
    assert_eq!(order(&app, &market, heavy).await.balance, due(dec!(9.60)));
    assert_eq!(app.email_count().await, 2);
    let told = [app.next_email().await, app.next_email().await];
    let told = told.iter().find(|email| email.to == "ada@example.com").unwrap();
    assert!(told.subject.contains("supplément") && told.body.contains("560"), "{}", told.body);
    assert_eq!(parcels(&app, acme.id, &acme.owner, ParcelView::ToPay).await.len(), 1);
    let first: PaymentStarted = json(start(heavy).await).await;
    assert_eq!((first.total, first.currency.as_str()), (dec!(6560), "XOF"));
    assert_eq!(json::<PaymentStarted>(start(heavy).await).await, first);

    // Weighed again. What was sent for the first amount goes back.
    assert_status(&check(&app, &market, depot, heavy, 2500).await, StatusCode::NO_CONTENT);
    let receipt = |payment: Uuid| abs_payment_receipt(payment);
    assert_status(&post(&app, &receipt(first.payment_id), admin, &found(dec!(6560))).await, StatusCode::NO_CONTENT);
    let owed = difference(heavy).await.unwrap();
    assert_eq!((owed.difference.status, owed.difference.amount, owed.payment), (DifferenceStatus::Due, dec!(3280), None));
    let second: PaymentStarted = json(start(heavy).await).await;
    assert_status(&declare(&app, &market, heavy, second.payment_id).await, StatusCode::NO_CONTENT);
    assert_error(check(&app, &market, depot, heavy, 3000).await, StatusCode::CONFLICT, ErrorCode::PaymentChecking).await;
    assert_error(start(heavy).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    // Neither the time nor what happens to the shopper matters.
    run(&app, "UPDATE offers SET expires_at = now() - interval '30 days'").await;
    clear_emails(&app).await;
    assert_status(&decide(&app, admin, shopper.id, ShopperStatus::Suspended).await, StatusCode::NO_CONTENT);
    assert_eq!(sent_emails(&app).await.iter().map(|(to, _)| to.as_str()).collect::<Vec<_>>(), ["shopper@example.com"]);
    let transfer = found(dec!(3280));
    assert_status(&post(&app, &receipt(second.payment_id), admin, &transfer).await, StatusCode::NO_CONTENT);
    assert_eq!(difference(heavy).await.unwrap().difference.status, DifferenceStatus::Paid);
    assert_eq!(sent_emails(&app).await.len(), 1);
    // 92% of 25 euros, and 8% of 105.
    assert_eq!(balance(&app, heavy, LedgerAccount::Carrier).await, dec!(-23));
    assert_eq!(balance(&app, heavy, LedgerAccount::Commission).await, dec!(-8.40));

    let again = Receipt { another: true, ..transfer };
    assert_error(post(&app, &receipt(second.payment_id), admin, &again).await, StatusCode::CONFLICT, ErrorCode::ReferenceUsed).await;
    let another = Receipt { another: true, ..found(dec!(3280)) };
    assert_status(&post(&app, &receipt(second.payment_id), admin, &another).await, StatusCode::NO_CONTENT);
    assert_error(start(heavy).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    // Final, even if the parcel is weighed again.
    assert_status(&check(&app, &market, depot, heavy, 3000).await, StatusCode::NO_CONTENT);
    assert_eq!(difference(heavy).await.unwrap().difference.amount, dec!(3280));

    let sent = send_due(&app, &market, heavy).await;
    assert_eq!(
        sent.iter().filter(|(kind, _)| *kind == PayoutKind::Refund).map(|(_, amount)| *amount).collect::<Vec<_>>(),
        [dec!(6560), dec!(3280)]
    );
    for (account, expected) in [(LedgerAccount::Customer, dec!(0)), (LedgerAccount::Shopper, dec!(0)), (LedgerAccount::Cash, dec!(31.40))] {
        assert_eq!(balance(&app, heavy, account).await, expected, "{account:?}");
    }
    let payment = history(&app, &market, heavy).await.payment.unwrap();
    assert!(payment.status == common::model::enums::PaymentStatus::Accepted && payment.id != second.payment_id);
}

/// The customer paid, but there is nothing to pay any more.
#[tokio::test(flavor = "multi_thread")]
async fn money_for_a_difference_that_ended_goes_back() {
    let app = TestApp::new().await;
    let mut market = market(&app).await;
    let catalogue: Catalogue = json(app.get(ABS_CATALOGUE, None).await).await;
    market.offer.package_size_id = catalogue.package_sizes.iter().find(|size| size.max_weight_g >= 5000).unwrap().id;
    let Market { admin, customer, .. } = &market;
    let depot = warehouse(&app, &market, "Depot").await;
    let locale = common::model::enums::Locale::En;
    let owing = async || {
        let request = ordered(&app, &market).await;
        assert_status(&check(&app, &market, depot, request, 3000).await, StatusCode::NO_CONTENT);
        let started: PaymentStarted = json(post(&app, &abs_difference_payments(request), customer, &StartDifference { locale }).await).await;
        (request, started.payment_id)
    };
    let difference = async |request: Uuid| history(&app, &market, request).await.difference;

    // They paid and left the page, then the weight was corrected. They can still tell us.
    let (corrected, payment) = owing().await;
    assert_status(&check(&app, &market, depot, corrected, 2000).await, StatusCode::NO_CONTENT);
    let old = difference(corrected).await.unwrap();
    assert_eq!((old.difference.status, old.difference.amount), (DifferenceStatus::Cancelled, dec!(6560)));
    assert!(old.payment.is_some_and(|old| old.id == payment && old.declarable));
    assert_status(&declare(&app, &market, corrected, payment).await, StatusCode::NO_CONTENT);
    assert!(difference(corrected).await.unwrap().payment.is_some_and(|old| old.id == payment && !old.declarable));
    assert_status(&post(&app, &abs_payment_receipt(payment), admin, &found(dec!(6560))).await, StatusCode::NO_CONTENT);
    assert_eq!(difference(corrected).await, None);

    // The advance was entered late, with less than planned: the balance makes up for it.
    let payouts: Vec<Payout> = json(app.get(&abs_payouts(PayoutStatus::Due), Some(admin)).await).await;
    let advance = payouts.iter().find(|payout| payout.request_id == corrected && payout.kind == PayoutKind::Advance).unwrap();
    let body = PayoutSent {
        amount: dec!(60),
        transaction: "T-2".into(),
    };
    assert_status(&post(&app, &abs_payout_sent(advance.id), admin, &body).await, StatusCode::NO_CONTENT);
    assert_eq!(order(&app, &market, corrected).await.balance, due(dec!(13.60)));

    // Lost while the customer says they paid the extra: nothing is due, and their money goes back.
    let report = async |request: Uuid, kind: ProblemKind| {
        let problem = NewProblem {
            kind,
            note: NOTE.into(),
            site_id: Some(depot),
        };
        let response = post(&app, &abs_parcel_problem(market.acme.id, item(&app, request).await), &market.acme.owner, &problem).await;
        assert_status(&response, StatusCode::NO_CONTENT);
    };
    let (lost, payment) = owing().await;
    assert_status(&declare(&app, &market, lost, payment).await, StatusCode::NO_CONTENT);
    report(lost, ProblemKind::Lost).await;
    assert_eq!(difference(lost).await.unwrap().difference.status, DifferenceStatus::Cancelled);
    assert_status(&post(&app, &abs_payment_receipt(payment), admin, &found(dec!(6560))).await, StatusCode::NO_CONTENT);

    // Damaged after they paid it. If it is fine after all, they owe it again.
    let (damaged, payment) = owing().await;
    assert_status(&post(&app, &abs_payment_receipt(payment), admin, &found(dec!(6560))).await, StatusCode::NO_CONTENT);
    assert_eq!(balance(&app, damaged, LedgerAccount::Carrier).await, dec!(-27.60));
    for _ in 0..2 {
        report(damaged, ProblemKind::Damaged).await;
    }
    assert_eq!(difference(damaged).await, None);
    assert_eq!(balance(&app, damaged, LedgerAccount::Carrier).await, dec!(-18.40));
    assert_eq!(balance(&app, damaged, LedgerAccount::Customer).await, dec!(-10));
    assert_status(&check(&app, &market, depot, damaged, 3000).await, StatusCode::NO_CONTENT);
    let again: PaymentStarted = json(post(&app, &abs_difference_payments(damaged), customer, &StartDifference { locale }).await).await;
    assert_status(&post(&app, &abs_payment_receipt(again.payment_id), admin, &found(dec!(6560))).await, StatusCode::NO_CONTENT);
    assert_eq!(difference(damaged).await.unwrap().difference.status, DifferenceStatus::Paid);

    // A suspended customer's unfinished payment ends, and its money goes back.
    let (request, payment) = owing().await;
    let waive = async || post(&app, &abs_request_waiver(request), admin, &()).await;
    assert_error(waive().await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_status(&declare(&app, &market, request, payment).await, StatusCode::NO_CONTENT);
    let ada: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = 'ada@example.com'").fetch_one(&app.services.pool).await.unwrap();
    assert_status(&put(&app, &abs_suspension(ada), admin, &Suspension { suspended: true }).await, StatusCode::NO_CONTENT);
    assert_status(&post(&app, &abs_payment_receipt(payment), admin, &found(dec!(6560))).await, StatusCode::NO_CONTENT);
    let refunds: Vec<Payout> = json(app.get(&abs_payouts(PayoutStatus::Due), Some(admin)).await).await;
    let refunds = refunds.iter().filter(|payout| payout.kind == PayoutKind::Refund).map(|payout| payout.request_id);
    assert_eq!(refunds.collect::<std::collections::HashSet<_>>(), [corrected, lost, damaged, request].into());

    // They can't pay any more: an admin sees it, and decides that we do.
    let flagged = async || {
        let list: Vec<AdminRequest> = json(app.get(&abs_admin_requests(None, Some(RequestFlag::SuspendedCustomer), 0), Some(admin)).await).await;
        list.into_iter().map(|request| request.id).collect::<Vec<_>>()
    };
    assert_eq!(flagged().await, [request]);
    assert_status(&waive().await, StatusCode::NO_CONTENT);
    assert_error(waive().await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert!(flagged().await.is_empty());
    assert_eq!(balance(&app, request, LedgerAccount::Carrier).await, dec!(-27.60));
    assert_eq!(balance(&app, request, LedgerAccount::Commission).await, dec!(1.20));
}
