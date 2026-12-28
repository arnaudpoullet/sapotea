//! Money that customers send, and money that we send.

use crate::session::error_text;
use crate::testing::TestPaymentArea;
use common::client;
use common::format::{duration, money};
use common::model::enums::{PaymentStatus, PayoutKind, PayoutStatus};
use common::model::error::ErrorCode;
use common::model::money::parse;
use common::model::payment::{AdminPayment, Payout, PayoutSent, Receipt, Recovery};
use common::model::places::EURO;
use common::routes::{ABS_ADMIN_RECOVERIES, ADMIN_MOUNT, abs_admin_payments, abs_payment_receipt, abs_payment_rejection, abs_payout_sent, abs_payouts};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos_router::components::A;
use strum::IntoEnumIterator;
use ui::action::Action;
use ui::style::{BUTTON, INPUT, LINK};
use ui::time::{now, parse_minute};
use uuid::Uuid;

const CARD: &str = "flex max-w-3xl flex-col gap-2 rounded border border-ink/30 p-4";
const LABEL: &str = "flex flex-col gap-1";

fn since(at: i64) -> String {
    duration(now() - at, "d")
}

fn request_link(request_id: Uuid, reference: String) -> impl IntoView {
    view! { <A href=format!("{ADMIN_MOUNT}/requests/{request_id}") attr:class=LINK>{reference}</A> }
}

fn payment_status_name(status: PaymentStatus, is_declared: bool) -> &'static str {
    match status {
        PaymentStatus::Started => "started",
        PaymentStatus::Declared => "to check",
        PaymentStatus::Accepted => "received",
        PaymentStatus::Refunded => "received, and refunded",
        PaymentStatus::Cancelled if is_declared => "to check - nothing is left to pay, so the money will be refunded",
        PaymentStatus::Cancelled => "replaced or cancelled",
        PaymentStatus::Rejected => "not found",
    }
}

#[component]
pub fn PaymentsPage() -> impl IntoView {
    let action = Action::default();
    let search = RwSignal::new(String::new());
    let page = RwSignal::new(0_i64);
    let list = RwSignal::new(None::<Vec<AdminPayment>>);
    let reload = Callback::new(move |()| {
        let path = abs_admin_payments(&search.get_untracked(), page.get_untracked());
        action.load(async move { client::get(&path).await }, list);
    });
    Effect::new(move |_| {
        page.track();
        reload.run(());
    });
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        page.set(0);
    };
    let is_empty = move || list.with(|list| list.as_ref().is_some_and(Vec::is_empty));
    view! {
        <h1 class="text-3xl">"Payments"</h1>
        <p class="my-4 max-w-xl">"Look for each transfer in our mobile money account, then enter exactly what arrived. The exact amount, sent in time, accepts the offer. An extra for a heavier parcel has no time limit. Anything else is refunded."</p>
        <p role="alert">{move || action.error.get().map(error_text)}</p>
        <form class="my-4 flex flex-wrap items-end gap-4" on:submit=submit>
            <label class=LABEL>"Request reference" <input class=INPUT placeholder="FRSN-7K2M9Q" bind:value=search/></label>
            <button class=BUTTON>"Search"</button>
        </form>
        <ul class="flex flex-col gap-4">{move || list.get().unwrap_or_default().into_iter().map(|payment| view! { <PaymentCard payment action reload/> }).collect_view()}</ul>
        <Show when=is_empty><p>"No payments here."</p></Show>
        <div class="my-4 flex gap-4">
            <button class="underline disabled:opacity-50" disabled=move || page.get() == 0 on:click=move |_| page.update(|page| *page -= 1)>"Previous"</button>
            <button class="underline disabled:opacity-50" disabled=is_empty on:click=move |_| page.update(|page| *page += 1)>"Next"</button>
        </div>
    }
}

