mod test_utils;

use axum::http::StatusCode;
use common::dal::pricing::current_card;
use common::model::enums::OrganisationRole::{Courier, Finance};
use common::model::enums::{DeliveryMode, RateMethod, SurchargeKind, TransportMode};
use common::model::error::ErrorCode;
use common::model::pricing::{Catalogue, GoodsType, RateCard, RateCardDetails, RateRule, Surcharge, UpdateRateCard};
use common::routes::*;
use rust_decimal::dec;
use test_utils::*;
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread")]
async fn an_admin_sets_prices_that_the_carrier_can_read() {
    let app = TestApp::new().await;
    let Carriers { admin, acme, globex, dakar } = carriers(&app).await;
    let cards = async |cookie: &str| json::<Vec<RateCard>>(app.get(&abs_rate_cards(acme.id), Some(cookie)).await).await;
    let air = RateCardDetails {
        surcharges: vec![Surcharge {
            name: "Home delivery".into(),
            kind: SurchargeKind::Fixed,
            amount: dec!(5.50),
            delivery_mode: Some(DeliveryMode::Home),
            city_id: Some(dakar),
        }],
        ..rate_card(TransportMode::Air, dec!(10))
    };
    let sea = rate_card(TransportMode::Sea, dec!(2));
    for card in [&air, &sea] {
        assert_status(&post(&app, &abs_admin_rate_cards(acme.id), &admin, card).await, StatusCode::CREATED);
    }
    let saved = cards(&acme.owner).await;
    assert_eq!(saved.iter().map(|card| &card.details).collect::<Vec<_>>(), [&air, &sea]);

    // Two admins edit the same card: the second must look again.
    let edit = UpdateRateCard {
        version: saved[0].version,
        details: rate_card(TransportMode::Air, dec!(11)),
    };
    let path = abs_admin_rate_card(acme.id, saved[0].id);
    assert_status(&put(&app, &path, &admin, &edit).await, StatusCode::NO_CONTENT);
    assert_error(put(&app, &path, &admin, &edit).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_eq!(cards(&acme.owner).await[0].details, edit.details);
    assert_status(&put(&app, &abs_admin_rate_card(globex.id, saved[0].id), &admin, &edit).await, StatusCode::NOT_FOUND);

    // Of the valid cards, the one that started last applies.
    let newer = RateCardDetails {
        valid_from: 1_000,
        ..rate_card(TransportMode::Air, dec!(12))
    };
    let future = RateCardDetails {
        valid_from: 4_000_000_000,
        ..rate_card(TransportMode::Air, dec!(13))
    };
    let ended = RateCardDetails {
        valid_from: 2_000,
        valid_until: Some(3_000),
        ..rate_card(TransportMode::Air, dec!(14))
    };
    for card in [&newer, &future, &ended] {
        assert_status(&post(&app, &abs_admin_rate_cards(acme.id), &admin, card).await, StatusCode::CREATED);
    }
    let mut connection = app.services.pool.acquire().await.unwrap();
    let current = current_card(&mut connection, acme.id, "FR", "SN", TransportMode::Air).await.unwrap().unwrap();
    assert_eq!(current.details, newer);
    assert_eq!(current_card(&mut connection, globex.id, "FR", "SN", TransportMode::Air).await.unwrap(), None);
    drop(connection);

    let rule = &air.rules[0];
    let with_rule = |rule: RateRule| RateCardDetails { rules: vec![rule], ..air.clone() };
    for refused in [
        RateCardDetails {
            currency: "XOF".into(),
            ..air.clone()
        },
        RateCardDetails { rules: Vec::new(), ..air.clone() },
        RateCardDetails { origin: "SN".into(), ..air.clone() },
        with_rule(RateRule {
            method: RateMethod::GreaterWeight,
            ..rule.clone()
        }),
        with_rule(RateRule { price: dec!(10.005), ..rule.clone() }),
        with_rule(RateRule {
            goods_type_id: Some(Uuid::new_v4()),
            ..rule.clone()
        }),
    ] {
        assert_error(
            post(&app, &abs_admin_rate_cards(acme.id), &admin, &refused).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            ErrorCode::InvalidValue,
        )
        .await;
    }

    for (email, role, expected) in [("money@example.com", Finance, StatusCode::OK), ("courier@example.com", Courier, StatusCode::FORBIDDEN)] {
        assert_status(&post(&app, &abs_invitations(acme.id), &acme.owner, &invite_as(email, &[role])).await, StatusCode::ACCEPTED);
        let member = user(&app, email).await;
        accept_only_invitation(&app, &member).await;
        assert_status(&app.get(&abs_rate_cards(acme.id), Some(&member)).await, expected);
    }
    assert_status(&app.get(&abs_rate_cards(acme.id), Some(&globex.owner)).await, StatusCode::FORBIDDEN);
    assert_status(&post(&app, &abs_admin_rate_cards(acme.id), &acme.owner, &air).await, StatusCode::FORBIDDEN);

    // The shared lists start filled, and an admin changes them.
    let catalogue = async || json::<Catalogue>(app.get(ABS_CATALOGUE, None).await).await;
    let initial = catalogue().await;
    assert_eq!((initial.goods_types.len(), initial.package_sizes.len()), (6, 4));
    let retired = GoodsType {
        active: false,
        name_en: "Shoes".into(),
        ..initial.goods_types[0].clone()
    };
    assert_status(&put(&app, ABS_ADMIN_GOODS_TYPES, &admin, &retired).await, StatusCode::NO_CONTENT);
    assert!(catalogue().await.goods_types.contains(&retired));
    let mut flat = initial.package_sizes[0].clone();
    flat.height_mm = 0;
    assert_status(&put(&app, ABS_ADMIN_PACKAGE_SIZES, &admin, &flat).await, StatusCode::UNPROCESSABLE_ENTITY);
    flat.height_mm = 50;
    assert_status(&put(&app, ABS_ADMIN_PACKAGE_SIZES, &admin, &flat).await, StatusCode::NO_CONTENT);
    assert!(catalogue().await.package_sizes.contains(&flat));

    // An offer never mixes two versions: the card cannot change while it is being read.
    let mut reading = app.services.pool.begin().await.unwrap();
    let card = current_card(&mut reading, acme.id, "FR", "SN", TransportMode::Air).await.unwrap().unwrap();
    let change = sqlx::query("SELECT id FROM rate_cards WHERE id = $1 FOR UPDATE NOWAIT").bind(card.id);
    assert!(change.execute(&app.services.pool).await.is_err());
}
