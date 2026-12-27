use crate::session::error_text;
use common::client;
use common::model::enums::ShopperStatus;
use common::model::shopper::{Shopper, ShopperApplication, ShopperDecision, ShopperMember, Suspension};
use common::routes::{ABS_ADMIN_SHOPPERS, abs_shopper_status, abs_suspension};
use leptos::prelude::*;
use ui::action::Action;
use ui::style::BUTTON;
use uuid::Uuid;

const DECISIONS: [(ShopperStatus, &str); 3] = [
    (ShopperStatus::Approved, "Approve"),
    (ShopperStatus::Rejected, "Reject"),
    (ShopperStatus::Suspended, "Suspend the shopper"),
];

fn status_name(status: ShopperStatus) -> &'static str {
    match status {
        ShopperStatus::Pending => "waiting for a decision",
        ShopperStatus::Approved => "approved",
        ShopperStatus::Rejected => "rejected",
        ShopperStatus::Suspended => "suspended",
    }
}

#[component]
pub fn ShoppersPage() -> impl IntoView {
    let action = Action::default();
    let shoppers = RwSignal::new(None::<Vec<Shopper>>);
    let refresh = move || action.load(client::get(ABS_ADMIN_SHOPPERS), shoppers);
    Effect::new(move |_| refresh());
    let decide = move |id: Uuid, status: ShopperStatus, application: ShopperApplication| {
        let question = match status {
            ShopperStatus::Suspended => {
                "Nobody in this organisation can work any more. Its offers will be withdrawn, even those that customers accepted but have not paid yet. The owner and these customers will be told. Continue?"
            }
            _ => "The shopper will be told. Continue?",
        };
        if window().confirm_with_message(question).unwrap_or(false) {
            action.run(async move { client::put_empty(&abs_shopper_status(id), &ShopperDecision { status, application }).await }, move |()| {
                refresh()
            });
        }
    };
    // The organisations that nobody could work for without this person.
    let deserted_without = move |user_id: Uuid| {
        let others_work = |shopper: &Shopper| shopper.members.iter().any(|member| !member.suspended && member.user_id != user_id);
        let is_member = |shopper: &Shopper| shopper.members.iter().any(|member| member.user_id == user_id);
        shoppers.with_untracked(|list| {
            let deserted = list
                .iter()
                .flatten()
                .filter(|shopper| shopper.status == ShopperStatus::Approved && is_member(shopper) && !others_work(shopper));
            deserted.map(|shopper| shopper.name.clone()).collect::<Vec<_>>()
        })
    };
    let suspend = move |member: ShopperMember| {
        let suspended = !member.suspended;
        let deserted = deserted_without(member.user_id);
        let locked_out = "This person will be logged out, and can't log in any more, not even for a carrier. Their own requests that wait for payment will be cancelled.";
        let question = match (suspended, deserted.is_empty()) {
            (false, _) => "This person will be able to log in again. Continue?".to_owned(),
            (true, true) => format!("{locked_out} Offers stay, because others are active. Continue?"),
            (true, false) => format!(
                "{locked_out} Nobody else is active in {}: its offers will be withdrawn, even those that customers accepted but have not paid yet. These customers will be told. Continue?",
                deserted.join(", ")
            ),
        };
        if window().confirm_with_message(&question).unwrap_or(false) {
            let path = abs_suspension(member.user_id);
            action.run(async move { client::put_empty(&path, &Suspension { suspended }).await }, move |()| refresh());
        }
    };
    let row = move |shopper: Shopper| {
        let (id, status) = (shopper.organisation_id, shopper.status);
        let member_row = move |member: ShopperMember| {
            let label = if member.suspended { "Restore this account" } else { "Suspend this account" };
            let phone = member.phone.as_ref().map(|phone| phone.as_str().to_owned()).unwrap_or_default();
            let role = if member.owner { "owner" } else { "associate" };
            let state = if member.suspended { ", suspended" } else { "" };
            let details = format!("{} ({role}{state}) - {} - {phone}", member.name, member.email);
            view! {
                <li class="flex flex-wrap items-center gap-4">
                    <span class="grow">{details}</span>
                    <button class="underline" disabled=move || action.pending.get() on:click=move |_| suspend(member.clone())>{label}</button>
                </li>
            }
        };
        let application = StoredValue::new(shopper.application.clone());
        let decisions = DECISIONS.into_iter().filter(|(next, _)| status.can_become(*next));
        view! {
            <li class="flex max-w-3xl flex-col gap-2 rounded border border-ink/30 p-4">
                <h2 class="font-bold">{shopper.name} " - " {status_name(status)}</h2>
                <p>"Buys in " {shopper.application.country}</p>
                <p class="whitespace-pre-line">{shopper.application.presentation}</p>
                <ul class="flex flex-col gap-2">{shopper.members.into_iter().map(member_row).collect_view()}</ul>
                <div class="flex gap-4">
                    {decisions.map(|(next, label)| view! { <button class=BUTTON disabled=move || action.pending.get() on:click=move |_| decide(id, next, application.get_value())>{label}</button> }).collect_view()}
                </div>
            </li>
        }
    };
    view! {
        <h1 class="mb-4 text-3xl">"Shoppers"</h1>
        <p role="alert">{move || action.error.get().map(error_text)}</p>
        {move || shoppers.get().map(|list| match list.is_empty() {
            true => view! { <p>"Nobody has applied yet."</p> }.into_any(),
            false => view! { <ul class="flex flex-col gap-4">{list.into_iter().map(row).collect_view()}</ul> }.into_any(),
        })}
    }
}