#[component]
fn PaymentCard(payment: AdminPayment, action: Action, reload: Callback<()>) -> impl IntoView {
    let AdminPayment {
        id,
        status,
        declared_at,
        total,
        currency,
        ..
    } = payment;
    let test_currency = currency.clone();
    let is_received = matches!(status, PaymentStatus::Accepted | PaymentStatus::Refunded);
    let to_check = declared_at.is_some() && matches!(status, PaymentStatus::Declared | PaymentStatus::Cancelled);
    let (amount, paid_at, reference) = (RwSignal::new(String::new()), RwSignal::new(String::new()), RwSignal::new(String::new()));
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let read = || {
            Some(Receipt {
                amount: parse(&amount.get_untracked())?,
                paid_at: parse_minute(&paid_at.get_untracked())?,
                reference: reference.get_untracked(),
                another: is_received,
            })
        };
        let receipt = read().ok_or(ErrorCode::InvalidValue);
        // Nothing takes a refund back.
        let is_wrong = receipt.as_ref().is_ok_and(|receipt| is_received || receipt.amount != total);
        let question = "This is not the amount to pay, or a further transfer. It will be refunded, and the customer told. Is what you entered right?";
        if is_wrong && !window().confirm_with_message(question).unwrap_or(false) {
            return;
        }
        action.run(async move { client::post_empty(&abs_payment_receipt(id), &receipt?).await }, move |()| reload.run(()));
    };
    let reject = move |_| {
        if window().confirm_with_message("No transfer matches? The customer is told, and may pay again.").unwrap_or(false) {
            action.run(async move { client::post_empty(&abs_payment_rejection(id), &()).await }, move |()| reload.run(()));
        }
    };
    let form = view! {
        <form class="flex flex-wrap items-end gap-4" on:submit=submit>
            <label class=LABEL>{format!("Amount received, in {currency}")} <input class=INPUT required inputmode="decimal" bind:value=amount/></label>
            <label class=LABEL>"Sent at (UTC, the time in Dakar)" <input class=INPUT type="datetime-local" required bind:value=paid_at/></label>
            <label class=LABEL>"Transaction number" <input class=INPUT required maxlength="100" bind:value=reference/></label>
            <button class=BUTTON disabled=move || action.pending.get()>"Received"</button>
            {to_check.then(|| view! { <button type="button" class="underline" disabled=move || action.pending.get() on:click=reject>"Not found"</button> })}
        </form>
    };
    view! {
        <li class=CARD>
            <h2 class="font-bold">{request_link(payment.request_id, payment.reference)} " - " {payment.is_difference.then_some("extra for a heavier parcel - ")} {money(payment.total, &currency)} " - " {payment_status_name(status, declared_at.is_some())}</h2>
            <p>{payment.customer} {payment.payer_phone.map(|phone| format!(" - paid from {}", phone.as_str()))}</p>
            <p>{match declared_at {
                Some(at) => format!("Says they paid {} ago", since(at)),
                None => format!("Started {} ago", since(payment.created_at)),
            }}</p>
            {payment.received.map(|received| view! { <p>"Received: " {money(received, &currency)} " - " {payment.provider_reference}</p> })}
            {match (is_received, to_check) {
                (true, _) => view! { <details><summary>"Another transfer arrived"</summary>{form}</details> }.into_any(),
                (false, true) => form.into_any(),
                // Rarely needed: the customer paid without saying so.
                (false, false) => view! { <details><summary>"The money arrived anyway"</summary>{form}</details> }.into_any(),
            }}
            <TestPaymentArea payment_id=id total currency=test_currency done=reload/>
        </li>
    }
}

fn payout_status_name(status: PayoutStatus) -> &'static str {
    match status {
        PayoutStatus::Due => "To send",
        PayoutStatus::Sent => "Sent",
        PayoutStatus::Cancelled => "Cancelled",
    }
}

