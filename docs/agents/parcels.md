# Parcels

Once a shopper has bought the goods, the store sends a parcel to the carrier. The carrier checks it, and that check releases the shopper's balance. The business rules are in the [specification](../../plans/sapotea-specification.md), sections 3 to 5. What follows is in [Transport and delivery](delivery-to-customers.md).

## From purchase to reception

1. `orders::purchase` creates one transport order with one item, at `created`.
2. The shopper enters, once, the store's tracking link, its number and the delivery company. Later, only an admin changes them: `awaiting_reception`. The number is registered with the tracking provider in the same request.
3. The delivery company brings it, or a member of the carrier says that it is there: `delivered_to_warehouse`.
4. A member checks it, with its real type, size and weight: `received`. `handlers/parcels.rs::check` does everything that follows: it closes the open problem, stores the price difference, and creates the balance.

## Rules

- **A status only goes forwards.** `parcels::advance` and `parcels::put_at` are the only places that change it. Every change is stored in `item_events`.
- **A problem is a flag beside the status**, not a status. An item has one open problem at most: another report replaces it, and a check closes it. Once the parcel was checked and has joined an expedition, [an admin decides](delivery-to-customers.md#rules).
- The balance is created by the first check only: the shopper's price, less the commission and the advance. A later problem does not touch it. If an advance is recorded with another amount before the balance is sent, the balance follows it.
- The shopper reads the carrier's note. The customer only learns that there is a problem, and the carrier sees who the customer is only after the check.
- Every member sees the parcels that no site has yet. Once a site has one, members who are limited to other sites no longer find it.
- A parcel is received at an active office or warehouse of the carrier, in the store's country.
- Never log or audit a tracking number, a tracking link or a note. Don't put a number in a URL either, because URLs are logged.

## Price differences

- `offer_options.rate_card` keeps the carrier's prices as they were at the offer. The check prices the real parcel with them, and with the offer's exchange rate, never with today's. For the same reason, the dimensions of a package size can't change once an offer or a parcel uses it (`SizeUsed`): deactivate it and add another.
- A lighter parcel gives nothing back. Below `currencies.min_difference`, the difference is `absorbed`: our commission pays the carrier. Otherwise it is `due`, and the customer pays it like an offer, with no time limit.
- A new check replaces a difference that is still due, unless the customer says they paid it. Then an admin has to look for the money first (`PaymentChecking`). A customer can still declare a payment for a cancelled difference, and its money goes back. A new check never changes what was paid or absorbed.
- Suspending a customer cancels what they had not finished paying, and their money goes back. The difference stays due, and the request gets the flag `suspended_customer`. An admin restores the account, or has our commission pay (`differences::waive`). Suspending the shopper changes nothing.
- A lost or damaged parcel cancels a difference that is due or paid, and refunds it (`differences::cancel`). One that we absorbed stays. The next check makes a new one.
- A parcel that no rule prices is refused with `NoPrice`, and nothing changes.
- A payment with a `difference_id` is not for the offer. Queries about "the payment of a request" must say which one they want.

## Tracking

The [architecture](architecture.md#tracking-providers) explains how the provider is hidden.

- Never call the provider while holding a lock. Save first, call, then store the answer if the tracker is still the same.
- A webhook only tells us to ask: its signature does not cover its content. `tracking::receive` fetches the status from the provider's API.
- Two orders can share a parcel, so several trackers can have one provider id. Tell the provider to stop only when none is left.
- Each hour, `/api/tasks/update-tracking` registers the numbers that the provider could not take, and asks about those without news for a day.
- Without a provider, links still work and the carrier says when a parcel arrives.
- Send the provider the number and the delivery company, and nothing about the order.
- Never follow a number with another company than the one that was entered, unless the link leads to that company's site. When the provider doesn't know the name for this number, nobody follows the parcel until an admin corrects it. Only an admin can leave the choice to the provider.

| Variable | Value |
|---|---|
| `TRACKING_PROVIDER` | Optional: `trackingmore` by default. `stub` is a fake one, and the server refuses to start with it unless `ENV` is `local` or `staging` |
| `TRACKINGMORE_API_KEY` | From TrackingMore's dashboard. Without it, nothing is followed |
| `TRACKINGMORE_WEBHOOK_SECRET` | From the same place. The webhook's address is `https://<domain>/api/webhooks/tracking/trackingmore` |

Each registered number costs a credit. A shopper can ask which companies may carry a number 60 times an hour.

In a test environment, the stub follows the numbers that start with `TEST`, whatever `TRACKING_PROVIDER` says, and an admin can move their parcels from the request's page ([staging](delivery.md#staging)). Or post `{"id": "stub-<number>", "status": "delivered"}` to `/api/webhooks/tracking/stub` with the header `x-stub-key: stub`.

## Locks

Lock the request, the payment, the offers, the payouts, the item, then the tracker and the price difference. `parcels::lock` takes the request and the item in that order.
