# Transport and delivery

A checked parcel joins an expedition, flies or sails to the destination country, and reaches its customer, who gives a code against it. The carrier is then paid by the month. The business rules are in the [specification](../../plans/sapotea-specification.md), sections 2 to 5 and 7. What happens before is in [Parcels](parcels.md).

## From the warehouse to the customer

| Status | Set by |
|---|---|
| `packing` | A member adds the parcel to an expedition, which creates its `shipping` and `container` |
| `shipped`, `arrived` | The expedition leaves or arrives, with everything in it |
| `delivering` | The courier in charge leaves with it, or operations send it to the pickup point |
| `ready` | The pickup point has it. Not for home deliveries |
| `delivered` | The customer's code, or an admin who says why. The request becomes `closed` |

`shippings::set_status` is the only place that changes a status, and stores every change in `shipping_events`.

## Rules

- **What may join an expedition:** a received parcel of an order that nothing holds, with the same carrier, transport mode, store country and destination country (`expeditions::candidates`). After that, nobody can check it again, unless it is taken out first.
- **The label shows the carrier, the route and air or sea** above the barcode, which is the reference. The route comes from the store and the city, never from the reference.
- **The view `holds` says why a parcel can't go on:** an open problem, a price difference to pay, or too many failed deliveries. No step passes a hold, except the arrival of an expedition that has left.
- **Who sees the customer:** operations and the courier in charge see the name, address and phone number. A pickup point sees the name. Finance and support see nothing. Handlers answer `NotFound` to a member who may not handle a parcel.
- **Whoever has the parcel can report it damaged or lost:** operations at any time, its courier, or the staff of its pickup point once it is sent there (`deliveries::report`).
- **After the carrier's check, an admin ends every problem:** the parcel is delivered anyway, or the customer is refunded. `orders::refund_loss` leaves the shopper's money, takes back what the carrier would have earned, and charges the rest to our commission. The request becomes `refunded`, but the shopper sees a finished order.
- Too many failed deliveries hold the parcel until an admin lets the courier try again, with a corrected address if needed, in the same city.

## The code

`delivery_code::code` computes it from a server secret, the shipping and a version. It is never stored, so never write it anywhere.

- The customer sees it once the parcel can be handed over: on their request's page and in the message.
- After too many wrong codes (`settings.delivery_code_attempts`), even the right one is refused with `CodeLocked`. An admin sends another, which raises the version.
- A wrong code is saved in `code_attempts` before the error is returned. Keep this order, or nobody ever runs out of tries.
- Changing `JWT_SECRET` changes every code that is waiting. The customer's page shows the new one, but the old message is wrong.

## Statements

An order counts in the month it was delivered, in UTC. `statements::list` computes everything from the deliveries, so nothing is stored until an admin pays: only a month that is over, once, and for the exact amount on their page. The amount is the transport and its price difference, less the commission, rounded like the ledger.

## Kept for statistics

No screen shows them yet:

- `problems`: the kind, the note, when and by whom it was opened and closed, and its `outcome`: `checked` again, `replaced` by another report, `delivered_anyway` or `refunded`. The item leads to its carrier.
- `delivery_attempts` with their reason, `code_attempts`, `shipping_events`, `shippings.override_reason`.

## Locks

Lock the request first: it serialises everything that happens to its parcel, so a shipping needs no lock of its own. Then the expedition. Departure and arrival lock all their requests by id, then the expedition, and give up with `Outdated` if a parcel joined meanwhile.

Never log or audit a code, a name, an address, a note or an expedition's reference.