#[component]
pub fn PayoutsPage() -> impl IntoView {
    let action = Action::default();
    let status = RwSignal::new(PayoutStatus::Due);
    let list = RwSignal::new(None::<Vec<Payout>>);
    let recoveries = RwSignal::new(None::<Vec<Recovery>>);
    let reload = Callback::new(move |()| {
        let path = abs_payouts(status.get_untracked());
        action.load(async move { client::get(&path).await }, list);
        action.load(client::get(ABS_ADMIN_RECOVERIES), recoveries);
    });
    Effect::new(move |_| {
        status.track();
        reload.run(());
    });
    let statuses = PayoutStatus::iter().map(|status| view! { <option value=status.as_ref().to_owned()>{payout_status_name(status)}</option> });
    let choose = move |value: String| {
        if let Ok(chosen) = value.parse() {
            status.set(chosen);
        }
    };
    let owed = |recovery: Recovery| view! { <li>{request_link(recovery.request_id, recovery.reference)} " - " {recovery.shopper} " - " {money(recovery.euros, EURO)}</li> };
    view! {
        <h1 class="text-3xl">"Payouts"</h1>
        <p class="my-4 max-w-xl">"Send each amount from our account, then enter the transaction number."</p>
        <p role="alert">{move || action.error.get().map(error_text)}</p>
        <label class="my-4 flex items-center gap-4">"Status"
            <select class=INPUT on:change:target=move |event| choose(event.target().value())>{statuses.collect_view()}</select>
        </label>
        <ul class="flex flex-col gap-4">{move || list.get().unwrap_or_default().into_iter().map(|payout| view! { <PayoutCard payout action reload/> }).collect_view()}</ul>
        <Show when=move || list.with(|list| list.as_ref().is_some_and(Vec::is_empty))><p>"Nothing here."</p></Show>
        <Show when=move || recoveries.with(|list| list.as_ref().is_some_and(|list| !list.is_empty()))>
            <h2 class="mb-4 mt-8 text-xl">"To recover from shoppers"</h2>
            <p class="max-w-xl">"They received an advance, and the order was then refunded."</p>
            <ul>{move || recoveries.get().unwrap_or_default().into_iter().map(owed).collect_view()}</ul>
        </Show>
    }
}

#[component]
fn PayoutCard(payout: Payout, action: Action, reload: Callback<()>) -> impl IntoView {
    let Payout { id, amount, .. } = payout;
    let transaction = RwSignal::new(String::new());
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let sent = PayoutSent {
            amount,
            transaction: transaction.get_untracked(),
        };
        action.run(async move { client::post_empty(&abs_payout_sent(id), &sent).await }, move |()| reload.run(()));
    };
    let kind = match payout.kind {
        PayoutKind::Advance => "Advance to a shopper",
        PayoutKind::Refund => "Refund to a customer",
        PayoutKind::Balance => "Balance to a shopper",
    };
    view! {
        <li class=CARD>
            <h2 class="font-bold">{kind} " - " {money(amount, &payout.currency)} " - " {request_link(payout.request_id, payout.reference)}</h2>
            <p>{payout.receiver} " - " {payout.phone.map(|phone| phone.as_str().to_owned())}</p>
            <p>{match payout.sent_at {
                Some(at) => format!("Sent {} ago - {}", since(at), payout.transaction.unwrap_or_default()),
                None => format!("Since {}", since(payout.created_at)),
            }}</p>
            {(payout.status == PayoutStatus::Cancelled).then(|| view! { <p>"The order was refunded. If the advance had already left, enter its transaction number: the shopper owes it."</p> })}
            {(payout.status != PayoutStatus::Sent).then(|| view! {
                <form class="flex flex-wrap items-end gap-4" on:submit=submit>
                    <label class=LABEL>"Transaction number" <input class=INPUT required maxlength="100" bind:value=transaction/></label>
                    <button class=BUTTON disabled=move || action.pending.get()>"Sent"</button>
                </form>
            })}
        </li>
    }
}
