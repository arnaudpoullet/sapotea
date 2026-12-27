mod test_utils;

use axum::http::StatusCode;
use common::dal::sites::{unlink, uses_all};
use common::model::access::{Access, SiteScope};
use common::model::audit::AuditAction::{PickupPointApproved, PickupPointRejected};
use common::model::audit::AuditEntry;
use common::model::enums::OrganisationRole::{self, *};
use common::model::enums::{SiteKind, SiteStatus};
use common::model::error::ErrorCode;
use common::model::site::{Active, AdminSite, Site, SiteDetails};
use common::routes::*;
use test_utils::*;
use uuid::Uuid;

fn limited(roles: &[OrganisationRole], sites: &[Uuid]) -> Access {
    Access {
        roles: roles.to_vec(),
        sites: SiteScope::Only(sites.to_vec()),
    }
}

async fn sites(app: &TestApp, organisation: Uuid, cookie: &str) -> Vec<Site> {
    json(app.get(&abs_sites(organisation), Some(cookie)).await).await
}

async fn add(app: &TestApp, path: &str, cookie: &str, details: &SiteDetails) -> Uuid {
    let response = post(app, path, cookie, details).await;
    assert_status(&response, StatusCode::CREATED);
    serde_json::from_str(&text(response).await).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn carriers_manage_their_own_sites_and_share_pickup_points() {
    let app = TestApp::new().await;
    let Carriers { admin, acme, globex, dakar } = carriers(&app).await;
    let warehouse = site(SiteKind::Warehouse, "Depot", dakar);
    let depot = add(&app, &abs_sites(acme.id), &acme.owner, &warehouse).await;
    assert_eq!(sites(&app, acme.id, &acme.owner).await[0].details, warehouse);
    assert!(sites(&app, globex.id, &globex.owner).await.is_empty());
    for path in [abs_site(globex.id, depot), abs_site(acme.id, Uuid::new_v4())] {
        let cookie = if path.contains(&acme.id.to_string()) { &acme.owner } else { &globex.owner };
        assert_status(&put(&app, &path, cookie, &warehouse).await, StatusCode::NOT_FOUND);
    }
    let renamed = site(SiteKind::Warehouse, "Main depot", dakar);
    assert_status(&put(&app, &abs_site(acme.id, depot), &acme.owner, &renamed).await, StatusCode::NO_CONTENT);
    assert_eq!(sites(&app, acme.id, &acme.owner).await[0].details, renamed);

    let shop = site(SiteKind::PickupPoint, "Corner shop", dakar);
    let shared = add(&app, ABS_ADMIN_SITES, &admin, &shop).await;
    for carrier in [&acme, &globex] {
        assert_status(&put(&app, &abs_carrier_site(carrier.id, shared), &admin, &()).await, StatusCode::NO_CONTENT);
        assert!(sites(&app, carrier.id, &carrier.owner).await.iter().any(|site| site.id == shared && site.status == SiteStatus::Active));
        assert_status(&put(&app, &abs_site(carrier.id, shared), &carrier.owner, &shop).await, StatusCode::NOT_FOUND);
    }
    let listed: Vec<AdminSite> = json(app.get(ABS_ADMIN_SITES, Some(&admin)).await).await;
    let carriers_of = |id| {
        listed
            .iter()
            .find(|entry| entry.site.id == id)
            .unwrap()
            .carriers
            .iter()
            .map(|carrier| carrier.name.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!((carriers_of(depot), carriers_of(shared)), (vec!["Acme"], vec!["Acme", "Globex"]));

    assert_status(&delete(&app, &abs_carrier_site(globex.id, shared), &admin).await, StatusCode::NO_CONTENT);
    assert!(sites(&app, globex.id, &globex.owner).await.is_empty());
    assert_eq!(sites(&app, acme.id, &acme.owner).await.len(), 2);

    for refused in [
        post(&app, ABS_ADMIN_SITES, &admin, &warehouse).await,
        post(&app, &abs_sites(acme.id), &acme.owner, &site(SiteKind::Hub, "Hub", Uuid::new_v4())).await,
        post(&app, &abs_sites(acme.id), &acme.owner, &site(SiteKind::Hub, " ", dakar)).await,
        put(&app, &abs_carrier_site(globex.id, depot), &admin, &()).await,
    ] {
        assert_error(refused, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidValue).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_carrier_suggests_a_pickup_point_that_an_admin_approves() {
    let app = TestApp::new().await;
    let Carriers { admin, acme, globex, dakar } = carriers(&app).await;
    let suggested = add(&app, &abs_sites(acme.id), &acme.owner, &site(SiteKind::PickupPoint, "Kiosk", dakar)).await;
    let first = site(SiteKind::PickupPoint, "Kiosk", dakar);
    let corrected = site(SiteKind::PickupPoint, "Kiosk by the market", dakar);
    assert_status(&put(&app, &abs_site(acme.id, suggested), &acme.owner, &corrected).await, StatusCode::NO_CONTENT);
    let seen = &sites(&app, acme.id, &acme.owner).await[0];
    assert_eq!((seen.status, &seen.details, seen.organisation_id), (SiteStatus::Pending, &corrected, None));
    assert!(sites(&app, globex.id, &globex.owner).await.is_empty());
    let listed: Vec<AdminSite> = json(app.get(ABS_ADMIN_SITES, Some(&admin)).await).await;
    assert_eq!((listed[0].site.status, listed[0].carriers[0].name.as_str()), (SiteStatus::Pending, "Acme"));

    // Nobody but an admin decides, and nothing else makes it usable.
    let on = Active { active: true };
    assert_status(&put(&app, &abs_site_active(acme.id, suggested), &acme.owner, &on).await, StatusCode::NOT_FOUND);
    assert_status(&put(&app, &abs_site_approval(suggested), &acme.owner, &corrected).await, StatusCode::FORBIDDEN);
    assert_status(&put(&app, &abs_admin_site_active(suggested), &admin, &on).await, StatusCode::NOT_FOUND);
    assert_status(&put(&app, &abs_carrier_site(globex.id, suggested), &admin, &()).await, StatusCode::UNPROCESSABLE_ENTITY);

    // Admins approve what they read, not what the carrier wrote since.
    assert_error(put(&app, &abs_site_approval(suggested), &admin, &first).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_eq!(sites(&app, acme.id, &acme.owner).await[0].status, SiteStatus::Pending);
    assert_status(&put(&app, &abs_site_approval(suggested), &admin, &corrected).await, StatusCode::NO_CONTENT);
    assert_eq!(sites(&app, acme.id, &acme.owner).await[0].status, SiteStatus::Active);
    assert_status(&put(&app, &abs_site(acme.id, suggested), &acme.owner, &corrected).await, StatusCode::NOT_FOUND);
    assert_status(&delete(&app, &abs_site_approval(suggested), &admin).await, StatusCode::NOT_FOUND);
    assert_status(&put(&app, &abs_carrier_site(globex.id, suggested), &admin, &()).await, StatusCode::NO_CONTENT);

    let rejected = add(&app, &abs_sites(acme.id), &acme.owner, &site(SiteKind::PickupPoint, "Far away", dakar)).await;
    assert_status(&delete(&app, &abs_site_approval(rejected), &admin).await, StatusCode::NO_CONTENT);
    assert_eq!(sites(&app, acme.id, &acme.owner).await.len(), 1);
    assert_status(&put(&app, &abs_site_approval(rejected), &admin, &corrected).await, StatusCode::NOT_FOUND);
    let log: Vec<AuditEntry> = json(app.get(&abs_audit(0, None), Some(&admin)).await).await;
    let decisions = log.iter().filter(|entry| matches!(entry.action, PickupPointApproved | PickupPointRejected));
    let decisions: Vec<_> = decisions.map(|entry| (entry.action, entry.site.as_deref(), entry.detail.as_str())).collect();
    assert_eq!(decisions, [(PickupPointRejected, None, "Far away"), (PickupPointApproved, Some("Kiosk by the market"), "")]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_member_only_sees_their_sites() {
    let app = TestApp::new().await;
    let Carriers { admin, acme, globex, dakar } = carriers(&app).await;
    let depot = add(&app, &abs_sites(acme.id), &acme.owner, &site(SiteKind::Warehouse, "Depot", dakar)).await;
    let shop = add(&app, ABS_ADMIN_SITES, &admin, &site(SiteKind::PickupPoint, "Corner shop", dakar)).await;
    assert_status(&put(&app, &abs_carrier_site(acme.id, shop), &admin, &()).await, StatusCode::NO_CONTENT);
    let elsewhere = add(&app, &abs_sites(globex.id), &globex.owner, &site(SiteKind::Hub, "Hub", dakar)).await;

    let mut invitation = invite_as("clerk@example.com", &[PickupPoint]);
    for refused in [&[][..], &[elsewhere], &[shop, shop]] {
        invitation.access = limited(&[PickupPoint], refused);
        assert_error(
            post(&app, &abs_invitations(acme.id), &acme.owner, &invitation).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            ErrorCode::InvalidValue,
        )
        .await;
    }
    invitation.access = limited(&[PickupPoint], &[shop]);
    assert_status(&post(&app, &abs_invitations(acme.id), &acme.owner, &invitation).await, StatusCode::ACCEPTED);
    let clerk = user(&app, "clerk@example.com").await;
    accept_only_invitation(&app, &clerk).await;
    assert_eq!(me(&app, &clerk).await.memberships[0].access, invitation.access);
    let visible = |sites: Vec<Site>| sites.iter().map(|site| site.id).collect::<Vec<_>>();
    assert_eq!(visible(sites(&app, acme.id, &clerk).await), [shop]);
    assert_status(&post(&app, &abs_sites(acme.id), &clerk, &site(SiteKind::Hub, "Mine", dakar)).await, StatusCode::FORBIDDEN);

    // While someone's sites are being saved, the carrier keeps its link to them.
    let mut saving = app.services.pool.begin().await.unwrap();
    assert!(uses_all(&mut saving, acme.id, &[shop]).await.unwrap());
    let mut unlinking = app.services.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL lock_timeout = '100ms'").execute(&mut *unlinking).await.unwrap();
    assert!(unlink(&mut unlinking, acme.id, shop).await.is_err());
    unlinking.rollback().await.unwrap();
    saving.rollback().await.unwrap();

    // Losing their only site must not open the others.
    let off = Active { active: false };
    assert_status(&put(&app, &abs_admin_site_active(shop), &admin, &off).await, StatusCode::NO_CONTENT);
    assert!(sites(&app, acme.id, &clerk).await.is_empty());
    assert!(sites(&app, acme.id, &acme.owner).await.iter().any(|site| site.id == shop && site.status == SiteStatus::Inactive));
    assert_status(&delete(&app, &abs_carrier_site(acme.id, shop), &admin).await, StatusCode::NO_CONTENT);
    assert!(sites(&app, acme.id, &clerk).await.is_empty());

    let clerk_id = me(&app, &clerk).await.user.id;
    assert_status(&put(&app, &abs_member(acme.id, clerk_id), &acme.owner, &limited(&[Courier], &[depot])).await, StatusCode::NO_CONTENT);
    assert_eq!(visible(sites(&app, acme.id, &clerk).await), [depot]);
}
