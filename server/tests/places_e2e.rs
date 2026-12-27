mod test_utils;

use axum::http::StatusCode;
use common::model::error::ErrorCode;
use common::model::places::{Country, Currency, NewCity, Places};
use common::routes::*;
use test_utils::*;

fn guinea(code: &str, currency: &str) -> Country {
    Country {
        code: code.into(),
        currency: currency.into(),
        name_fr: "Guinée".into(),
        name_en: "Guinea".into(),
        origin: false,
        destination: true,
    }
}

fn currency(code: &str, decimals: i16, per_euro_micros: i64) -> Currency {
    Currency {
        code: code.into(),
        decimals,
        per_euro_micros,
    }
}

fn conakry(name: &str) -> NewCity {
    NewCity {
        country: "GN".into(),
        name: name.into(),
    }
}

async fn places(app: &TestApp) -> Places {
    json(app.get(ABS_PLACES, None).await).await
}

#[tokio::test(flavor = "multi_thread")]
async fn an_admin_opens_a_new_country() {
    let app = TestApp::new().await;
    let admin = admin(&app).await;
    let initial = places(&app).await;
    assert_eq!(initial.currencies, [currency("EUR", 2, 1_000_000), currency("XOF", 0, 655_957_000)]);
    let countries: Vec<_> = initial.countries.iter().map(|country| (country.name_en.as_str(), country.origin, country.destination)).collect();
    assert_eq!(countries, [("France", true, false), ("Senegal", false, true)]);
    assert!(initial.cities.is_empty());

    assert_status(&put(&app, ABS_ADMIN_CURRENCIES, &admin, &currency("GNF", 0, 9_400_000_000)).await, StatusCode::NO_CONTENT);
    assert_status(&put(&app, ABS_ADMIN_COUNTRIES, &admin, &guinea("GN", "GNF")).await, StatusCode::NO_CONTENT);
    assert_status(&post(&app, ABS_ADMIN_CITIES, &admin, &conakry(" Conakry ")).await, StatusCode::CREATED);
    // Saving again updates.
    assert_status(&put(&app, ABS_ADMIN_CURRENCIES, &admin, &currency("GNF", 0, 9_500_000_000)).await, StatusCode::NO_CONTENT);
    let opened = places(&app).await;
    assert_eq!(opened.currencies[1], currency("GNF", 0, 9_500_000_000));
    assert!(opened.countries.contains(&guinea("GN", "GNF")));
    assert_eq!((opened.cities[0].country.as_str(), opened.cities[0].name.as_str()), ("GN", "Conakry"));

    for refused in [
        post(&app, ABS_ADMIN_CITIES, &admin, &conakry("conakry")).await,
        put(&app, ABS_ADMIN_COUNTRIES, &admin, &guinea("ML", "ZZZ")).await,
        put(&app, ABS_ADMIN_COUNTRIES, &admin, &guinea("sen", "XOF")).await,
        put(&app, ABS_ADMIN_CURRENCIES, &admin, &currency("GNF", 0, 0)).await,
        put(&app, ABS_ADMIN_CURRENCIES, &admin, &currency("EUR", 2, 2_000_000)).await,
        // Amounts already stored in this currency would change value.
        put(&app, ABS_ADMIN_CURRENCIES, &admin, &currency("XOF", 2, 655_957_000)).await,
    ] {
        assert_error(refused, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidValue).await;
    }
    assert_eq!(places(&app).await, opened);

    let someone = user(&app, "ada@example.com").await;
    for response in [
        put(&app, ABS_ADMIN_CURRENCIES, &someone, &currency("GNF", 0, 1)).await,
        put(&app, ABS_ADMIN_COUNTRIES, &someone, &guinea("GN", "GNF")).await,
        post(&app, ABS_ADMIN_CITIES, &someone, &conakry("Kindia")).await,
    ] {
        assert_status(&response, StatusCode::FORBIDDEN);
    }
}
