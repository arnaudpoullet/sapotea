mod test_utils;

use axum::http::StatusCode;
use common::dal::{shoppers, users};
use common::model::audit::{AuditAction, AuditEntry};
use common::model::carrier::CarrierStatus;
use common::model::enums::{DeliveryMode, Locale, OfferStatus, OrganisationRole, RequestStatus, ShopperStatus, TransportMode};
use common::model::error::ErrorCode;
use common::model::offer::{NewOffer, OwnOffer};
use common::model::payment::StartPayment;
use common::model::pricing::{RateCard, UpdateRateCard};
use common::model::request::{Destination, OpenRequest, RequestHistory};
use common::model::shopper::Suspension;
use common::routes::*;
use rust_decimal::dec;
use server::handlers::requests::expire_due;
use std::time::Duration;
use test_utils::*;
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread")]
async fn a_customer_compares_offers_and_accepts_one() {
    let app = TestApp::new().await;
    let market = market(&app).await;
    let Market {
        admin,
        acme,
        globex,
        customer,
        shopper,
        offer: wanted,
        ..
    } = &market;
    let preferred = CarrierStatus { active: true, preferred: true };
    assert_status(&put(&app, &abs_carrier_status(globex.id), admin, &preferred).await, StatusCode::NO_CONTENT);
    let id = ask(&app, &market).await;

    // Shoppers see what to buy, and nothing about the customer.
    let page = text(app.get(&abs_shopper_requests(shopper.id, None, None), Some(&shopper.owner)).await).await;
    for private in ["Ada", "Lovelace", "ada@example.com", "771234567", "Plateau", "Blue door", "market", "FRSN-"] {
        assert!(!page.contains(private), "{private}: {page}");
    }
    let [open] = &serde_json::from_str::<Vec<OpenRequest>>(&page).unwrap()[..] else {
        panic!("one request")
    };
    assert!(open.id == id && open.city == "Dakar" && open.delivery_mode == DeliveryMode::Home && !open.offered);
    for (store_id, country, count) in [(Some(open.store_id), Some("FR"), 1), (None, None, 1), (None, Some("ES"), 0), (Some(Uuid::new_v4()), None, 0)] {
        let found: Vec<OpenRequest> = json(app.get(&abs_shopper_requests(shopper.id, store_id, country), Some(&shopper.owner)).await).await;
        assert_eq!(found.len(), count, "{store_id:?} {country:?}");
    }

    let make = async |shopper: &Buyer, offer: &NewOffer| post(&app, &abs_shopper_offers(shopper.id, id), &shopper.owner, offer).await;
    for refused in [
        NewOffer {
            price: dec!(80.001),
            ..wanted.clone()
        },
        NewOffer { price: dec!(0), ..wanted.clone() },
        // The small package holds 2 kg.
        NewOffer { weight_g: 2001, ..wanted.clone() },
        NewOffer {
            goods_type_id: Uuid::new_v4(),
            ..wanted.clone()
        },
    ] {
        assert_error(make(shopper, &refused).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidValue).await;
    }
    // Two items at 35 cost 70.
    let too_low = NewOffer { price: dec!(69.99), ..wanted.clone() };
    assert_error(make(shopper, &too_low).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::OfferTooLow).await;
    // Neither the customer nor their associates make an offer for the customer's own request.
    let own = approve(&app, admin, customer.clone()).await;
    let helper = associate(&app, &own, "helper@example.com").await;
    for cookie in [customer, &helper] {
        let made = post(&app, &abs_shopper_offers(own.id, id), cookie, wanted).await;
        assert_error(made, StatusCode::FORBIDDEN, ErrorCode::Forbidden).await;
        let visible: Vec<OpenRequest> = json(app.get(&abs_shopper_requests(own.id, None, None), Some(cookie)).await).await;
        assert_eq!(visible, []);
    }
    // One offer for the whole organisation, even when two members make theirs at once.
    let partner = associate(&app, shopper, "partner@example.com").await;
    sqlx::query("UPDATE organisations SET name = 'Paris Finds' WHERE id = $1")
        .bind(shopper.id)
        .execute(&app.services.pool)
        .await
        .unwrap();
    while app.email_count().await > 0 {
        app.next_email().await;
    }
    let path = abs_shopper_offers(shopper.id, id);
    let (by_owner, by_partner) = tokio::join!(make(shopper, wanted), post(&app, &path, &partner, wanted));
    let mut statuses = [by_owner.status(), by_partner.status()];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::CREATED, StatusCode::CONFLICT]);
    assert_error(make(shopper, wanted).await, StatusCode::CONFLICT, ErrorCode::OfferExists).await;
    assert!(app.next_email().await.subject.contains("Running shoes"));

    // 80 euros for the shopper, and 2 kg by air at 10, by sea at 2, or by air at 12.
    let offers = received(&app, &market, id).await;
    let [offer] = &offers[..] else { panic!("one offer") };
    assert_eq!(offer.shopper, "Paris Finds");
    let options: Vec<_> = offer
        .options
        .iter()
        .map(|option| (option.carrier.as_str(), option.mode, option.total_euros, option.total, (option.lead_days_min, option.lead_days_max)))
        .collect();
    assert_eq!(
        options,
        [
            ("Globex", TransportMode::Air, dec!(104), dec!(68220), (3, 6)),
            ("Acme", TransportMode::Sea, dec!(84), dec!(55100), (31, 47)),
            ("Acme", TransportMode::Air, dec!(100), dec!(65596), (3, 6)),
        ]
    );
    let page = text(app.get(&abs_request_offers(id), Some(customer)).await).await;
    assert!(!page.contains("item_price") && !page.contains("\"price\"") && !page.contains("Lovelace"), "{page}");

    // The price stays what the customer saw.
    let cards: Vec<RateCard> = json(app.get(&abs_admin_rate_cards(acme.id), Some(admin)).await).await;
    let dearer = UpdateRateCard {
        version: cards[0].version,
        details: rate_card(TransportMode::Air, dec!(99)),
    };
    assert_status(&put(&app, &abs_admin_rate_card(acme.id, cards[0].id), admin, &dearer).await, StatusCode::NO_CONTENT);
    assert_eq!(received(&app, &market, id).await, offers);

    // A carrier that stopped is no longer offered.
    let [by_globex, by_sea, by_air] = &offer.options[..] else { panic!("three options") };
    let stopped = CarrierStatus { active: false, preferred: true };
    assert_status(&put(&app, &abs_carrier_status(globex.id), admin, &stopped).await, StatusCode::NO_CONTENT);
    assert_error(pay(&app, &market, id, by_globex.id).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_eq!(received(&app, &market, id).await[0].options, [by_sea.clone(), by_air.clone()]);
    let stranger = post(
        &app,
        &abs_request_payments(id),
        &shopper.owner,
        &StartPayment {
            option_id: by_sea.id,
            locale: Locale::En,
        },
    )
    .await;
    assert_status(&stranger, StatusCode::NOT_FOUND);

    assert_status(&pay(&app, &market, id, by_sea.id).await, StatusCode::NO_CONTENT);
    assert_error(pay(&app, &market, id, by_air.id).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    let history: RequestHistory = json(app.get(&abs_request(id), Some(customer)).await).await;
    assert_eq!(history.request.status, RequestStatus::Paid);
    assert_eq!(received(&app, &market, id).await[0].accepted_option_id, Some(by_sea.id));
    let told: Vec<String> = sent_emails(&app).await.into_iter().map(|(to, _)| to).collect();
    assert_eq!(told, ["ada@example.com", "partner@example.com", "shopper@example.com"]);
    let own: Vec<OwnOffer> = json(app.get(&abs_own_offers(shopper.id), Some(&partner)).await).await;
    assert_eq!((own[0].status, own[0].price), (OfferStatus::Accepted, dec!(80)));
    assert_eq!(json::<Vec<OpenRequest>>(app.get(&abs_shopper_requests(shopper.id, None, None), Some(&shopper.owner)).await).await, []);

    // Once it is paid, the customer can no longer cancel.
    assert_error(post(&app, &abs_request_cancellation(id), customer, &()).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    let invalid = abs_shopper_requests(shopper.id, None, Some("%00"));
    assert_error(app.get(&invalid, Some(&shopper.owner)).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidValue).await;

    // Nobody can price it: no offer.
    let heavy = async |request: Uuid| post(&app, &abs_shopper_offers(shopper.id, request), &shopper.owner, wanted).await;
    sqlx::query("UPDATE rate_rules SET max_weight_g = 1").execute(&app.services.pool).await.unwrap();
    let second = ask(&app, &market).await;
    assert_error(heavy(second).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::NoCarrier).await;
    // A suspended shopper's offers go with them.
    sqlx::query("UPDATE rate_rules SET max_weight_g = NULL").execute(&app.services.pool).await.unwrap();
    assert_status(&heavy(second).await, StatusCode::CREATED);
    let option = received(&app, &market, second).await[0].options[0].id;
    sqlx::query("UPDATE shoppers SET status = 'suspended'").execute(&app.services.pool).await.unwrap();
    assert_eq!(received(&app, &market, second).await, []);
    assert_error(pay(&app, &market, second, option).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn accepting_and_withdrawing_cannot_both_win() {
    let app = TestApp::new().await;
    let market = market(&app).await;
    let Market { shopper, offer: wanted, .. } = &market;
    let rival = approve_shopper(&app, &market.admin, "rival@example.com").await;
    for round in 0..20 {
        let id = ask(&app, &market).await;
        let mut made: Vec<Uuid> = Vec::new();
        for shopper in [shopper, &rival] {
            let created = post(&app, &abs_shopper_offers(shopper.id, id), &shopper.owner, wanted).await;
            made.push(serde_json::from_str(&text(created).await).unwrap());
        }
        let options: Vec<Uuid> = received(&app, &market, id).await.iter().map(|offer| offer.options[0].id).collect();
        let path = abs_shopper_offer(shopper.id, made[0]);
        let (first, second, withdrawn) = tokio::join!(pay(&app, &market, id, options[0]), pay(&app, &market, id, options[1]), delete(&app, &path, &shopper.owner));
        let statuses = [first.status(), second.status(), withdrawn.status()];
        assert!(statuses.iter().all(|status| status.is_success() || *status == StatusCode::CONFLICT), "round {round}: {statuses:?}");
        // Whatever arrived bought one offer at most, never a withdrawn one, and the rest goes back.
        let count = async |sql: &'static str| sqlx::query_scalar::<_, i64>(sql).bind(id).fetch_one(&app.services.pool).await.unwrap();
        let accepted = count("SELECT count(*) FROM offers WHERE request_id = $1 AND status = 'accepted'").await;
        let refunded = count("SELECT count(*) FROM payouts WHERE request_id = $1 AND kind = 'refund'").await;
        let arrived = i64::from(first.status().is_success()) + i64::from(second.status().is_success());
        assert_eq!(accepted + refunded, arrived, "round {round}: {statuses:?}");
        assert_eq!(status(&app, &market, id).await == RequestStatus::Paid, accepted == 1, "round {round}: {statuses:?}");
        let own: Vec<OwnOffer> = json(app.get(&abs_own_offers(shopper.id), Some(&shopper.owner)).await).await;
        let withdrawn_offer = own.iter().find(|offer| offer.id == made[0]).unwrap().status;
        assert_eq!(withdrawn_offer == OfferStatus::Withdrawn, withdrawn.status().is_success(), "round {round}: {statuses:?}");
        run(&app, "UPDATE requests SET status = 'cancelled' WHERE status = 'open'").await;
    }
    // Any member may withdraw, and then make another offer. Other organisations may not touch it.
    let partner = associate(&app, shopper, "partner@example.com").await;
    let id = ask(&app, &market).await;
    for _ in 0..2 {
        let created = post(&app, &abs_shopper_offers(shopper.id, id), &shopper.owner, wanted).await;
        let offer: Uuid = serde_json::from_str(&text(created).await).unwrap();
        assert_status(&delete(&app, &abs_shopper_offer(shopper.id, offer), &rival.owner).await, StatusCode::FORBIDDEN);
        assert_status(&delete(&app, &abs_shopper_offer(rival.id, offer), &rival.owner).await, StatusCode::NOT_FOUND);
        assert_status(&delete(&app, &abs_shopper_offer(shopper.id, offer), &partner).await, StatusCode::NO_CONTENT);
    }
    assert_eq!(received(&app, &market, id).await, []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_suspended_shopper_keeps_no_offer() {
    let app = TestApp::new().await;
    let market = market(&app).await;
    let Market { admin, customer, shopper, .. } = &market;
    let rival = approve_shopper(&app, admin, "rival@example.com").await;
    let decide = async |status: ShopperStatus| decide(&app, admin, shopper.id, status).await;
    let offer = async |shopper: &Buyer, request: Uuid| offer(&app, &market, shopper, request).await;
    let (won, by_rival, waiting) = (ask(&app, &market).await, ask(&app, &market).await, ask(&app, &market).await);
    offer(&rival, by_rival).await;
    for request in [won, waiting] {
        offer(shopper, request).await;
    }
    for request in [won, by_rival] {
        let option = received(&app, &market, request).await[0].options[0].id;
        assert_status(&pay(&app, &market, request, option).await, StatusCode::NO_CONTENT);
    }
    clear_emails(&app).await;
    assert_status(&decide(ShopperStatus::Suspended).await, StatusCode::NO_CONTENT);
    let statuses = [status(&app, &market, won).await, status(&app, &market, by_rival).await, status(&app, &market, waiting).await];
    assert_eq!(statuses, [RequestStatus::Refunded, RequestStatus::Paid, RequestStatus::Open]);
    let told = sent_emails(&app).await;
    assert_eq!(told.iter().filter(|(to, subject)| to == "ada@example.com" && subject.contains("remboursons")).count(), 1, "{told:?}");
    // The offers don't come back when the shopper does.
    assert_status(&decide(ShopperStatus::Approved).await, StatusCode::NO_CONTENT);
    assert_eq!(received(&app, &market, waiting).await, []);

    // A suspended shopper never keeps an offer that is paid at the same moment.
    for round in 0..20 {
        let request = ask(&app, &market).await;
        offer(shopper, request).await;
        let option = received(&app, &market, request).await[0].options[0].id;
        let (paid, suspended) = tokio::join!(pay(&app, &market, request, option), decide(ShopperStatus::Suspended));
        assert_status(&suspended, StatusCode::NO_CONTENT);
        assert!([StatusCode::NO_CONTENT, StatusCode::CONFLICT].contains(&paid.status()), "round {round}: {}", paid.status());
        let after = status(&app, &market, request).await;
        assert!([RequestStatus::Open, RequestStatus::Refunded].contains(&after), "round {round}: {after:?}");
        if after == RequestStatus::Open {
            assert_status(&post(&app, &abs_request_cancellation(request), customer, &()).await, StatusCode::NO_CONTENT);
        }
        assert_status(&decide(ShopperStatus::Approved).await, StatusCode::NO_CONTENT);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_offer_is_worth_nothing_where_its_carrier_no_longer_delivers() {
    let app = TestApp::new().await;
    let mut market = market(&app).await;
    let run = async |sql: &'static str| sqlx::query(sql).execute(&app.services.pool).await.unwrap();
    let kiosk = pickup_point(&app, &market.admin, &market.globex, market.dakar).await;
    serve(&app, &market.admin, &market.globex, market.dakar, DeliveryMode::PickupPoint).await;
    let at_home = ask(&app, &market).await;
    market.request.destination = Destination::PickupPoint(kiosk);
    let collected = ask(&app, &market).await;
    for request in [at_home, collected] {
        assert_status(
            &post(&app, &abs_shopper_offers(market.shopper.id, request), &market.shopper.owner, &market.offer).await,
            StatusCode::CREATED,
        );
    }
    let carriers = async |request: Uuid| {
        let offers = received(&app, &market, request).await;
        offers.iter().flat_map(|offer| &offer.options).map(|option| (option.carrier.clone(), option.id)).collect::<Vec<_>>()
    };
    let (home, point) = (carriers(at_home).await, carriers(collected).await);
    assert_eq!((home.len(), point.len()), (3, 1));

    // Acme no longer delivers homes there, and the pickup point has closed.
    run("DELETE FROM delivery_zones z USING organisations o WHERE o.id = z.organisation_id AND o.name = 'Acme'").await;
    run("UPDATE sites SET status = 'inactive' WHERE kind = 'pickup_point'").await;
    let left = carriers(at_home).await;
    assert_eq!((left.len(), left[0].0.as_str()), (1, "Globex"));
    assert_eq!(carriers(collected).await, []);
    let acme = home.iter().find(|(carrier, _)| carrier == "Acme").unwrap().1;
    assert_error(pay(&app, &market, at_home, acme).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_error(pay(&app, &market, collected, point[0].1).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_status(&pay(&app, &market, at_home, left[0].1).await, StatusCode::NO_CONTENT);
    // What was accepted stays.
    run("DELETE FROM delivery_zones").await;
    assert_eq!(carriers(at_home).await, left);
}

#[tokio::test(flavor = "multi_thread")]
async fn offers_last_while_the_shopper_has_an_active_member() {
    let app = TestApp::new().await;
    let market = market(&app).await;
    let Market {
        admin,
        customer,
        shopper,
        offer: wanted,
        ..
    } = &market;
    let partner = associate(&app, shopper, "partner@example.com").await;
    let (owner_id, partner_id) = (user_id(&app, "shopper@example.com").await, user_id(&app, "partner@example.com").await);
    let suspend = async |user: Uuid, suspended: bool| put(&app, &abs_suspension(user), admin, &Suspension { suspended }).await;
    let status = async |request: Uuid| status(&app, &market, request).await;
    let offer = async |cookie: &str, request: Uuid| post(&app, &abs_shopper_offers(shopper.id, request), cookie, wanted).await;
    let accept_first = async |request: Uuid| {
        let option = received(&app, &market, request).await[0].options[0].id;
        pay(&app, &market, request, option).await
    };
    let (won, waiting) = (ask(&app, &market).await, ask(&app, &market).await);
    for request in [won, waiting] {
        assert_status(&offer(&shopper.owner, request).await, StatusCode::CREATED);
    }

    // The owner is locked out at once. The associate carries on, and is the only one told.
    assert_status(&suspend(owner_id, true).await, StatusCode::NO_CONTENT);
    assert_error(suspend(owner_id, true).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_status(&app.get(&abs_own_offers(shopper.id), Some(&shopper.owner)).await, StatusCode::UNAUTHORIZED);
    while app.email_count().await > 0 {
        app.next_email().await;
    }
    assert_status(&accept_first(won).await, StatusCode::NO_CONTENT);
    let told: Vec<String> = sent_emails(&app).await.into_iter().map(|(to, _)| to).collect();
    assert_eq!(told, ["ada@example.com", "partner@example.com"]);

    // Without anyone left, every offer goes, and what they had not bought is refunded.
    assert_status(&suspend(partner_id, true).await, StatusCode::NO_CONTENT);
    assert_eq!((status(won).await, received(&app, &market, waiting).await), (RequestStatus::Refunded, vec![]));
    let email = app.next_email().await;
    assert!(email.to == "ada@example.com" && email.subject.contains("remboursons"), "{email:?}");
    // Back again, they make new ones. The old ones are gone.
    for user in [owner_id, partner_id] {
        assert_status(&suspend(user, false).await, StatusCode::NO_CONTENT);
    }
    let won = waiting;
    assert_eq!(received(&app, &market, won).await, []);
    assert_status(&offer(&shopper.owner, won).await, StatusCode::CREATED);

    let admin_id = user_id(&app, "admin@example.com").await;
    assert_error(suspend(admin_id, true).await, StatusCode::FORBIDDEN, ErrorCode::Forbidden).await;
    assert_status(&suspend(Uuid::new_v4(), true).await, StatusCode::NOT_FOUND);
    let by_other = put(&app, &abs_suspension(partner_id), &shopper.owner, &Suspension { suspended: true }).await;
    assert_status(&by_other, StatusCode::FORBIDDEN);
    let log: Vec<AuditEntry> = json(app.get(&abs_audit(0, None), Some(admin)).await).await;
    assert!(
        log[0].action == AuditAction::AccountRestored && log[0].subject.is_some() && log[2].action == AuditAction::AccountSuspended,
        "{log:?}"
    );

    // Someone suspended while they join does not count as active.
    let invitation = invite_as("late@example.com", &[OrganisationRole::Associate]);
    assert_status(&post(&app, &abs_invitations(shopper.id), &shopper.owner, &invitation).await, StatusCode::ACCEPTED);
    let late = user(&app, "late@example.com").await;
    let (late_id, invitation) = (user_id(&app, "late@example.com").await, me(&app, &late).await.invitations[0].id);
    let mut suspending = app.services.pool.begin().await.unwrap();
    users::lock_standing(&mut *suspending, late_id).await.unwrap();
    users::set_suspended(&mut *suspending, late_id, true).await.unwrap();
    let path = abs_accept_invitation(invitation);
    let (joined, ()) = tokio::join!(post(&app, &path, &late, &()), async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        suspending.commit().await.unwrap();
    });
    assert_error(joined, StatusCode::FORBIDDEN, ErrorCode::AccountSuspended).await;
    assert!(!shoppers::active_members(&app.services.pool, shopper.id).await.unwrap().contains(&late_id));

    // A suspended customer cannot start to pay.
    let customer_id = user_id(&app, "ada@example.com").await;
    let option = received(&app, &market, won).await[0].options[0].id;
    let mut suspending = app.services.pool.begin().await.unwrap();
    users::lock_standing(&mut *suspending, customer_id).await.unwrap();
    users::set_suspended(&mut *suspending, customer_id, true).await.unwrap();
    let (accepted, ()) = tokio::join!(pay(&app, &market, won, option), async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        suspending.commit().await.unwrap();
    });
    assert_error(accepted, StatusCode::FORBIDDEN, ErrorCode::AccountSuspended).await;
    assert_status(&suspend(customer_id, false).await, StatusCode::NO_CONTENT);

    // A suspended customer is told nothing, and shoppers waste no time on what they asked for.
    let (answered, asked) = (ask(&app, &market).await, ask(&app, &market).await);
    assert_status(&offer(&shopper.owner, answered).await, StatusCode::CREATED);
    while app.email_count().await > 0 {
        app.next_email().await;
    }
    assert_status(&suspend(customer_id, true).await, StatusCode::NO_CONTENT);
    let open: Vec<OpenRequest> = json(app.get(&abs_shopper_requests(shopper.id, None, None), Some(&shopper.owner)).await).await;
    assert_eq!(open, []);
    assert_error(offer(&shopper.owner, asked).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_status(&decide(&app, admin, shopper.id, ShopperStatus::Suspended).await, StatusCode::NO_CONTENT);
    sqlx::query("UPDATE requests SET open_until = now() WHERE id = $1")
        .bind(asked)
        .execute(&app.services.pool)
        .await
        .unwrap();
    expire_due(&app.services).await.unwrap();
    assert_eq!((app.email_count().await, app.next_email().await.to.as_str()), (1, "shopper@example.com"));
    assert_status(&decide(&app, admin, shopper.id, ShopperStatus::Approved).await, StatusCode::NO_CONTENT);
    assert_status(&suspend(customer_id, false).await, StatusCode::NO_CONTENT);
    for request in [won, answered] {
        assert_status(&post(&app, &abs_request_cancellation(request), customer, &()).await, StatusCode::NO_CONTENT);
    }

    // Removing a member waits for whoever is changing the shopper.
    let mut changing = app.services.pool.begin().await.unwrap();
    assert!(shoppers::lock(&mut *changing, shopper.id).await.unwrap());
    let path = abs_member(shopper.id, partner_id);
    let removal = tokio::time::timeout(Duration::from_millis(300), delete(&app, &path, &shopper.owner)).await;
    assert!(removal.is_err(), "{removal:?}");
    changing.rollback().await.unwrap();

    // No offer survives when the last two leave at once, whatever else happens meanwhile.
    for round in 0..15 {
        let request = ask(&app, &market).await;
        let first = round % 3 == 0;
        if !first {
            assert_status(&offer(&shopper.owner, request).await, StatusCode::CREATED);
        }
        let option = async || received(&app, &market, request).await.first().map(|offer| offer.options[0].id);
        let meanwhile = async {
            match option().await {
                Some(option) => pay(&app, &market, request, option).await.status(),
                None => offer(&partner, request).await.status(),
            }
        };
        // The owner removes the associate, or an admin suspends both.
        let member = abs_member(shopper.id, partner_id);
        let last = async {
            if round % 2 == 0 {
                suspend(partner_id, true).await
            } else {
                delete(&app, &member, &shopper.owner).await
            }
        };
        let (owner_out, partner_out, other) = tokio::join!(suspend(owner_id, true), last, meanwhile);
        assert_status(&owner_out, StatusCode::NO_CONTENT);
        assert!(!other.is_server_error() && !partner_out.status().is_server_error(), "round {round}: {other} {}", partner_out.status());
        let removed_too_late = partner_out.status() == StatusCode::UNAUTHORIZED;
        if removed_too_late {
            assert_status(&suspend(partner_id, true).await, StatusCode::NO_CONTENT);
        }
        let after = status(request).await;
        assert!([RequestStatus::Open, RequestStatus::Refunded].contains(&after), "round {round}: {after:?}");
        let live: i64 = sqlx::query_scalar("SELECT count(*) FROM offers WHERE request_id = $1 AND status IN ('live', 'reserved')")
            .bind(request)
            .fetch_one(&app.services.pool)
            .await
            .unwrap();
        assert_eq!(live, 0, "round {round}");
        if after == RequestStatus::Open {
            assert_status(&post(&app, &abs_request_cancellation(request), customer, &()).await, StatusCode::NO_CONTENT);
        }
        sqlx::query("UPDATE users SET suspended_at = NULL").execute(&app.services.pool).await.unwrap();
        sqlx::query("INSERT INTO memberships (organisation_id, user_id, roles, all_sites) VALUES ($1, $2, '{associate}', true) ON CONFLICT DO NOTHING")
            .bind(shopper.id)
            .bind(partner_id)
            .execute(&app.services.pool)
            .await
            .unwrap();
    }
}
