//! Offices, warehouses and hubs belong to a carrier. Pickup points belong to none: carriers are linked to them.

use crate::model::access::{Permission, SiteScope};
use crate::model::enums::{SiteKind, SiteStatus};
use crate::model::organisation::Membership;
use crate::model::phone::Phone;
use crate::model::site::{AdminSite, CarrierName, Site, SiteDetails};
use sqlx::{PgConnection, PgExecutor, PgPool};
use uuid::Uuid;

/// What a member sees: the carrier's own sites and the pickup points it is linked to, within the
/// member's limit. Only those who manage sites see the ones that are not in use.
pub async fn visible(pool: &PgPool, membership: &Membership) -> Result<Vec<Site>, sqlx::Error> {
    let limit = match &membership.access.sites {
        SiteScope::All => None,
        SiteScope::Only(sites) => Some(sites.as_slice()),
    };
    sqlx::query!(
        r#"SELECT s.id, s.organisation_id, s.kind AS "kind: SiteKind", s.name, s.city_id, s.address, s.landmarks,
                  s.phone AS "phone: Phone", s.status AS "status: SiteStatus"
           FROM sites s
           WHERE (s.organisation_id = $1 OR EXISTS (SELECT 1 FROM carrier_sites c WHERE c.organisation_id = $1 AND c.site_id = s.id))
             AND ($2::uuid[] IS NULL OR s.id = ANY ($2))
             AND ($3 OR s.status = 'active')
           ORDER BY s.kind, s.name, s.id"#,
        membership.organisation_id,
        limit,
        membership.allows(Permission::SitesManage),
    )
    .map(|row| Site {
        id: row.id,
        organisation_id: row.organisation_id,
        details: SiteDetails {
            kind: row.kind,
            name: row.name,
            city_id: row.city_id,
            address: row.address,
            landmarks: row.landmarks,
            phone: row.phone,
        },
        status: row.status,
    })
    .fetch_all(pool)
    .await
}

/// Every site, with the suggestions that wait for an answer first.
pub async fn all(pool: &PgPool) -> Result<Vec<AdminSite>, sqlx::Error> {
    sqlx::query!(
        r#"SELECT s.id, s.organisation_id, s.kind AS "kind: SiteKind", s.name, s.city_id, s.address, s.landmarks,
                  s.phone AS "phone: Phone", s.status AS "status: SiteStatus",
                  ARRAY(SELECT o.id FROM organisations o WHERE o.id = s.organisation_id
                        OR o.id IN (SELECT c.organisation_id FROM carrier_sites c WHERE c.site_id = s.id) ORDER BY o.name, o.id) AS "carrier_ids!",
                  ARRAY(SELECT o.name FROM organisations o WHERE o.id = s.organisation_id
                        OR o.id IN (SELECT c.organisation_id FROM carrier_sites c WHERE c.site_id = s.id) ORDER BY o.name, o.id) AS "carrier_names!"
           FROM sites s
           ORDER BY s.status, s.kind, s.name, s.id"#
    )
    .map(|row| AdminSite {
        site: Site {
            id: row.id,
            organisation_id: row.organisation_id,
            details: SiteDetails {
                kind: row.kind,
                name: row.name,
                city_id: row.city_id,
                address: row.address,
                landmarks: row.landmarks,
                phone: row.phone,
            },
            status: row.status,
        },
        carriers: row.carrier_ids.into_iter().zip(row.carrier_names).map(|(id, name)| CarrierName { id, name }).collect(),
    })
    .fetch_all(pool)
    .await
}

/// Until the transaction ends, no pickup point among them can be unlinked from the carrier.
pub async fn uses_all(connection: &mut PgConnection, organisation_id: Uuid, sites: &[Uuid]) -> Result<bool, sqlx::Error> {
    // Its own statement, so that the next one sees what an earlier unlink did.
    sqlx::query!("SELECT site_id FROM carrier_sites WHERE organisation_id = $1 AND site_id = ANY ($2) FOR SHARE", organisation_id, sites)
        .fetch_all(&mut *connection)
        .await?;
    let used = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM sites s
           WHERE s.id = ANY ($2)
             AND (s.organisation_id = $1 OR EXISTS (SELECT 1 FROM carrier_sites c WHERE c.organisation_id = $1 AND c.site_id = s.id))"#,
        organisation_id,
        sites,
    )
    .fetch_one(connection)
    .await?;
    Ok(usize::try_from(used) == Ok(sites.len()))
}

