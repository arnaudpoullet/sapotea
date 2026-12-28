//! sqlx checks an enum's Postgres type name at compile time, but not its labels.

mod test_utils;

use common::model::enums::{
    AttemptReason, DeliveryMode, DifferenceStatus, ExpeditionStatus, InboundStatus, LedgerAccount, OfferStatus, OrganisationKind, OrganisationRole, ParcelStatus, PaymentProvider, PaymentStatus,
    PayoutKind, PayoutStatus, ProblemKind, ProblemOutcome, RateMethod, RequestStatus, ShippingStatus, ShopperStatus, SiteKind, SiteStatus, SocialProvider, SurchargeKind, TrackingProvider,
    TransportMode, TransportSource,
};
use serde::Serialize;
use sqlx::{Encode, PgPool, Postgres, Type, TypeInfo};
use std::collections::{BTreeMap, BTreeSet};
use strum::IntoEnumIterator;
use test_utils::TestApp;

type Labels = BTreeMap<String, BTreeSet<String>>;

/// Adds the labels sqlx sends to Postgres, which must match the strum and serde ones.
async fn add<T>(labels: &mut Labels, pool: &PgPool)
where
    T: IntoEnumIterator + AsRef<str> + Serialize + Type<Postgres> + for<'q> Encode<'q, Postgres> + Send + 'static,
{
    let mut names = BTreeSet::new();
    for variant in T::iter().collect::<Vec<_>>() {
        let name = variant.as_ref().to_owned();
        assert_eq!(serde_json::to_value(&variant).unwrap(), name, "serde and strum differ");
        // Not cached: a prepared statement keeps the type of its first parameter.
        let query = sqlx::query_scalar("SELECT $1::text").persistent(false).bind(variant);
        let sent: String = query.fetch_one(pool).await.unwrap();
        assert_eq!(sent, name, "sqlx and strum differ");
        names.insert(name);
    }
    labels.insert(T::type_info().name().to_owned(), names);
}

#[tokio::test]
async fn rust_and_postgres_enums_match() {
    let app = TestApp::new().await;
    let pool = &app.services.pool;

    // List every Rust enum stored as a Postgres enum. A missing one fails the test.
    let mut rust = Labels::new();
    add::<OrganisationKind>(&mut rust, pool).await;
    add::<OrganisationRole>(&mut rust, pool).await;
    add::<DeliveryMode>(&mut rust, pool).await;
    add::<RequestStatus>(&mut rust, pool).await;
    add::<ShopperStatus>(&mut rust, pool).await;
    add::<OfferStatus>(&mut rust, pool).await;
    add::<PaymentProvider>(&mut rust, pool).await;
    add::<PaymentStatus>(&mut rust, pool).await;
    add::<PayoutKind>(&mut rust, pool).await;
    add::<PayoutStatus>(&mut rust, pool).await;
    add::<LedgerAccount>(&mut rust, pool).await;
    add::<RateMethod>(&mut rust, pool).await;
    add::<SurchargeKind>(&mut rust, pool).await;
    add::<TransportMode>(&mut rust, pool).await;
    add::<SiteKind>(&mut rust, pool).await;
    add::<SiteStatus>(&mut rust, pool).await;
    add::<SocialProvider>(&mut rust, pool).await;
    add::<ParcelStatus>(&mut rust, pool).await;
    add::<ExpeditionStatus>(&mut rust, pool).await;
    add::<ShippingStatus>(&mut rust, pool).await;
    add::<AttemptReason>(&mut rust, pool).await;
    add::<ProblemOutcome>(&mut rust, pool).await;
    add::<ProblemKind>(&mut rust, pool).await;
    add::<TransportSource>(&mut rust, pool).await;
    add::<TrackingProvider>(&mut rust, pool).await;
    add::<InboundStatus>(&mut rust, pool).await;
    add::<DifferenceStatus>(&mut rust, pool).await;

    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT t.typname::text, e.enumlabel::text
         FROM pg_enum e
         JOIN pg_type t ON t.oid = e.enumtypid
         WHERE t.typnamespace = 'public'::regnamespace",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut postgres = Labels::new();
    for (enum_name, label) in rows {
        postgres.entry(enum_name).or_default().insert(label);
    }
    assert_eq!(rust, postgres);
}
