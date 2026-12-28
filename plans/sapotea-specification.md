# Sapotea — product specification (MVP and core model)

*Consolidated summary · 20 December 2026, updated 23 December 2026 (home delivery) and 27 December 2026 (decisions for the build) · brainstorm between Arnaud and Claude, 1–23 December 2026. Supersedes `sapotea-mvp-scope.md`, `carrier-modules-gap-analysis.md` and `tracking-statuses.md`, which remain as working notes.*

---

## 1. Concept

**Sapotea** lets customers in Africa (Senegal first) get consumer goods bought in Europe (France first).

1. A customer requests one product (one or more units) from a supported store (Zara, IKEA, Decathlon…).
2. Personal shoppers make offers. The customer accepts one and pays Sapotea, which holds the money.
3. The shopper buys the item and has the store ship it straight to the logistics partner (**Senbagage**).
4. Senbagage receives, checks, packs and ships it to Senegal, then delivers it **to the customer's home or to a pickup point**, as chosen by the customer. The customer confirms receipt with a code.

The platform has two sides of equal importance:

- **The marketplace** (customers, shoppers, offers, payments).
- **The carrier back-office**, a product in its own right: each carrier runs its operations there (reception, warehouse, expeditions, tracking, pricing, invoicing). Carriers will also be able to handle **their own direct clients** (e.g. someone sending their own luggage), the same way as Sapotea parcels, distinguished by a tag.

**Vision:** many shoppers worldwide, several carriers, several origin countries and African destinations. **MVP:** France → Senegal, one partner carrier, Sapotea parcels only. That carrier may be Senbagage or another one: wherever this document names Senbagage, it means the partner carrier. Nothing in the product depends on which one it is.

**Legal entity:** an existing Senegalese company, until a dedicated one is created. **Languages:** French and English. **Notifications:** WhatsApp, to users who verified their number. A verified number belongs to one account only, until an admin releases it. What people write to Sapotea on WhatsApp is forwarded to the support address, contact@sapotea.com, which also receives answers to emails. Everyone else gets emails, and so does everyone while WhatsApp is not configured. Account emails (confirmation, password reset, invitations) are always emails.

---

## 2. Marketplace rules