/// The city must exist. `organisation_id` is the owner, so `None` for a pickup point.
pub async fn create(executor: impl PgExecutor<'_>, id: Uuid, organisation_id: Option<Uuid>, details: &SiteDetails, status: SiteStatus) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO sites (id, organisation_id, kind, name, city_id, address, landmarks, phone, status) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        id,
        organisation_id,
        details.kind as SiteKind,
        details.name.trim(),
        details.city_id,
        details.address.trim(),
        details.landmarks.trim(),
        details.phone.as_ref().map(Phone::as_str),
        status as SiteStatus,
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// Changes a site of the carrier, or a pickup point that it suggested and no admin has approved.
/// With no carrier, changes a pickup point. A pickup point stays one.
pub async fn update(executor: impl PgExecutor<'_>, id: Uuid, carrier: Option<Uuid>, details: &SiteDetails) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "UPDATE sites s SET kind = $3, name = $4, city_id = $5, address = $6, landmarks = $7, phone = $8
         WHERE s.id = $1 AND (s.kind = 'pickup_point') = ($3 = 'pickup_point'::site_kind)
           AND CASE
               WHEN $2::uuid IS NULL THEN s.organisation_id IS NULL
               ELSE s.organisation_id = $2
                    OR (s.status = 'pending' AND EXISTS (SELECT 1 FROM carrier_sites c WHERE c.organisation_id = $2 AND c.site_id = s.id))
           END",
        id,
        carrier,
        details.kind as SiteKind,
        details.name.trim(),
        details.city_id,
        details.address.trim(),
        details.landmarks.trim(),
        details.phone.as_ref().map(Phone::as_str),
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Opens or closes a carrier's site or, with no carrier, a pickup point. A suggestion needs `approve`.
pub async fn set_active(executor: impl PgExecutor<'_>, id: Uuid, carrier: Option<Uuid>, active: bool) -> Result<bool, sqlx::Error> {
    let status = if active { SiteStatus::Active } else { SiteStatus::Inactive };
    let result = sqlx::query!(
        "UPDATE sites SET status = $3 WHERE id = $1 AND organisation_id IS NOT DISTINCT FROM $2 AND status <> 'pending'",
        id,
        carrier,
        status as SiteStatus,
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approval {
    Approved,
    /// Its details are not the ones that the admin saw.
    Outdated,
    /// It does not exist, or does not wait for an answer.
    NotFound,
}

/// Approves a suggestion, if its details are still those in `seen`.
pub async fn approve(connection: &mut PgConnection, id: Uuid, seen: &SiteDetails) -> Result<Approval, sqlx::Error> {
    let result = sqlx::query!(
        "UPDATE sites SET status = 'active'
         WHERE id = $1 AND status = 'pending' AND kind = $2 AND name = $3 AND city_id = $4 AND address = $5 AND landmarks = $6 AND phone IS NOT DISTINCT FROM $7",
        id,
        seen.kind as SiteKind,
        seen.name,
        seen.city_id,
        seen.address,
        seen.landmarks,
        seen.phone.as_ref().map(Phone::as_str),
    )
    .execute(&mut *connection)
    .await?;
    if result.rows_affected() == 1 {
        return Ok(Approval::Approved);
    }
    let pending = sqlx::query_scalar!(r#"SELECT EXISTS (SELECT 1 FROM sites WHERE id = $1 AND status = 'pending') AS "exists!""#, id)
        .fetch_one(connection)
        .await?;
    Ok(if pending { Approval::Outdated } else { Approval::NotFound })
}

/// Deletes a suggestion, which nothing has used yet, and returns its name.
pub async fn reject(executor: impl PgExecutor<'_>, id: Uuid) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!("DELETE FROM sites WHERE id = $1 AND status = 'pending' RETURNING name", id)
        .fetch_optional(executor)
        .await
}

/// Whether carriers can be linked to it.
pub async fn is_shared(executor: impl PgExecutor<'_>, id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM sites WHERE id = $1 AND kind = 'pickup_point' AND status <> 'pending') AS "exists!""#,
        id
    )
    .fetch_one(executor)
    .await
}

/// Lets a carrier use a pickup point. Returns `false` if the carrier does not exist.
pub async fn link(executor: impl PgExecutor<'_>, organisation_id: Uuid, id: Uuid) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "INSERT INTO carrier_sites (organisation_id, site_id) SELECT id, $2 FROM organisations WHERE id = $1 AND kind = 'carrier'
         ON CONFLICT (organisation_id, site_id) DO UPDATE SET site_id = EXCLUDED.site_id",
        organisation_id,
        id
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Also takes the site out of what the carrier's members and invitations are limited to.
pub async fn unlink(connection: &mut PgConnection, organisation_id: Uuid, id: Uuid) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!("DELETE FROM carrier_sites WHERE organisation_id = $1 AND site_id = $2", organisation_id, id)
        .execute(&mut *connection)
        .await?;
    if result.rows_affected() == 0 {
        return Ok(false);
    }
    // Before the members: whoever is accepting an invitation is copying its sites.
    sqlx::query!(
        "DELETE FROM invitation_sites s USING invitations i WHERE i.id = s.invitation_id AND i.organisation_id = $1 AND s.site_id = $2",
        organisation_id,
        id
    )
    .execute(&mut *connection)
    .await?;
    sqlx::query!("DELETE FROM membership_sites WHERE organisation_id = $1 AND site_id = $2", organisation_id, id)
        .execute(connection)
        .await?;
    Ok(true)
}
