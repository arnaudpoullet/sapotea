mod test_utils;

use axum::http::StatusCode;
use common::model::access::SiteScope;
use common::model::enums::{ExpeditionStatus, OrganisationRole, ProblemKind, ShippingStatus, TransportMode};
use common::model::error::ErrorCode;
use common::model::expedition::ExpeditionContent;
use common::model::parcel::NewProblem;
use common::model::pricing::Catalogue;
use common::model::shipping::{Hold, Label};
use common::routes::*;
use test_utils::*;
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread")]
async fn an_expedition_moves_its_parcels() {
    let app = TestApp::new().await;
    let mut market = market(&app).await;
    let catalogue: Catalogue = json(app.get(ABS_CATALOGUE, None).await).await;
    market.offer.package_size_id = catalogue.package_sizes.iter().find(|size| size.max_weight_g >= 5000).unwrap().id;
    let Market { admin, acme, globex, .. } = &market;
    let depot = warehouse(&app, &market, "Depot").await;
    let annex = warehouse(&app, &market, "Annex").await;
    let support = member(&app, acme, "support@example.com", OrganisationRole::Support, SiteScope::All).await;
    let clerk = member(&app, acme, "clerk@example.com", OrganisationRole::Operations, SiteScope::Only(vec![annex])).await;
    let (fine, damaged) = (checked(&app, &market, depot).await, checked(&app, &market, depot).await);
    let unchecked = ordered(&app, &market).await;
    let heavy = ordered(&app, &market).await;
    assert_status(&check(&app, &market, depot, heavy, 3000).await, StatusCode::NO_CONTENT);

    // What may join: a checked parcel, of the same mode, that nothing holds.
    let expedition = plan(&app, acme, TransportMode::Air).await;
    let by_sea = plan(&app, acme, TransportMode::Sea).await;
    let content = async |id: Uuid| json::<ExpeditionContent>(app.get(&abs_expedition(acme.id, id), Some(&acme.owner)).await).await;
    assert_eq!(content(expedition).await.candidates.len(), 3);
    assert_eq!(content(by_sea).await.candidates, []);
    assert_error(join(&app, acme, by_sea, fine).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_error(join(&app, acme, expedition, unchecked).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_error(join(&app, acme, expedition, heavy).await, StatusCode::CONFLICT, ErrorCode::ParcelHeld).await;
    // Who may do it.
    let foreign = plan(&app, globex, TransportMode::Air).await;
    assert_status(&join(&app, globex, foreign, fine).await, StatusCode::NOT_FOUND);
    assert_status(&join(&app, acme, foreign, fine).await, StatusCode::NOT_FOUND);
    let own = abs_expedition_parcel(acme.id, expedition, item(&app, fine).await);
    assert_status(&put(&app, &own, &support, &()).await, StatusCode::FORBIDDEN);
    assert_status(&put(&app, &own, &clerk, &()).await, StatusCode::NOT_FOUND);
    let depart = async |id: Uuid| post(&app, &abs_expedition_departure(acme.id, id), &acme.owner, &()).await;
    assert_error(depart(expedition).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;

    // Only those who prepare parcels learn where they go.
    let label_of = abs_parcel_label(acme.id, item(&app, fine).await);
    let label: Label = json(app.get(&label_of, Some(&acme.owner)).await).await;
    assert_eq!(
        (label.customer.as_str(), label.city.as_str(), label.home.unwrap().district.as_str()),
        ("Ada Lovelace", "Dakar", "Plateau")
    );
    assert_eq!(
        (label.carrier.as_str(), label.origin.as_str(), label.destination.as_str(), label.mode),
        ("Acme", "FR", "SN", TransportMode::Air)
    );
    assert_status(&app.get(&label_of, Some(&support)).await, StatusCode::FORBIDDEN);
    assert_status(&app.get(&abs_parcel_label(acme.id, item(&app, unchecked).await), Some(&acme.owner)).await, StatusCode::NOT_FOUND);

    // A problem after joining keeps everything on the ground.
    for request in [fine, damaged] {
        assert_status(&join(&app, acme, expedition, request).await, StatusCode::NO_CONTENT);
    }
    assert_error(check(&app, &market, depot, fine, 2000).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    let problem = NewProblem {
        kind: ProblemKind::Damaged,
        note: "The box is open.".into(),
        site_id: Some(depot),
    };
    let damaged_item = item(&app, damaged).await;
    assert_status(&post(&app, &abs_parcel_problem(acme.id, damaged_item), &acme.owner, &problem).await, StatusCode::NO_CONTENT);
    assert_error(depart(expedition).await, StatusCode::CONFLICT, ErrorCode::ParcelHeld).await;
    let held = content(expedition).await.parcels.into_iter().find(|parcel| parcel.item_id == damaged_item).unwrap();
    assert_eq!(held.hold, Some(Hold::Problem));
    assert_status(&delete(&app, &abs_expedition_parcel(acme.id, expedition, damaged_item), &acme.owner).await, StatusCode::NO_CONTENT);

    // It leaves and arrives, once. The customer is told each time.
    clear_emails(&app).await;
    let moved = async |request: Uuid| history(&app, &market, request).await.parcel.unwrap().shipping.map(|shipping| (shipping.status, shipping.code));
    assert_status(&depart(expedition).await, StatusCode::NO_CONTENT);
    assert_eq!(moved(fine).await, Some((ShippingStatus::Shipped, None)));
    assert_eq!(moved(damaged).await, Some((ShippingStatus::Packing, None)));
    assert_error(depart(expedition).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_error(join(&app, acme, expedition, damaged).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    let arrive = async || post(&app, &abs_expedition_arrival(acme.id, expedition), &acme.owner, &()).await;
    assert_status(&arrive().await, StatusCode::NO_CONTENT);
    assert_error(arrive().await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_eq!(moved(fine).await, Some((ShippingStatus::Arrived, None)));
    assert_eq!(content(expedition).await.expedition.status, ExpeditionStatus::Arrived);
    let told = sent_emails(&app).await;
    assert!(told.len() == 2 && told.iter().all(|(to, _)| to == "ada@example.com"), "{told:?}");

    // Damaged on the way: no warehouse has it any more, and it can't be handed over.
    let on_the_way = NewProblem { site_id: None, ..problem };
    assert_status(
        &post(&app, &abs_parcel_problem(acme.id, item(&app, fine).await), &acme.owner, &on_the_way).await,
        StatusCode::NO_CONTENT,
    );
    let audit = text(app.get(&abs_audit(0, None), Some(admin)).await).await;
    assert!(!audit.contains("AF 718"), "{audit}");
}