| Topic | Rule |
|---|---|
| Request | One product per request, quantity ≥ 1. Exact reference / URL; variants as free text in the MVP, picked from scraped options later |
| Request reference | The route then a random code: `FRSN-7K2M9Q` goes from France to Senegal. The code alone is unique. No carrier in it: none is chosen yet when the request is made. Rules and statistics use the stored countries, never the reference |
| Product data | **No scraping in the MVP.** Later: product page scraped on the fly, cached and reused, with the scraped price as a reference, then an automated catalogue |
| Shoppers | Anyone can apply; each is checked personally before onboarding. Only trusted shoppers at launch. Suspended if issues recur |
| Offer | Customer sees **one total price**. Shopper price + logistics price (from the carrier's rate card, customs included). The **shopper picks the package size and the type of goods, and estimates the weight**. One live offer per shopper and request: a shopper can withdraw it and make another until the customer accepts |
| Open requests | At most **5 per customer** at once, set by an admin. Paid, expired and cancelled requests don't count |
| Available cities | Only those that an active carrier delivers to, with prices from the store's country |
| Offer too low | Refused if the items cost more than the shopper's price. If the price covers them but not the commission, the shopper is warned |
| City no longer served | An offer cannot be accepted once its carrier no longer delivers there |
| Shopper organisation | A shopper is an organisation with a unique public name and one or more members. The name is the owner's first name by default, with a number if it is taken ("Ada 2"), or "Shopper" and a number if the first name is unknown. An admin approves the organisation with its first user; members invited later need no approval. Carrier members may belong to one too. One live offer per request for the whole organisation. The MVP doesn't show how to change the name or add members |
| Suspended member | An admin can suspend one account. That person is locked out and told nothing more. Shoppers no longer see their open requests. Payments they had not finished are cancelled, and money that arrives anyway is refunded. Suspending a shopper organisation does not stop its members from working for another one. The organisation's offers stay while it has another active member; without one, the organisation is treated as if it were suspended |
| Suspended shopper | Applies to the whole organisation: its offers are withdrawn, even one whose payment is being checked: the customer is told, and can choose another. What it had been paid for but not ordered is refunded in full |
| Cancelling | The customer can cancel a request until they have paid |
| Privacy | A shopper sees the destination city and the delivery mode, never the customer's name, address or phone. The customer sees the shopper organisation's public name |
| Becoming a shopper | An admin approves each application. A rejected shopper can apply again, a suspended one cannot |
| Logistics choice | Customer chooses among logistics options; Senbagage shown as preferred. MVP: Senbagage only |
| Delivery mode | **Home delivery or pickup point**, chosen by the customer in the request (address or pickup point). Only carriers offering that mode in that zone can be chosen. Offers show the price and lead time for the chosen mode. **No switching** between home and pickup point after the offer is accepted |
| Transport mode | **Air or sea**, chosen by the customer, because it sets the price and the delivery time: some prefer to pay less and wait longer. Only the modes the carrier offers can be chosen |
| Banned items | Those banned by the destination country; the shopper must refuse them |
| Request window | Open for offers **7 days max**. Offers arrive until one is accepted or the 7 days end. An expired request can be re-submitted in one click |
| Accepting | **Paying an offer accepts it.** There is no accepted offer that waits for its payment. At first, the customer sends a mobile money transfer and says "I have paid", then an admin looks for the money |
| Payment being checked | "I have paid" holds the offer: it no longer expires, its shopper can't withdraw it, and the request takes no other offer. If the admin finds no money, the hold ends |
| Offer validity | **24 h** for the customer to pay. What counts is when they paid, not when an admin checked it; an offer received just before day 7 keeps its 24 h |
| Shopper deadline | Confirm availability **and** place the order within **12 h** of the payment's confirmation, entering the store order reference. This one limit covers both, even if the advance is late: the shopper then pays out of pocket, and the orders page and messages say so |
| Refunds | Always in full. Unavailable item, 12 h missed, or shopper suspended before ordering → the request is refunded and closed, and can be re-submitted in one click. Money that arrives too late, or a wrong amount → refunded, and the customer can pay again. The app creates the refund by itself, and an admin sends the money |
| Tracking link | Added once by the shopper, with the delivery company, when the store ships. Only an admin can change it later |
| Returns | None: ordering is at the customer's own risk |
| Lost or damaged at the carrier | Once the carrier has checked the parcel, an admin decides: delivered anyway, or refunded in full. With a refund, the shopper keeps their money, the carrier is not paid for that parcel, and Sapotea bears the rest, which it claims from the carrier outside the app |
| Disputes | Flagged on the platform, handled case by case by Sapotea admin |
| Monitoring | No automatic alerts in the MVP: admin filters requests by state and sorts by time in state |

### Request lifecycle (marketplace side)

```
OPEN (offers arrive, each valid 24 h)     → EXPIRED after 7 days without a paid offer
  → PAID                                  (accepts the offer; an admin confirms the Wave / Orange Money transfer)
  → AVAILABILITY CONFIRMED                (an admin may verify the price) ── shopper advance
  → ORDERED                               (store order reference; ≤ 12 h after payment)
  → [tracking statuses take over: section 5]
  → CLOSED                                (when all shippings are delivered)
                                          or REFUNDED if the carrier lost or damaged it

Exits: UNAVAILABLE / 12 h missed / shopper suspended → REFUNDED (full) · DISPUTE → ON HOLD (admin)
```

When the request reaches ORDERED, a **transport order** is created on the carrier side. From then on the customer's timeline shows the tracking statuses.

---

## 3. Money

### Currency

Customers pay in CFA francs (XOF), pegged to the euro at **1 € = 655.957 XOF** (no exchange risk). Shoppers and carriers price in euros. Sapotea absorbs conversion, mobile-money and payout transfer fees inside its commission — to be checked against real Wave / Orange Money / bank fees.

### Collection

Manual Wave / Orange Money transfers at first, checked by an admin. Then payments by API, probably Orange Money through a fintech that is not chosen yet: changing the provider must be easy. Card payments later. Money held manually at first.

No partial payments: the exact amount accepts the offer, and anything else is refunded in full.

### Commission

**8% of the total**, taken from payouts (the customer price stays simple): each payee (shopper, carrier) receives its amount minus 8%.

### Shopper payouts

- **Advance**, paid when availability is confirmed:
    - item price **known for sure** → advance = item price × quantity. "Known for sure" = an admin verified the price the shopper enters (±2%). Later, a scrape does it;
    - otherwise → advance = 80% of the shopper's amount;
    - the commission, the advance % and the price tolerance are those of the day the customer paid;
    - an advance that was sent before the request is refunded shows as "to recover" from the shopper. Nothing is recovered automatically;
    - cap: never more than 92% of the shopper's amount, so the balance always covers the 8%. The offer form warns the shopper if their price would lose them money, and shows "you'll receive X now, Y later".
- **Balance** = shopper's amount − advance − 8%, paid at the **release point**: the first confirmation by someone other than the shopper. With a carrier: when **all items** of the order have passed the carrier's reception check. Shopper self-delivery (later): when the customer collects with the code.
- **Problem** (wrong or incomplete item, damaged, lost) → the balance is withheld until the carrier checks the parcel again and it is fine. The shopper is told at once, with the carrier's note, because they are the one who can act. The admin sees the problem but has nothing to decide in the app: a problem that is never solved is settled outside it for now.
- **After the check has passed**, a lost or damaged parcel is the carrier's responsibility: the shopper is told and keeps the balance.

### Carrier payouts

**Monthly invoice** from the carrier; Sapotea pays it minus 8%.

### Other rules

- **Heavier parcel than announced:** the customer pays the difference (quote at reception − quote at offer, both with the rates of the day of the offer), by the same transfer as an offer. The parcel waits until it is paid, with no time limit.
    - Below a minimum difference (1,000 XOF, set by an admin for each currency), nobody pays and Sapotea absorbs it.
    - A lighter parcel gives nothing back.
    - The shopper's balance does not wait: the item is right, so the check has passed.
    - The parcel is then lost or damaged: the customer owes nothing for its weight, and gets back what they paid for it. If the carrier checks it again and it is fine, they owe it again.
    - The customer is suspended, so they can't pay: the admin sees the request, and either restores the account or lets Sapotea pay the carrier.
    - Once paid or absorbed, the difference no longer changes.
- **Split order:** never changes the price.

### Worked example

Shopper price 80 € (item 70 € + fee), Senbagage price 20 €. Customer pays **100 € = 65,596 XOF**.

| | Price known | Price not known |
|---|---|---|
| Advance | 70.00 € | 64.00 € (80%) |
| Balance at release point | 3.60 € | 9.60 € |
| Senbagage (monthly invoice, −8%) | 18.40 € | 18.40 € |
| Sapotea commission | 8.00 € | 8.00 € |

### Protection against fraud

The holdback rewards ordering the right item; it does not stop a shopper who takes the advance and never orders. That relies on onboarding only trusted shoppers, admin reviewing requests stuck in "ordered without tracking", the carrier signal that a parcel exists, and suspension.

---

## 4. Logistics model: Expedition > Shipping > Container > Item

```
TransportOrder (one per order; source tag: sapotea | direct)
 └── Shipping #1, #2…  (containers sent for this order; what the customer follows and collects)
      └── Container     (package the items are packed into; barcode, weight, dimensions)
           └── Item     (one physical parcel received at the warehouse; barcode, weight, check)

Expedition (the carrier's actual transport: flight or vessel) groups the shippings of many orders.
```

Example: Awa ordered a jacket and shoes, Moussa a lamp.

```
Expedition: flight Paris → Dakar, 22 Dec
├── Awa · Shipping #1 → Container → jacket, shoes
└── Moussa · Shipping #1 → Container → lamp
```

Rules:

- Items are grouped **by order**.
- **Splitting** an order into several shippings (possibly on different expeditions) is supported by the model — a data operation, not a schema change — but **not part of the MVP**. When it comes, the price does not change.
- Moves of items, containers and shippings are kept in history (when, by whom).
- Status changes cascade down: expedition departed → its shippings → containers → items.
- The **price belongs to the transport order**, computed from all its items; shippings and containers carry no price.
- **MVP:** one item, one shipping and one container per order, created automatically. If the store sends several parcels, the carrier accepts the order once everything is there, or reports it as incomplete.

### Store → carrier leg (inbound tracking)

- At order time the shopper enters the store order reference; when the store ships, the tracking link and the delivery company (Colissimo, DHL…), chosen among those that fit the number or typed. **The shopper enters them once; afterwards only an admin can change them**, including when the store sends another parcel.
- Two kinds of link, both supported: a **carrier link** (number read from the URL) or a **store-hosted page** (the shopper types the number shown there; the link is kept for the customer).
- The number is registered with **TrackingMore**, which pushes updates to a Sapotea webhook (signature check, duplicates ignored, daily safety-net poll). TrackingMore is the first provider: switching to another, such as AfterShip, must be easy. WhatsApp to the customer only on meaningful changes.
- One tracking link per order in the MVP; the model allows several.
- Fallback when no trackable number exists: link kept for the customer, carrier updates manually.

### Reception mode (setting per carrier / site)

- **Manual** (MVP): the store carrier's "delivered" sets *Livré à l'entrepôt*; carrier staff set *Colis réceptionné* after the check, which releases the shopper's balance.
- **Automatic** (later, unlikely): the store carrier's "delivered" counts as received, and **the shopper's balance is released on that event** (weaker guarantee: a wrong item is found at collection, where the customer can refuse it before giving the code).

### Last mile: home delivery or pickup point

Both modes are in the MVP, for any carrier.

- **Carrier delivery offer:** each carrier declares which modes it offers (home, pickup point or both) per zone / city, with lead time. A customer can only choose a mode the carrier offers for their destination.
- **Mode fixed per order:** set when the request is created, carried by the transport order. **No switching** between home and pickup point after the offer is accepted.
- **Pickup points:** shared, several carriers can use the same pickup point. An admin creates them, or a carrier suggests one: it stays pending, linked to that carrier, until an admin approves it. Customers never see a pending one. Pickup point staff see only the shippings for their site.
- **Home addresses (Senegal):** street address is often not enough. An address holds city, district, street / description, **landmarks** ("near the pharmacy…"), an optional **GPS pin** set by the customer, and a **phone number** for the courier.
- **Courier:** a carrier user with the Courier role sees their deliveries of the day on a simple mobile view (address, map pin, call the customer) and enters the customer's delivery code to mark the shipping delivered.
- **Failed home delivery** (customer absent, unreachable, wrong address): the courier records the attempt and reason; the customer is notified on WhatsApp to agree a new slot. After 2 failed attempts, the shipping goes on hold and admin decides with the customer (no automatic switch to a pickup point, consistent with the no-switch rule).

---

## 5. Tracking statuses

Two fields: **phase** and **status**; codes prefixed by phase; labels are translations (FR / EN). Customer display: 3-step progress bar with the current status under it.

| Phase | Label | Code | Carried by | Set by |
|---|---|---|---|---|
| Préparation | Commande créée | `PREP_CREATED` | Transport order | System (store order reference entered) |
| Préparation | En attente de réception | `PREP_AWAITING_RECEPTION` | Item | System; inbound carrier events as detail |
| Préparation | Livré à l'entrepôt | `PREP_DELIVERED_TO_WAREHOUSE` | Item | Store's carrier via TrackingMore |
| Préparation | Colis réceptionné | `PREP_RECEIVED` | Item | Carrier staff after check (or automatic mode) |
| Préparation | En préparation | `PREP_PACKING` | Shipping | Carrier staff |
| Transport | Expédié | `TRANSPORT_SHIPPED` | Shipping | Expedition departed |
| Transport | Arrivé à destination | `TRANSPORT_ARRIVED` | Shipping | Expedition arrived |
| Livraison | En cours de livraison | `DELIVERY_IN_PROGRESS` | Shipping | Carrier staff: out for delivery (home) or transfer to the pickup point |
| Livraison | Disponible au point de retrait | `DELIVERY_READY_FOR_PICKUP` | Shipping | Pickup point staff (pickup mode only) |
| Livraison | Livré | `DELIVERY_DELIVERED` | Shipping | Courier or pickup point staff entering the customer's delivery code |

Livraison phase by mode:
- **Home:** *En cours de livraison* (out for delivery) → *Livré*.
- **Pickup point:** *En cours de livraison* (transfer to the pickup point) → *Disponible au point de retrait* → *Livré* (label "Retiré" may be used for this mode).

A failed home delivery attempt is an **incident** on *En cours de livraison* (see exceptions), not a new nominal status.

The transport order shows the least advanced status of its items / shippings. Expeditions have their own internal statuses (planned, departed, arrived).

The arrival status is neutral, and its label may show the country. There is no customs status.

**Problems** are a flag next to the status, so the progress bar never goes backwards. An open one holds the parcel.

| Problem | Reported by | When |
|---|---|---|
| Wrong or incomplete item | Carrier | At reception |
| Damaged | Carrier, incl. the courier or pickup point that has the parcel | Any time |
| Lost | Carrier, incl. the courier or pickup point that has the parcel, or admin | Any time |

- Before the carrier's first check, the shopper solves it with the store. After it, an admin decides.
- It ends when the carrier checks the parcel again and it is fine, before it joins an expedition, or when an admin has it delivered anyway or refunds the customer. How it ended is kept.
- The shopper gets a message with the carrier's note. The customer only sees a neutral line on their request.
- A price difference to pay also holds the parcel. So do too many failed home deliveries, until an admin lets the courier try again.

### Delivery code

Like Uber Eats / Deliveroo, checked against market practice (Uber Eats 4-digit PIN; Amazon 6-digit OTP with 3 attempts for high-value parcels; Mondial Relay 6 digits or QR code for unstaffed lockers):

- **4 random digits per shipping** (never derived from the phone number, which staff can see); length is a setting.
- Shown only to the customer (app + WhatsApp), once the parcel can be handed over. Computed from a server secret and never stored: a hash of 4 digits would protect nothing.
- **3 wrong entries → locked**, until an admin sends a new code. Every attempt logged with user and site.
- Re-sendable / regenerable (old code invalidated).
- *Livré* only via a correct code, or an admin override logged with a reason.
- Later: QR code in the app.

---

## 6. Pricing (flexible)

Carriers must be able to price by **fixed class, real weight or volumetric weight**, depending on parcel type, route and mode, without code changes. Senbagage mostly uses weight / volumetric weight depending on the parcel type (details to get from them).

- **GoodsType** (shared by every carrier: clothes, electronics…) and **PackageSize** (dimensions and a maximum weight). The shopper picks one of each and estimates the parcel's weight, because the parcel does not exist yet
- **RateCard** (carrier, route, mode air | sea, currency, validity)
- **RateRule** (goods type, weight / size range, method: fixed, real weight, volumetric weight, the higher of the two, or volume; divisor, price per kg, per m³ or flat, minimum, priority)
- **Surcharge** (fixed, percentage or per kg), including **last-mile surcharges per delivery mode and zone** (home delivery usually costs more than a pickup point)
- **PriceQuote**: snapshot of inputs (incl. delivery mode and zone), rates, rule used, chargeable weight and result, on every offer and on the transport order at reception. Rate changes never alter past prices, nor the price difference of a parcel received later.

MVP: one rate card for Senbagage, edited by admin.

---

## 7. Roles and permissions

Roles to be finalised later. Principle: **permissions underneath, roles on top**, each membership **scoped to sites**.

### Default carrier back-office roles

| Role | Scope |
|---|---|
| **Owner** | Everything, incl. users, roles, sites, settings |
| **Operations** | Reception and checks, tracking edits, packing, expeditions, labels, delivery code entry |
| **Finance** | Invoices, payments, balances, price configuration; orders read-only, without the customer |
| **Support** | View orders and tracking, without the customer, reply to disputes (messages, photos); no status or money changes |
| **Pickup point** | Only shippings for their site, with the customer's name and nothing else about them: mark arrived, enter delivery code, report a damaged or lost parcel |
| **Courier** | Only the home deliveries assigned to them: address, map pin, call the customer, record a failed attempt, enter delivery code, report a damaged or lost parcel |

### Principles

- Code checks permissions (`tracking.edit`, `pricing.edit`…), never role names → custom roles later without code changes.
- A user can hold several roles; access can be limited to some sites.
- "View" and "edit" are separate for prices.
- **Reserved to Sapotea admins:** delivery code override, refunds, partial payouts, resolving disputes involving money.
- Every action logged (who, what, when, which site).
- Sapotea side: platform admin, support, finance.
- MVP: fixed roles, no role editor.

---

## 8. Carrier back-office modules

| Module | Purpose | MVP |
|---|---|---|
| Clients | Senders and recipients | Sapotea parties only |
| Commandes | Transport orders | Yes (source = sapotea) |
| Entrepôts | Reception, storage, grouping | Reception + check; one container per order |
| Étiquetage | Labels and barcodes | Barcode + order reference, carrier, route and transport mode |
| Expéditions | Air and sea transport | Mode, reference, dates, list of shippings, batch status updates |
| Suivi | Tracking | Yes (inbound via TrackingMore, rest manual) |
| Tarification | Transport fees | One rate card |
| Facturation | Invoices, payments, balances | Monthly statement for the Sapotea invoice: an order counts in the month it is delivered |
| Litiges | Loss, damage, claims | Disputes handled by Sapotea admin |
| Tableau de bord | Activity, KPIs, alerts | State filters; no alerts |
| Reporting | Operations and finance | Later |
| Administration | Agencies, users, rights | Sites, users, fixed roles |

---

## 9. MVP features by interface

### Customer front-office

- Sign up / log in with email; phone number, optionally verified by sending Sapotea a WhatsApp message
- New request: store, URL / reference, variant, quantity, **delivery mode**: home (address with landmarks, optional GPS pin, phone) or pickup point (chosen from those available for the destination)
- My requests: status, time left (7 days), offers with time left to accept (24 h)
- Offers: one total, shopper's rating / history, logistics option and lead time
- Accept and pay → Wave / Orange Money instructions with the exact amount and request reference, then "I have paid" with the number used
- Re-submit an expired request; pay a class difference
- Combined timeline (3-step progress bar); delivery code

### Shopper back-office

- Application and onboarding status
- Open requests (filters: store, country) with time left
- Submit an offer, with payout preview and warnings
- Confirm availability + place order within 12 h (actual store price, order reference) / declare unavailable
- Add the tracking link and the delivery company, once, when the store ships; see live tracking
- Payouts: advances, balances (incl. withheld, with reason), commission

### Carrier back-office (Senbagage)

- Incoming items by reference, with inbound carrier status
- Reception + check (OK / class mismatch with weight / issue with description and photos)
- Items awaiting a class difference payment
- Expeditions: create, add shippings, departed / arrived (cascades)
- Delivery modes and zones offered (home / pickup point, lead times)
- Delivery: assign home deliveries to couriers; in progress; delivery code entry
- Courier mobile view: deliveries of the day, address and pin, call the customer, failed attempt with reason, delivery code
- Labels (barcode, carrier, route, air or sea, delivery mode and address or pickup point)
- Monthly statement for the invoice
- Rate card (view; edit by permission)

### Sapotea admin

- Requests filtered by state (incl. tracking states), sorted by time in state; full history
- Stores and products (later: edit scraped data, trigger a scrape)
- Shopper approval and suspension; count of orders without tracking
- Carriers (active or not, preferred), sites, pickup points (approve or reject suggestions), users and roles, verified phone numbers (release)
- Payment reconciliation: incoming payments, payouts, refunds, monthly carrier invoices
- Problems on parcels: see and filter. Later, disputes: notes and resolution (release, partial payout, refund, close)
- Tracker override (re-enter number, change carrier, stop); new delivery code / override
- Settings: commission %, advance %, price tolerance, open requests per customer, deadlines (7 days / 24 h / 12 h), code length, countries / currencies

### Cross-cutting

- WhatsApp notifications at each status change, plus deadline reminders
- French / English
- Full status history with time per state; audit log of actions
- TrackingMore webhook endpoint
- Scheduled jobs: deadline expiries, automatic refunds

---

## 10. Core data model

Every carrier-owned row carries its `organization_id` (tenant isolation); shared sites are linked through `CarrierSite`. Country and currency on orders, routes and payments from day one.

1. **Identity & organisation:** Organization (Sapotea, carriers), Site (type: office, warehouse, hub, pickup point; owner nullable), CarrierSite (shared pickup points), User, Membership (user, organisation, site scope, roles), Role, Permission, AuditLog
2. **Marketplace:** Store, Product, Request (quantity, open_until, status, status_since, on_hold), Offer (expires_at, price quote), AvailabilityConfirmation (actual price, price_verified, order_deadline), StoreOrder (store order reference), Review (later)
3. **Logistics:** Party, Address (city, district, description, landmarks, GPS pin, phone), CarrierDeliveryZone (carrier, zone / city, delivery mode home or pickup point, lead time, active), TransportOrder (source tag, sender, recipient, **delivery mode: home | pickup point**, destination address or pickup site, transport mode air / sea, price quote, status), Shipping (number, delivery code hash, attempts, assigned courier, status), DeliveryAttempt (shipping, courier, time, result, reason), Container (barcode, weight, dimensions), Item (barcode, weight, dimensions, parcel type, site, status), ReceptionCheck (result: ok, class mismatch, issue; measured weight, notes, photos), Expedition (mode, transporter, AWB / B/L, hubs, dates, status), Label, Tracker (inbound: link, link type, carrier, number, number source, tracking provider and its id), TrackingEvent (on item; source: carrier API, internal scan, container, shipping, expedition, manual), move history
4. **Pricing:** GoodsType, PackageSize, RateCard, RateRule, Surcharge, PriceQuote
5. **Money:** LedgerAccount, LedgerEntry (every movement), Payment (what a customer pays: provider, option, amount received, when, transaction reference; status: started, declared, accepted, refunded, cancelled, rejected), Payout (what an admin sends; kind: advance, refund, balance, later carrier; status: due, sent, cancelled, later withheld), Invoice, InvoiceLine
6. **Issues:** Hold (blocks money), Claim / Dispute (type, evidence, liable party, resolution; no declared value)
7. **Cross-cutting:** StatusEvent, Notification, Settings, AlertRule (later)

**In the MVP schema even if the UI is minimal:** organisations, sites, memberships with roles; transport order / shipping / container / item / expedition with move history; barcodes; parties and addresses; tracking events on items; price quotes and rate cards; ledger entries.

---

## 11. Out of the MVP

- Carriers' direct clients
- Card payments by API, automated payouts
- Automated scraping and catalogue
- Automatic alerts (state filters instead)
- Automatic tracking of the carrier → customer leg (home or pickup point)
- Switching between home delivery and pickup point (not allowed), delivery time slots, route optimisation for couriers
- Splitting orders into several shippings (model ready, price unchanged)
- Several tracking links per order, mixed or re-packed containers
- Shopper self-delivery and shoppers' own logistics options (payout model ready)
- Automatic reception mode
- Other carriers, origin countries and destinations
- Returns, reviews, baskets of different products
- Carrier invoicing of their own clients, claims with compensation, reporting, role editor

---

## 12. Open questions

1. **Legal:** terms of use, privacy policy, invoicing under the Senegalese company.
2. **Senbagage's pricing:** method per parcel type, volumetric divisor, minimums, surcharges.
3. **Shared pickup points:** who runs them, and does the platform pay or invoice them?
4. **Tracking status to confirm:** *Disponible au point de retrait*.
5. **Roles:** to finalise.
6. **Fees check:** confirm the 8% covers Wave / Orange Money / bank fees.
7. **Senbagage's last mile:** does it offer home delivery, pickup points or both, in which zones, and at what extra cost?
8. **Shopper teams:** who manages the team while the owner's account is suspended? To decide when the team page is shown.
