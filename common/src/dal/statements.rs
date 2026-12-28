//! What we owe carriers, by month of delivery. Computed from what was delivered, so only the payment is stored.

use super::ledger::{self, Entry};
use crate::model::enums::LedgerAccount;
use crate::model::offer::share_of;
use crate::model::statement::{CarrierStatement, Statement, StatementLine, StatementPaid};
use rust_decimal::Decimal;
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

struct Row {
    organisation_id: Uuid,
    carrier: String,
    month: String,
    is_over: bool,
    paid_at: Option<i64>,
    request_id: Uuid,
    reference: String,
    delivered_at: i64,
    transport: Decimal,
    difference: Decimal,
    commission_bps: i32,
}

impl Row {
    /// Rounded like the ledger: the price difference had a movement of its own.
    fn line(&self) -> StatementLine {
        let commission = share_of(self.transport, self.commission_bps) + share_of(self.difference, self.commission_bps);
        let gross = self.transport + self.difference;
        StatementLine {
            reference: self.reference.clone(),
            delivered_at: self.delivered_at,
            gross,
            commission,
            net: gross - commission,
        }
    }
}

/// By carrier, then the last month first, then by date. Of all carriers and months, or only one.
async fn rows(executor: impl PgExecutor<'_>, organisation_id: Option<Uuid>, month: Option<&str>) -> Result<Vec<Row>, sqlx::Error> {
    sqlx::query_as!(
        Row,
        r#"SELECT t.organisation_id, g.name AS carrier, m.month AS "month!", m.month < to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM') AS "is_over!",
                  extract(epoch FROM p.sent_at)::bigint AS paid_at, r.id AS request_id, r.reference, extract(epoch FROM s.delivered_at)::bigint AS "delivered_at!",
                  x.total_euros - o.price AS "transport!", coalesce(f.euros, 0) AS "difference!", d.commission_bps
           FROM shippings s CROSS JOIN LATERAL (SELECT to_char(s.delivered_at AT TIME ZONE 'UTC', 'YYYY-MM') AS month) m
           JOIN transport_orders t ON t.id = s.transport_order_id JOIN organisations g ON g.id = t.organisation_id
           JOIN requests r ON r.id = t.request_id JOIN orders d ON d.request_id = r.id
           JOIN offer_options x ON x.id = r.accepted_option_id JOIN offers o ON o.id = x.offer_id
           LEFT JOIN price_differences f ON f.request_id = r.id AND f.status IN ('paid', 'absorbed')
           LEFT JOIN carrier_payments p ON p.organisation_id = t.organisation_id AND p.month = m.month
           WHERE s.delivered_at IS NOT NULL AND ($1::uuid IS NULL OR t.organisation_id = $1) AND ($2::text IS NULL OR m.month = $2)
           ORDER BY g.name, t.organisation_id, m.month DESC, s.delivered_at, r.id"#,
        organisation_id,
        month,
    )
    .fetch_all(executor)
    .await
}

pub async fn list(executor: impl PgExecutor<'_>, organisation_id: Option<Uuid>) -> Result<Vec<CarrierStatement>, sqlx::Error> {
    let rows = rows(executor, organisation_id, None).await?;
    let months = rows.chunk_by(|one, next| (one.organisation_id, &one.month) == (next.organisation_id, &next.month));
    let statements = months.map(|month| {
        let lines: Vec<StatementLine> = month.iter().map(Row::line).collect();
        let sum = |part: fn(&StatementLine) -> Decimal| lines.iter().map(part).sum();
        CarrierStatement {
            organisation_id: month[0].organisation_id,
            carrier: month[0].carrier.clone(),
            statement: Statement {
                month: month[0].month.clone(),
                gross: sum(|line| line.gross),
                commission: sum(|line| line.commission),
                net: sum(|line| line.net),
                is_over: month[0].is_over,
                paid_at: month[0].paid_at,
                lines,
            },
        }
    });
    Ok(statements.collect())
}

/// Records that an admin paid a month. Returns `false`, and changes nothing, if it is not over, was paid
/// before, or has another amount.
pub async fn pay(connection: &mut PgConnection, organisation_id: Uuid, paid: &StatementPaid, admin_id: Uuid) -> Result<bool, sqlx::Error> {
    let rows = rows(&mut *connection, Some(organisation_id), Some(&paid.month)).await?;
    let net: Decimal = rows.iter().map(|row| row.line().net).sum();
    if rows.is_empty() || !rows[0].is_over || net != paid.amount {
        return Ok(false);
    }
    // Waits for whoever is paying the same month.
    let stored = sqlx::query!(
        "INSERT INTO carrier_payments (id, organisation_id, month, euros, reference, sent_by) VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (organisation_id, month) DO NOTHING",
        Uuid::new_v4(),
        organisation_id,
        paid.month,
        net,
        paid.transaction.trim(),
        admin_id,
    )
    .execute(&mut *connection)
    .await?;
    if stored.rows_affected() == 0 {
        return Ok(false);
    }
    for row in &rows {
        let euros = row.line().net;
        let entries = [Entry::of(LedgerAccount::Carrier, organisation_id, euros), Entry::new(LedgerAccount::Cash, -euros)];
        ledger::record(connection, row.request_id, &entries).await?;
    }
    Ok(true)
}
