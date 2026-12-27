mod test_utils;

use axum::http::StatusCode;
use common::dal::users;
use common::model::audit::{AuditAction, AuditEntry};
use common::model::enums::OrganisationRole::*;
use common::model::error::ErrorCode;
use common::model::organisation::{OrganisationSummary, Team};
use common::routes::*;
use test_utils::*;

#[tokio::test(flavor = "multi_thread")]
async fn an_admin_creates_an_organisation_by_inviting_its_owner() {
    let app = TestApp::new().await;
    let admin = admin(&app).await;
    assert_status(&create(&app, &admin, " Owner@Example.com").await, StatusCode::CREATED);
    let email = app.next_email().await;
    assert_eq!((&*email.kind, email.to.as_str()), ("invitation", "Owner@Example.com"));
    assert!(email.body.contains("join Acme") && email.body.contains("http://localhost:3000/backoffice/"), "{}", email.body);

    let list: Vec<OrganisationSummary> = json(app.get(ABS_ADMIN_ORGANISATIONS, Some(&admin)).await).await;
    assert_eq!(
        (list[0].owner_email.as_deref(), list[0].invited_owner_email.as_deref(), list[0].member_count),
        (None, Some("Owner@Example.com"), 0)
    );

    let owner = user(&app, "owner@example.com").await;
    accept_only_invitation(&app, &owner).await;
    let me = me(&app, &owner).await;
    assert_eq!(me.memberships[0].access, access(&[Owner]));
    assert!(me.invitations.is_empty());
    let list: Vec<OrganisationSummary> = json(app.get(ABS_ADMIN_ORGANISATIONS, Some(&admin)).await).await;
    assert_eq!(
        (list[0].owner_email.as_deref(), list[0].invited_owner_email.as_deref(), list[0].member_count),
        (Some("owner@example.com"), None, 1)
    );

    let again = post(&app, &abs_owner_invitation(list[0].id), &admin, &invite("other@example.com")).await;
    assert_error(again, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_an_admin_creates_organisations() {
    let app = TestApp::new().await;
    let cookie = user(&app, "ada@example.com").await;
    assert_status(&create(&app, &cookie, "ada@example.com").await, StatusCode::FORBIDDEN);
    assert_status(&create(&app, "", "ada@example.com").await, StatusCode::UNAUTHORIZED);
    assert!(me(&app, &cookie).await.invitations.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_owner_address_can_be_corrected() {
    let app = TestApp::new().await;
    let admin = admin(&app).await;
    create(&app, &admin, "wrong@example.com").await;
    let list: Vec<OrganisationSummary> = json(app.get(ABS_ADMIN_ORGANISATIONS, Some(&admin)).await).await;
    let response = post(&app, &abs_owner_invitation(list[0].id), &admin, &invite("right@example.com")).await;
    assert_status(&response, StatusCode::ACCEPTED);
    let wrong = user(&app, "wrong@example.com").await;
    let right = user(&app, "right@example.com").await;
    assert!(me(&app, &wrong).await.invitations.is_empty());
    accept_only_invitation(&app, &right).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_accepts_someone_elses_invitation() {
    let app = TestApp::new().await;
    let admin = admin(&app).await;
    create(&app, &admin, "owner@example.com").await;
    let owner = user(&app, "owner@example.com").await;
    let invitation = abs_accept_invitation(me(&app, &owner).await.invitations[0].id);
    assert_error(post(&app, &invitation, &admin, &()).await, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    assert_status(&post(&app, &invitation, &owner, &()).await, StatusCode::NO_CONTENT);
    assert_status(&post(&app, &invitation, &owner, &()).await, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_member_sees_the_team_but_cannot_manage_it() {
    let app = TestApp::new().await;
    let (id, owner, member) = organisation(&app).await;
    let people = team(&app, id, &member).await.members;
    assert_eq!(people.iter().map(|person| person.access.clone()).collect::<Vec<_>>(), [access(&[Owner]), access(&[Support])]);

    post(&app, &abs_invitations(id), &owner, &invite_as("new@example.com", &[Support])).await;
    let invitation = team(&app, id, &owner).await.invitations[0].id;
    for response in [
        post(&app, &abs_invitations(id), &member, &invite_as("friend@example.com", &[Support])).await,
        delete(&app, &abs_invitation(id, invitation), &member).await,
        delete(&app, &abs_member(id, people[1].user_id), &member).await,
        put(&app, &abs_member(id, people[1].user_id), &member, &access(&[Operations])).await,
    ] {
        assert_error(response, StatusCode::FORBIDDEN, ErrorCode::Forbidden).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_owner_manages_the_team() {
    let app = TestApp::new().await;
    let (id, owner, member) = organisation(&app).await;
    let already = post(&app, &abs_invitations(id), &owner, &invite_as("MEMBER@example.com", &[Support])).await;
    assert_error(already, StatusCode::CONFLICT, ErrorCode::AlreadyMember).await;

    // Inviting twice sends a reminder with the latest roles, not a second invitation.
    for roles in [[Operations, Courier], [Operations, Finance]] {
        assert_status(&post(&app, &abs_invitations(id), &owner, &invite_as("new@example.com", &roles)).await, StatusCode::ACCEPTED);
    }
    let Team { members, invitations } = team(&app, id, &owner).await;
    assert_eq!(invitations.len(), 1);
    assert_eq!(invitations[0].access, access(&[Operations, Finance]));
    for refused in [&[][..], &[Owner], &[Support, Support]] {
        let invitation = post(&app, &abs_invitations(id), &owner, &invite_as("other@example.com", refused)).await;
        assert_error(invitation, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidValue).await;
        let change = put(&app, &abs_member(id, members[1].user_id), &owner, &access(refused)).await;
        assert_error(change, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidValue).await;
    }
    assert_status(&put(&app, &abs_member(id, members[0].user_id), &owner, &access(&[Courier])).await, StatusCode::NOT_FOUND);
    assert_status(&put(&app, &abs_member(id, members[1].user_id), &owner, &access(&[Courier])).await, StatusCode::NO_CONTENT);
    assert_eq!(team(&app, id, &owner).await.members[1].access, access(&[Courier]));
    assert_status(&app.get(&abs_team(id), Some(&member)).await, StatusCode::FORBIDDEN);
    assert_status(&delete(&app, &abs_invitation(id, invitations[0].id), &owner).await, StatusCode::NO_CONTENT);
    let invited = user(&app, "new@example.com").await;
    assert!(me(&app, &invited).await.invitations.is_empty());

    assert_status(&delete(&app, &abs_member(id, members[0].user_id), &owner).await, StatusCode::NOT_FOUND);
    assert_status(&delete(&app, &abs_member(id, members[1].user_id), &owner).await, StatusCode::NO_CONTENT);
    assert!(me(&app, &member).await.memberships.is_empty());

    let auditor = user(&app, "auditor@example.com").await;
    users::make_admin(&app.services.pool, "auditor@example.com").await.unwrap();
    let log: Vec<AuditEntry> = json(app.get(&abs_audit(0, Some(id)), Some(&auditor)).await).await;
    use AuditAction::*;
    assert_eq!(
        log.iter().map(|entry| entry.action).collect::<Vec<_>>(),
        [
            MemberRemoved,
            InvitationCancelled,
            MemberAccessChanged,
            MemberInvited,
            MemberInvited,
            InvitationAccepted,
            MemberInvited,
            InvitationAccepted,
            OrganisationCreated
        ]
    );
    assert_eq!((log[0].subject.as_deref(), log[0].organisation.as_deref()), (Some("Ada Lovelace"), Some("Acme")));
    assert!(log.iter().all(|entry| !entry.detail.contains('@')));
}

#[tokio::test(flavor = "multi_thread")]
async fn organisations_are_isolated() {
    let app = TestApp::new().await;
    let (id, _, member) = organisation(&app).await;
    // The member owns another organisation, which gives no power over the first.
    let admin = user(&app, "admin2@example.com").await;
    users::make_admin(&app.services.pool, "admin2@example.com").await.unwrap();
    create(&app, &admin, "outsider@example.com").await;
    let outsider = user(&app, "outsider@example.com").await;
    let other = accept_only_invitation(&app, &outsider).await;
    let target = team(&app, id, &member).await.members[1].user_id;

    for response in [
        app.get(&abs_team(id), Some(&outsider)).await,
        app.get(&abs_team(id), Some(&admin)).await,
        post(&app, &abs_invitations(id), &outsider, &invite_as("spy@example.com", &[Support])).await,
        delete(&app, &abs_member(id, target), &outsider).await,
    ] {
        assert_error(response, StatusCode::FORBIDDEN, ErrorCode::Forbidden).await;
    }
    assert_status(&delete(&app, &abs_member(other, target), &outsider).await, StatusCode::NOT_FOUND);
    assert_status(&app.get(&abs_team(id), None).await, StatusCode::UNAUTHORIZED);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_malformed_id_reveals_nothing() {
    let app = TestApp::new().await;
    let cookie = user(&app, "ada@example.com").await;
    for path in ["/api/backoffice/invitations/nope/accept", "/api/backoffice/organisations/nope/invitations"] {
        let response = post(&app, path, &cookie, &invite("a@example.com")).await;
        assert_status(&response, StatusCode::NOT_FOUND);
        assert_eq!(text(response).await, r#"{"code":"not_found"}"#);
    }
}
