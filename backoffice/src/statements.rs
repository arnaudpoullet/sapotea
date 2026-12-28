//! What Sapotea owes the carrier, month by month.

use crate::i18n::{t, use_i18n};
use crate::organisations::organisation_page;
use crate::session::error_text;
use common::client;
use common::format::money;
use common::model::access::Permission;
use common::model::enums::OrganisationKind;
use common::model::places::EURO;
use common::model::statement::{Statement, StatementLine};
use common::routes::abs_statements;
use leptos::prelude::*;
use ui::action::Action;
use ui::time::date_text;
use uuid::Uuid;

#[component]
pub fn StatementsPage() -> impl IntoView {
    organisation_page(|membership| {
        let shown = membership.kind == OrganisationKind::Carrier && membership.allows(Permission::StatementsView);
        shown.then(|| view! { <Statements organisation_id=membership.organisation_id/> })
    })
}

#[component]
fn Statements(organisation_id: Uuid) -> impl IntoView {
    let i18n = use_i18n();
    let action = Action::default();
    let list = RwSignal::new(None::<Vec<Statement>>);
    Effect::new(move |_| action.load(async move { client::get(&abs_statements(organisation_id)).await }, list));
    let row = |line: StatementLine| {
        view! {
            <tr class="border-t border-ink/30">
                <td class="p-2">{date_text(line.delivered_at)}</td>
                <td class="p-2">{line.reference}</td>
                <td class="p-2 text-right">{money(line.gross, EURO)}</td>
                <td class="p-2 text-right">{money(line.commission, EURO)}</td>
                <td class="p-2 text-right">{money(line.net, EURO)}</td>
            </tr>
        }
    };
    let month = move |statement: Statement| {
        let Statement { is_over, paid_at, .. } = statement;
        view! {
            <li class="max-w-3xl rounded border border-ink/30 p-4">
                <h3 class="font-bold">{statement.month} " - " {money(statement.net, EURO)}</h3>
                <p>{move || match paid_at {
                    Some(at) => view! { {t!(i18n, transport.paid_on)} " " {date_text(at)} }.into_any(),
                    None if is_over => t!(i18n, transport.to_be_paid).into_any(),
                    None => t!(i18n, transport.current_month).into_any(),
                }}</p>
                <div class="overflow-x-auto">
                    <table class="w-full text-left">
                        <thead><tr>
                            <th class="p-2">{t!(i18n, transport.delivered_on)}</th>
                            <th class="p-2">{t!(i18n, transport.order)}</th>
                            <th class="p-2 text-right">{t!(i18n, transport.gross)}</th>
                            <th class="p-2 text-right">{t!(i18n, transport.commission)}</th>
                            <th class="p-2 text-right">{t!(i18n, transport.net)}</th>
                        </tr></thead>
                        <tbody>{statement.lines.into_iter().map(row).collect_view()}</tbody>
                        <tfoot><tr class="border-t border-ink font-bold">
                            <td class="p-2" colspan="2">{t!(i18n, transport.total)}</td>
                            <td class="p-2 text-right">{money(statement.gross, EURO)}</td>
                            <td class="p-2 text-right">{money(statement.commission, EURO)}</td>
                            <td class="p-2 text-right">{money(statement.net, EURO)}</td>
                        </tr></tfoot>
                    </table>
                </div>
            </li>
        }
    };
    view! {
        <h2 class="my-4 text-xl">{t!(i18n, transport.statements)}</h2>
        <p class="my-4 max-w-xl">{t!(i18n, transport.statements_hint)}</p>
        <p role="alert">{move || action.error.get().map(|code| error_text(i18n.get_locale(), code))}</p>
        <ul class="flex flex-col gap-4">{move || list.get().unwrap_or_default().into_iter().map(month).collect_view()}</ul>
        <Show when=move || list.with(|list| list.as_ref().is_some_and(Vec::is_empty))><p>{t!(i18n, transport.no_statement)}</p></Show>
    }
}
