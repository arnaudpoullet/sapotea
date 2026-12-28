//! What we owe carriers for the parcels they delivered, month by month.

use crate::session::error_text;
use common::client;
use common::format::money;
use common::model::places::EURO;
use common::model::statement::{CarrierStatement, StatementPaid};
use common::routes::{ABS_ADMIN_STATEMENTS, abs_statement_payment};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use ui::action::Action;
use ui::style::{BUTTON, INPUT};
use ui::time::date_text;

#[component]
pub fn StatementsPage() -> impl IntoView {
    let action = Action::default();
    let list = RwSignal::new(None::<Vec<CarrierStatement>>);
    let reload = Callback::new(move |()| action.load(client::get(ABS_ADMIN_STATEMENTS), list));
    Effect::new(move |_| reload.run(()));
    view! {
        <h1 class="text-3xl">"Carrier statements"</h1>
        <p class="my-4 max-w-xl">"An order counts in the month it was delivered. Once the month is over, send the amount from our account, then enter the transaction number."</p>
        <p role="alert">{move || action.error.get().map(error_text)}</p>
        <ul class="flex flex-col gap-4">{move || list.get().unwrap_or_default().into_iter().map(|one| view! { <StatementCard one action reload/> }).collect_view()}</ul>
        <Show when=move || list.with(|list| list.as_ref().is_some_and(Vec::is_empty))><p>"Nothing was delivered yet."</p></Show>
    }
}

#[component]
fn StatementCard(one: CarrierStatement, action: Action, reload: Callback<()>) -> impl IntoView {
    let CarrierStatement { organisation_id, carrier, statement } = one;
    let transaction = RwSignal::new(String::new());
    let amount = statement.net;
    let month = StoredValue::new(statement.month.clone());
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let paid = StatementPaid {
            month: month.get_value(),
            amount,
            transaction: transaction.get_untracked(),
        };
        action.run(async move { client::post_empty(&abs_statement_payment(organisation_id), &paid).await }, move |()| reload.run(()));
    };
    let status = match (statement.paid_at, statement.is_over) {
        (Some(at), _) => format!("Paid on {}", date_text(at)),
        (None, true) => "To be paid".into(),
        (None, false) => "Not over yet".into(),
    };
    let lines = statement.lines.into_iter().map(|line| {
        view! { <li>{date_text(line.delivered_at)} " - " {line.reference} " - " {money(line.gross, EURO)} " less " {money(line.commission, EURO)} " = " {money(line.net, EURO)}</li> }
    });
    view! {
        <li class="flex max-w-3xl flex-col gap-2 rounded border border-ink/30 p-4">
            <h2 class="font-bold">{carrier} " - " {statement.month} " - " {money(amount, EURO)}</h2>
            <p>{status}</p>
            <p>{money(statement.gross, EURO)} " for transport, less our commission of " {money(statement.commission, EURO)}</p>
            <details><summary>"Orders"</summary><ul>{lines.collect_view()}</ul></details>
            {(statement.is_over && statement.paid_at.is_none()).then(|| view! {
                <form class="flex flex-wrap items-end gap-4" on:submit=submit>
                    <label class="flex flex-col gap-1">"Transaction number" <input class=INPUT required maxlength="100" bind:value=transaction/></label>
                    <button class=BUTTON disabled=move || action.pending.get()>"Paid"</button>
                </form>
            })}
        </li>
    }
}
