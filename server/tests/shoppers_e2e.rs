mod test_utils;

use axum::http::StatusCode;
use common::model::audit::{AuditAction, AuditEntry};
use common::model::auth::UpdatePhoneRequest;
use common::model::carrier::CarrierStatus;
use common::model::enums::OrganisationKind;
use common::model::enums::OrganisationRole::{Associate, Courier, Owner};
use common::model::enums::ShopperStatus::{self, *};
use common::model::enums::TransportMode;
use common::model::error::ErrorCode;
use common::model::organisation::{BackofficeMe, OrganisationSummary};
use common::model::shopper::{Shopper, ShopperApplication, ShopperDecision};
use common::routes::*;
use rust_decimal::dec;
use test_utils::*;

#[tokio::test(flavor = "multi_thread")]
async fn only_an_approved_shopper_can_work() {
    let app = TestApp::new().await;
    let admin = admin(&app).await;
    let ada = user(&app, "ada@example.com").await;
    let application = ShopperApplication {
        country: "FR".into(),
        presentation: "I live near the shops.".into(),
    };
    let apply = async |application: &ShopperApplication| post(&app, ABS_SHOPPER_APPLICATION, &ada, application).await;

    sqlx::query("UPDATE users SET phone = NULL").execute(&app.services.pool).await.unwrap();
    assert_error(apply(&application).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::PhoneRequired).await;
    let phone = UpdatePhoneRequest { phone: "+33612345678".into() };
    assert_status(&put(&app, ABS_PHONE, &ada, &phone).await, StatusCode::NO_CONTENT);
    for refused in [
        ShopperApplication {
            country: "F\0".into(),
            ..application.clone()
        },
        // Goods are not bought there.
        ShopperApplication {
            country: "SN".into(),
            ..application.clone()
        },
        ShopperApplication {
            presentation: " ".into(),
            ..application.clone()
        },
    ] {
        assert_error(apply(&refused).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidValue).await;
    }
    let own = async || me(&app, &ada).await.own_shopper().and_then(|membership| membership.shopper);
    assert_eq!(own().await, None);
    // Sent twice, it makes one organisation.
    let (first, second) = tokio::join!(apply(&application), apply(&application));
    for response in [first, second] {
        assert_status(&response, StatusCode::NO_CONTENT);
    }
    let BackofficeMe { memberships, .. } = me(&app, &ada).await;
    let [membership] = &memberships[..] else { panic!("one organisation: {memberships:?}") };
    assert_eq!(
        (membership.organisation_name.as_str(), membership.kind, membership.shopper),
        ("Ada", OrganisationKind::Shopper, Some(Pending))
    );
    assert_eq!(membership.access, access(&[Owner]));

    let list: Vec<Shopper> = json(app.get(ABS_ADMIN_SHOPPERS, Some(&admin)).await).await;
    let [shopper] = &list[..] else { panic!("one shopper") };
    assert_eq!((shopper.name.as_str(), &shopper.application, shopper.status), ("Ada", &application, Pending));
    let [person] = &shopper.members[..] else { panic!("one member") };
    assert_eq!(
        (person.name.as_str(), person.email.as_str(), person.owner, person.suspended),
        ("Ada Lovelace", "ada@example.com", true, false)
    );
    let id = shopper.organisation_id;
    let decide = async |cookie: &str, status: ShopperStatus| {
        let decision = ShopperDecision {
            status,
            application: application.clone(),
        };
        put(&app, &abs_shopper_status(id), cookie, &decision).await
    };
    let requests = abs_shopper_requests(id, None, None);
    let work = async || app.get(&requests, Some(&ada)).await.status();

    assert_status(&decide(&ada, Approved).await, StatusCode::FORBIDDEN);
    assert_eq!(work().await, StatusCode::FORBIDDEN);
    assert_status(&decide(&admin, Rejected).await, StatusCode::NO_CONTENT);
    assert_eq!(work().await, StatusCode::FORBIDDEN);
    // Someone rejected may try again.
    assert_status(&apply(&application).await, StatusCode::NO_CONTENT);
    // The admin approves what they read, not what replaced it meanwhile.
    let changed = ShopperApplication {
        presentation: "Something else.".into(),
        ..application.clone()
    };
    assert_status(&apply(&changed).await, StatusCode::NO_CONTENT);
    assert_error(decide(&admin, Approved).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_status(&apply(&application).await, StatusCode::NO_CONTENT);
    // Nobody sends invitations in Sapotea's name before an admin knows them.
    let invited = post(&app, &abs_invitations(id), &ada, &invite_as("helper@example.com", &[Associate])).await;
    assert_error(invited, StatusCode::FORBIDDEN, ErrorCode::Forbidden).await;
    assert_status(&decide(&admin, Approved).await, StatusCode::NO_CONTENT);
    // An associate needs no approval of their own.
    let buyer = Buyer { id, owner: ada.clone() };
    let helper = associate(&app, &buyer, "helper@example.com").await;
    let help = async || app.get(&requests, Some(&helper)).await.status();
    assert_eq!((work().await, help().await), (StatusCode::OK, StatusCode::OK));
    let stranger = approve_shopper(&app, &admin, "stranger@example.com").await;
    assert_status(&app.get(&requests, Some(&stranger.owner)).await, StatusCode::FORBIDDEN);
    // Only the owner runs the team. A former associate is out at once.
    assert_status(&post(&app, &abs_invitations(id), &helper, &invite_as("x@example.com", &[Associate])).await, StatusCode::FORBIDDEN);
    assert_status(&delete(&app, &abs_member(id, user_id(&app, "helper@example.com").await), &ada).await, StatusCode::NO_CONTENT);
    assert_eq!(help().await, StatusCode::FORBIDDEN);
    assert_error(decide(&admin, Rejected).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    // It takes effect at once, and applying again does not lift it.
    assert_status(&decide(&admin, Suspended).await, StatusCode::NO_CONTENT);
    assert_eq!(work().await, StatusCode::FORBIDDEN);
    assert_error(apply(&application).await, StatusCode::FORBIDDEN, ErrorCode::Forbidden).await;
    assert_eq!(own().await, Some(Suspended));

    let log: Vec<AuditEntry> = json(app.get(&abs_audit(0, Some(id)), Some(&admin)).await).await;
    let decisions = [AuditAction::ShopperSuspended, AuditAction::ShopperApproved, AuditAction::ShopperRejected];
    let logged: Vec<_> = log.iter().map(|entry| entry.action).filter(|action| decisions.contains(action)).collect();
    assert_eq!((logged, log[0].organisation.as_deref()), (decisions.to_vec(), Some("Ada")));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shopper_is_not_a_carrier() {
    let app = TestApp::new().await;
    let Carriers { admin, acme, globex, dakar } = carriers(&app).await;
    // A carrier's owner may shop too, and keeps their carrier.
    let shopper = approve(&app, &admin, acme.owner.clone()).await;
    let mine = me(&app, &acme.owner).await.memberships;
    let kinds: Vec<_> = mine.iter().map(|membership| (membership.organisation_id, membership.kind)).collect();
    assert!(
        kinds.contains(&(acme.id, OrganisationKind::Carrier)) && kinds.contains(&(shopper.id, OrganisationKind::Shopper)),
        "{kinds:?}"
    );

    let list: Vec<OrganisationSummary> = json(app.get(ABS_ADMIN_ORGANISATIONS, Some(&admin)).await).await;
    assert_eq!(list.iter().map(|listed| listed.id).collect::<Vec<_>>(), [acme.id, globex.id]);
    let kiosk = pickup_point(&app, &admin, &acme, dakar).await;
    let status = CarrierStatus { active: true, preferred: false };
    assert_status(&put(&app, &abs_carrier_status(shopper.id), &admin, &status).await, StatusCode::NOT_FOUND);
    assert_status(&put(&app, &abs_carrier_site(shopper.id, kiosk), &admin, &()).await, StatusCode::NOT_FOUND);
    let card = post(&app, &abs_admin_rate_cards(shopper.id), &admin, &rate_card(TransportMode::Air, dec!(10))).await;
    assert_status(&card, StatusCode::UNPROCESSABLE_ENTITY);
    // Their pages do not mix either, even for someone who owns both.
    for path in [
        abs_delivery_zones(shopper.id),
        abs_sites(shopper.id),
        abs_rate_cards(shopper.id),
        abs_shopper_requests(acme.id, None, None),
        abs_own_offers(acme.id),
    ] {
        assert_status(&app.get(&path, Some(&acme.owner)).await, StatusCode::FORBIDDEN);
    }
    for (organisation, role) in [(shopper.id, Courier), (acme.id, Associate)] {
        let invited = post(&app, &abs_invitations(organisation), &acme.owner, &invite_as("x@example.com", &[role])).await;
        assert_error(invited, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidValue).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn public_names_are_unique_and_never_come_from_an_address() {
    let app = TestApp::new().await;
    let mut people = Vec::new();
    for email in ["a@example.com", "b@example.com", "jean.dupont75@example.com", "marie75@example.com", "c@example.com"] {
        people.push(user(&app, email).await);
    }
    // What a social login without a first name leaves.
    let unnamed = "UPDATE users SET first_name = split_part(email, '@', 1) WHERE email LIKE '%75@example.com'";
    sqlx::query(unnamed).execute(&app.services.pool).await.unwrap();
    sqlx::query("UPDATE users SET first_name = 'ADA' WHERE email = 'c@example.com'")
        .execute(&app.services.pool)
        .await
        .unwrap();
    let application = ShopperApplication {
        country: "FR".into(),
        presentation: "I live near the shops.".into(),
    };
    let apply = async |owner: &str| {
        assert_status(&post(&app, ABS_SHOPPER_APPLICATION, owner, &application).await, StatusCode::NO_CONTENT);
        me(&app, owner).await.memberships[0].organisation_name.clone()
    };
    let (first, second) = tokio::join!(apply(&people[0]), apply(&people[1]));
    let mut names = [first, second];
    names.sort();
    assert_eq!(names, ["Ada", "Ada 2"]);
    let (first, second) = tokio::join!(apply(&people[2]), apply(&people[3]));
    let mut names = [first, second];
    names.sort();
    assert_eq!(names, ["Shopper 1", "Shopper 2"]);
    assert_eq!(apply(&people[4]).await, "ADA 3");
    // Correcting an application keeps the name.
    assert_eq!(apply(&people[4]).await, "ADA 3");
}
