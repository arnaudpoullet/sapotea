# Payments and orders

A customer accepts an offer by paying it. Then the shopper confirms and buys, and admins send advances, balances and refunds by hand. The business rules are in the [specification](../../plans/sapotea-specification.md), sections 2 and 3.

## From payment to order

1. `POST /api/requests/{id}/payments` starts a payment for one option. The request stays open. Choosing another option cancels the first payment.
2. The customer pays. With a transfer, they then say "I have paid", which holds the offer (`reserved`) until an admin has looked for the money.
3. The money arrives: an admin enters it, or a provider calls `/api/webhooks/payments/{provider}`. Both call `settle`, in `handlers/payments.rs`.
4. `settle` accepts the offer and starts the shopper's time, or creates a refund.
5. The shopper confirms that the goods are in the shop, which creates the advance, then buys and enters the order number.

## Rules

- **`settle` is the only place that decides what money does.** For an offer, it accepts the exact amount, sent before the offer ended, for an open request. For a [price difference](parcels.md#price-differences), it accepts the exact amount while the difference is due and the customer is not suspended. Anything else is refunded in full. Never add a third outcome, such as a partial payment.
- Money can arrive for any payment, even a cancelled or rejected one. Never refuse to record it: refund it.
- A confirmation can arrive twice: the transaction's number tells. A payment gets its money once. Another transaction for it becomes a payment of its own, which is refunded, unless its price difference is still due. An admin has to say that it is another transfer.
- What a customer says they paid stays in the admin's list until someone checked it, even if the offer is gone.
- The commission, the advance and the price tolerance are copied to `orders` when the money arrives. Never read them from the settings later.
- Before the order, only `orders::refund` ends a paid request. It creates the refund and cancels an advance that was not sent.
- The carrier's check creates the shopper's balance. From then on, the item's price can no longer be verified.
- Every movement of money goes through `ledger::record`, whose entries sum to zero, in euros. An advance that was sent and then lost shows as "to recover".
- A customer can always tell us that they paid, even if they left the page, an admin found nothing, or the offer is gone. If the offer has only run out of time, it is held again.
- An admin records money after sending it. So an advance is recorded with the amount that was sent, even if the order was refunded meanwhile.
- Never log or audit a transaction number, an amount's sender or their phone number. The audit log holds the request's reference.

## Locks

Lock the request, the customer, the shopper, the payment, the offers, then the payouts. [Parcels](parcels.md#locks) come after. A foreign key to the request locks it too, so writing a payout or a ledger entry needs the request first. Lock the customer and the shopper only while the request is open: whoever stops a shopper locks the shopper first, and their paid requests next.

## Providers

`server/src/payments/` hides the provider. `mod.rs` has the interface, and each provider has its own file.

| `PAYMENT_PROVIDER` | Use |
|---|---|
| `manual` (default) | The customer sends a transfer, and an admin checks it |
| `stub` | A fake provider, with a page to pay or fail. The server refuses to start with it unless `ENV` is `local` or `staging` |

To add one:

1. Add it to `PaymentProvider`, in Rust and in Postgres.
2. Add its file and its variant of `Payments`. `checkout` says where the customer pays. `read_webhook` checks the signature on the raw body, then returns what was collected.
3. Don't trust a webhook's amount or status unless it is signed. Otherwise, ask the provider.
4. Keep its name in its file, its variables and the stored value.

Payments started with the old provider still get their money through its webhook only while it is configured. Wait until none is pending before you switch.

## Set it up

| Variable | Value |
|---|---|
| `PAYMENT_PROVIDER` | Optional, `manual` by default |
| `PAYMENT_ORANGE_MONEY_NUMBER` | Our Orange Money number, with its country code |
| `PAYMENT_WAVE_NUMBER` | Our Wave number, with its country code |

With neither number, customers can't pay, and the server logs an error when it starts. An admin should check the "Payments" page several times a day: a customer's offer is held meanwhile.
