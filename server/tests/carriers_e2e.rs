mod test_utils;

use axum::http::StatusCode;
use common::dal::carriers::serving;
use common::model::carrier::{CarrierStatus, DeliveryZone};
use common::model::enums::OrganisationRole::{Finance, Operations};
use common::model::enums::{DeliveryMode, SiteKind};
use common::model::error::ErrorCode;
use common::model::organisation::OrganisationSummary;
use common::model::site::Active;
use common::routes::*;
use test_utils::*;
use uuid::Uuid;

fn zone(city_id: Uuid, mode: DeliveryMode, lead_days_min: i32, lead_days_max: i32) -> DeliveryZone {
    DeliveryZone {
        city_id,
        mode,
        lead_days_min,
        lead_days_max,
    }
}

async fn offered(app: &TestApp, city: Uuid, mode: DeliveryMode, point: Option<Uuid>) -> Vec<(String, i32, i32)> {
    let options = serving(&app.services.pool, city, mode, point).await.unwrap();
    options.into_iter().map(|option| (option.name, option.lead_days_min, option.lead_days_max)).collect()
}

async fn activate(app: &TestApp, admin: &str, carrier: Uuid, preferred: bool) {
    let status = CarrierStatus { active: true, preferred };
    assert_status(&put(app, &abs_carrier_status(carrier), admin, &status).await, StatusCode::NO_CONTENT);
}

#[tokio::test(flavor = "multi_thread")]
async fn customers_are_only_offered_carriers_that_serve_them() {
    use DeliveryMode::{Home, PickupPoint};
    let app = TestApp::new().await;
    let Carriers { admin, acme, globex, dakar } = carriers(&app).await;
    let acme_zones = [zone(dakar, Home, 5, 8)];
    let globex_zones = [zone(dakar, Home, 3, 4), zone(dakar, PickupPoint, 2, 2)];
    for (carrier, zones) in [(&acme, &acme_zones[..]), (&globex, &globex_zones)] {
        for zone in zones {
            assert_status(&post(&app, &abs_delivery_zones(carrier.id), &carrier.owner, zone).await, StatusCode::NO_CONTENT);
        }
    }
    assert!(offered(&app, dakar, Home, None).await.is_empty());

    activate(&app, &admin, acme.id, false).await;
    activate(&app, &admin, globex.id, true).await;
    assert_eq!(offered(&app, dakar, Home, None).await, [("Globex".into(), 3, 4), ("Acme".into(), 5, 8)]);
    let list: Vec<OrganisationSummary> = json(app.get(ABS_ADMIN_ORGANISATIONS, Some(&admin)).await).await;
    assert_eq!(list.iter().map(|carrier| (carrier.active, carrier.preferred)).collect::<Vec<_>>(), [(true, false), (true, true)]);

    // Collecting takes an open pickup point.
    let kiosk_details = site(SiteKind::PickupPoint, "Kiosk", dakar);
    let suggestion = post(&app, &abs_sites(globex.id), &globex.owner, &kiosk_details).await;
    let kiosk: Uuid = serde_json::from_str(&text(suggestion).await).unwrap();
    assert!(offered(&app, dakar, PickupPoint, Some(kiosk)).await.is_empty());
    assert_status(&put(&app, &abs_site_approval(kiosk), &admin, &kiosk_details).await, StatusCode::NO_CONTENT);
    assert_eq!(offered(&app, dakar, PickupPoint, Some(kiosk)).await, [("Globex".into(), 2, 2)]);
    // Another pickup point is not theirs.
    assert!(offered(&app, dakar, PickupPoint, Some(Uuid::new_v4())).await.is_empty());
    assert_status(&put(&app, &abs_admin_site_active(kiosk), &admin, &Active { active: false }).await, StatusCode::NO_CONTENT);
    assert!(offered(&app, dakar, PickupPoint, Some(kiosk)).await.is_empty());

    for refused in [zone(dakar, Home, 8, 5), zone(dakar, Home, -1, 5), zone(dakar, Home, 1, 366), zone(Uuid::new_v4(), Home, 1, 2)] {
        assert_error(
            post(&app, &abs_delivery_zones(acme.id), &acme.owner, &refused).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            ErrorCode::InvalidValue,
        )
        .await;
    }
    let zones = async || json::<Vec<DeliveryZone>>(app.get(&abs_delivery_zones(acme.id), Some(&acme.owner)).await).await;
    assert_eq!(zones().await, acme_zones);

    // Saving a zone leaves the others alone.
    let (faster, collected) = (zone(dakar, Home, 4, 6), zone(dakar, PickupPoint, 3, 3));
    for saved in [&faster, &collected] {
        assert_status(&post(&app, &abs_delivery_zones(acme.id), &acme.owner, saved).await, StatusCode::NO_CONTENT);
    }
    assert_eq!(zones().await, [faster.clone(), collected]);
    let removed = abs_delivery_zone(acme.id, dakar, PickupPoint);
    assert_status(&delete(&app, &removed, &acme.owner).await, StatusCode::NO_CONTENT);
    assert_status(&delete(&app, &removed, &acme.owner).await, StatusCode::NOT_FOUND);
    assert_eq!(zones().await, [faster]);
    assert_eq!(offered(&app, dakar, PickupPoint, Some(kiosk)).await, []);

    for (email, role, change) in [("ops@example.com", Operations, StatusCode::NO_CONTENT), ("money@example.com", Finance, StatusCode::FORBIDDEN)] {
        assert_status(&post(&app, &abs_invitations(acme.id), &acme.owner, &invite_as(email, &[role])).await, StatusCode::ACCEPTED);
        let member = user(&app, email).await;
        accept_only_invitation(&app, &member).await;
        assert_status(&app.get(&abs_delivery_zones(acme.id), Some(&member)).await, StatusCode::OK);
        assert_status(&post(&app, &abs_delivery_zones(acme.id), &member, &acme_zones[0]).await, change);
    }
    let status = CarrierStatus { active: true, preferred: true };
    assert_status(&put(&app, &abs_carrier_status(acme.id), &acme.owner, &status).await, StatusCode::FORBIDDEN);
    assert_status(&put(&app, &abs_carrier_status(Uuid::new_v4()), &admin, &status).await, StatusCode::NOT_FOUND);
}
