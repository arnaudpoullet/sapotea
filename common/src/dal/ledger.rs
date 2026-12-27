//! Every movement of money.

use crate::model::enums::LedgerAccount;
use rust_decimal::Decimal;
use sqlx::PgConnection;
use uuid::Uuid;

pub struct Entry {
    pub account: LedgerAccount,
    /// The shopper or the carrier.
    pub organisation_id: Option<Uuid>,
    pub euros: Decimal,
}

impl Entry {
    /// Of an account that belongs to no organisation.
    pub fn new(account: LedgerAccount, euros: Decimal) -> Self {
        Self {
            account,
            organisation_id: None,
            euros,
        }
    }

    pub fn of(account: LedgerAccount, organisation_id: Uuid, euros: Decimal) -> Self {
        Self {
            account,
            organisation_id: Some(organisation_id),
            euros,
        }
    }
}

/// Records one movement. Fails if its entries don't sum to zero, because money would be missing.
pub async fn record(connection: &mut PgConnection, request_id: Uuid, entries: &[Entry]) -> Result<(), sqlx::Error> {
    if entries.iter().map(|entry| entry.euros).sum::<Decimal>() != Decimal::ZERO {
        return Err(sqlx::Error::Encode("the entries of a movement must sum to zero".into()));
    }
    let movement_id = Uuid::new_v4();
    for entry in entries.iter().filter(|entry| !entry.euros.is_zero()) {
        sqlx::query!(
            "INSERT INTO ledger_entries (id, movement_id, request_id, account, organisation_id, euros) VALUES ($1, $2, $3, $4, $5, $6)",
            Uuid::new_v4(),
            movement_id,
            request_id,
            entry.account as LedgerAccount,
            entry.organisation_id,
            entry.euros,
        )
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}
