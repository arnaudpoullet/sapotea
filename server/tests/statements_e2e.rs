mod test_utils;

use axum::http::StatusCode;
use common::model::access::SiteScope;
use common::model::enums::{LedgerAccount, OrganisationRole};
use common::model::error::ErrorCode;
use common::model::payment::PaymentStarted;
use common::model::payment::StartDifference;
use common::model::pricing::Catalogue;
use common::model::shipping::Override;
use common::model::statement::{CarrierStatement, Statement, StatementPaid};
use common::routes::*;
use rust_decimal::{Decimal, dec};
use test_utils::*;
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread")]
async fn a_month_is_paid_once() {
    let app = TestApp::new().await;
    let mut market = market(&app).await;
    let catalogue: Catalogue = json(app.get(ABS_CATALOGUE, None).await).await;
    market.offer.package_size_id = catalogue.package_sizes.iter().find(|size| size.max_weight_g >= 5000).unwrap().id;
    let Market { admin, acme, globex, customer, .. } = &market;
    let depot = warehouse(&app, &market, "Depot").await;
    let finance = member(&app, acme, "finance@example.com", OrganisationRole::Finance, SiteScope::All).await;
    let courier = member(&app, acme, "courier@example.com", OrganisationRole::Courier, SiteScope::All).await;
    let (light, late) = (checked(&app, &market, depot).await, checked(&app, &market, depot).await);
    let heavy = ordered(&app, &market).await;
    assert_status(&check(&app, &market, depot, heavy, 3000).await, StatusCode::NO_CONTENT);
    let locale = common::model::enums::Locale::En;
    let started: PaymentStarted = json(post(&app, &abs_difference_payments(heavy), customer, &StartDifference { locale }).await).await;
    assert_status(&post(&app, &abs_payment_receipt(started.payment_id), admin, &found(dec!(6560))).await, StatusCode::NO_CONTENT);
    let on_the_way = checked(&app, &market, depot).await;
    fly(&app, &market, &[light, heavy, late, on_the_way]).await;
    for request in [light, heavy, late] {
        let delivered = Override { reason: "Seen by the admin".into() };
        assert_status(&post(&app, &abs_request_delivery(request), admin, &delivered).await, StatusCode::NO_CONTENT);
    }
    for request in [light, heavy] {
        sqlx::query("UPDATE shippings SET delivered_at = '2026-11-30 23:59:59Z' WHERE id = $1")
            .bind(shipping(&app, request).await)
            .execute(&app.services.pool)
            .await
            .unwrap();
    }

    // By month of delivery, for the carrier's finance only.
    let own = async |cookie: &str, carrier: Uuid| app.get(&abs_statements(carrier), Some(cookie)).await;
    assert_status(&own(&courier, acme.id).await, StatusCode::FORBIDDEN);
    assert_eq!(json::<Vec<Statement>>(own(&globex.owner, globex.id).await).await, []);
    let statements: Vec<Statement> = json(own(&finance, acme.id).await).await;
    let [current, november] = &statements[..] else { panic!("{statements:?}") };
    assert_eq!((november.month.as_str(), november.is_over, november.lines.len()), ("2026-11", true, 2));
    assert_eq!((november.gross, november.commission, november.net), (dec!(50), dec!(4), dec!(46)));
    let mut nets: Vec<Decimal> = november.lines.iter().map(|line| line.net).collect();
    nets.sort();
    assert_eq!(nets, [dec!(18.40), dec!(27.60)]);
    assert!(!current.is_over && current.lines.len() == 1);

    // Once, in full, and not before its end.
    let pay = async |month: &str, amount: Decimal| {
        let paid = StatementPaid {
            month: month.into(),
            amount,
            transaction: "V-1".into(),
        };
        post(&app, &abs_statement_payment(acme.id), admin, &paid).await
    };
    assert_error(pay(&current.month, current.net).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    assert_error(pay("2026-11", dec!(45)).await, StatusCode::CONFLICT, ErrorCode::Outdated).await;
    let (first, second) = tokio::join!(pay("2026-11", dec!(46)), pay("2026-11", dec!(46)));
    let mut answers = [first.status(), second.status()];
    answers.sort();
    assert_eq!(answers, [StatusCode::NO_CONTENT, StatusCode::CONFLICT]);
    for (request, expected) in [(light, dec!(0)), (heavy, dec!(0)), (late, dec!(-18.40))] {
        assert_eq!(balance(&app, request, LedgerAccount::Carrier).await, expected);
    }
    let all: Vec<CarrierStatement> = json(app.get(ABS_ADMIN_STATEMENTS, Some(admin)).await).await;
    assert!(
        all.iter()
            .any(|one| one.organisation_id == acme.id && one.statement.month == "2026-11" && one.statement.paid_at.is_some())
    );
}
