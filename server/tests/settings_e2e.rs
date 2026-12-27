mod test_utils;

use axum::http::StatusCode;
use common::model::audit::{AuditAction, AuditEntry};
use common::model::error::ErrorCode;
use common::model::settings::Settings;
use common::routes::*;
use test_utils::*;

#[tokio::test(flavor = "multi_thread")]
async fn an_admin_changes_settings_and_leaves_a_trace() {
    let app = TestApp::new().await;
    let admin = admin(&app).await;
    let initial: Settings = json(app.get(ABS_ADMIN_SETTINGS, Some(&admin)).await).await;
    assert_eq!(initial.fields().map(|(_, value)| value), [800, 8000, 200, 168, 5, 24, 12, 4, 3, 2]);

    let changed = Settings {
        commission_bps: 1000,
        ..initial.clone()
    };
    assert_status(&put(&app, ABS_ADMIN_SETTINGS, &admin, &changed).await, StatusCode::NO_CONTENT);
    let invalid = Settings { advance_bps: 9001, ..changed.clone() };
    assert_error(put(&app, ABS_ADMIN_SETTINGS, &admin, &invalid).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidValue).await;
    assert_eq!(json::<Settings>(app.get(ABS_ADMIN_SETTINGS, Some(&admin)).await).await, changed);

    let log: Vec<AuditEntry> = json(app.get(&abs_audit(0, None), Some(&admin)).await).await;
    assert_eq!(log.len(), 1);
    assert_eq!(
        (log[0].action, log[0].actor.as_deref(), log[0].detail.as_str()),
        (AuditAction::SettingsChanged, Some("Ada Lovelace"), "commission_bps: 800 -> 1000")
    );
    assert!(json::<Vec<AuditEntry>>(app.get(&abs_audit(1, None), Some(&admin)).await).await.is_empty());

    let someone = user(&app, "ada@example.com").await;
    for response in [
        app.get(ABS_ADMIN_SETTINGS, Some(&someone)).await,
        put(&app, ABS_ADMIN_SETTINGS, &someone, &initial).await,
        app.get(ABS_ADMIN_AUDIT, Some(&someone)).await,
    ] {
        assert_status(&response, StatusCode::FORBIDDEN);
    }
}
