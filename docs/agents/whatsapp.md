# WhatsApp

We use Meta's WhatsApp Cloud API. It verifies phone numbers, sends notifications to verified ones, and forwards what people write to us. It is optional: without configuration, nobody is offered verification and every notification is an email.

## How a number is verified

1. The account page asks for a link (`POST /api/auth/phone/verification`). It opens WhatsApp with a message to us that holds a code.
2. The user sends the message.
3. Meta posts it to `/api/webhooks/whatsapp`. If the sender's number is the one in the account, it becomes verified. We reply in the user's language, whatever the outcome.

- A code works once, for 15 minutes. Every page gets the same one until 5 minutes before it expires.
- Changing the number makes it unverified and cancels the code. Never send anything personal to an unverified number.
- If the message comes from another number than the typed one, nothing changes, and the reply asks to correct it.
- A verified number belongs to one account: the index `users_verified_phone` enforces it. A second account is refused, with a reply that says so. An admin can release the number on the "Phone numbers" page, for example when it has changed hands.
- Several accounts may type the same number. Never tell them so in the app: that would reveal who has an account.
- The reply after a verification names the account, in case someone was tricked into verifying their number for another person's account.
- After confirming their email address, a user's first login leads to the account page, with a "Later" link. Later logins don't ask.
- Meta leaves out the sender's number for some people who have a WhatsApp username. They can't verify this way, and keep getting emails.

## Notifications

`notifications::queue` stores each one as an email, with the template that may replace it. The outbox picks when it sends: WhatsApp if it is configured and the number is verified at that moment, otherwise the email.

- If Meta refuses the message, or reports later that it failed, the email is sent instead.
- A message that Meta accepted but never reports on is not sent again by email.
- Account emails, such as a password reset, never go to WhatsApp.

Each template needs Meta's approval, in French (`fr`) and English (`en`), in the category "Utility". The name is the one in `notifications.rs`, and `{{1}}` is the product. `{{2}}` is the shopper's time to buy, in hours, for `offer_accepted`, the amount for `difference_due`, the kind of problem for `parcel_problem`, whose `{{3}}` is the carrier's note, the code for `out_for_delivery`, the pickup point for `ready_for_pickup`, whose `{{3}}` is the code, and the reason for `delivery_failed`:

| Name | French | English |
|---|---|---|
| `offer_received` | Vous avez reçu une offre pour votre demande : {{1}}. Ouvrez « Mes demandes » sur Sapotea pour comparer les prix. | You received an offer for your request: {{1}}. Open "My requests" on Sapotea to compare the prices. |
| `payment_received` | Nous avons reçu votre paiement pour : {{1}}. Nous vous préviendrons quand le produit sera acheté. | We received your payment for: {{1}}. We will tell you when it is bought. |
| `payment_missing` | Nous n'avons pas trouvé votre paiement pour : {{1}}. Si vous avez payé, vérifiez le numéro et le montant sur Sapotea, puis prévenez-nous à nouveau. | We did not find your payment for: {{1}}. If you did pay, check the number and the amount on Sapotea, then tell us again. |
| `payment_refunded` | Votre paiement pour : {{1}} ne peut pas être utilisé : trop tard, montant inexact, ou plus rien à payer. Nous vous le renvoyons en entier. | Your payment for: {{1}} can't be used: too late, not the exact amount, or nothing left to pay. We are sending all of it back. |
| `offer_lost` | L'acheteur choisi pour : {{1}} n'est plus disponible. Si nous recevons votre paiement, nous vous le renverrons en entier. Vous pouvez choisir une autre offre sur Sapotea. | The shopper you chose for: {{1}} is no longer available. If we receive your payment, we will send it all back. You can choose another offer on Sapotea. |
| `order_placed` | Votre acheteur a acheté : {{1}}. Suivez votre demande sur Sapotea. | Your shopper bought: {{1}}. Follow your request on Sapotea. |
| `request_refunded` | Votre acheteur n'a pas pu acheter : {{1}}. Nous vous renvoyons tout ce que vous avez payé. Vous pouvez renvoyer votre demande sur Sapotea. | Your shopper could not buy: {{1}}. We are sending you back everything you paid. You can send your request again on Sapotea. |
| `refund_sent` | Votre remboursement pour : {{1}} est envoyé. | Your refund for: {{1}} is sent. |
| `offer_accepted` | Le client a payé votre offre pour : {{1}}. Vous avez {{2}} heures pour confirmer, acheter et entrer le numéro de commande sur Sapotea, même si votre avance tarde. | The customer paid your offer for: {{1}}. You have {{2}} hours to confirm, buy and enter the order number on Sapotea, even if your advance is late. |
| `order_lost` | La commande pour : {{1}} est annulée et le client est remboursé. N'achetez rien. | The order for: {{1}} is cancelled and the customer is refunded. Don't buy anything. |
| `advance_sent` | Votre avance pour : {{1}} est envoyée. Entrez le numéro de commande à temps sur Sapotea. | Your advance for: {{1}} is sent. Enter the order number in time on Sapotea. |
| `parcel_received` | Le transporteur a reçu et vérifié : {{1}}. Tout va bien. Suivez votre demande sur Sapotea. | The carrier received and checked: {{1}}. Everything is fine. Follow your request on Sapotea. |
| `difference_due` | Le transporteur a reçu : {{1}}. Le transport coûte plus cher que prévu : il vous reste {{2}} à payer. Voyez comment sur Sapotea. | The carrier received: {{1}}. It costs more to carry than announced: you have {{2}} left to pay. See how on Sapotea. |
| `difference_paid` | Nous avons reçu votre supplément pour : {{1}}. Vous n'avez plus rien à payer. | We received your extra payment for: {{1}}. You have nothing left to pay. |
| `parcel_problem` | Il y a un problème avec le colis pour : {{1}}. Raison : {{2}}. Le transporteur précise : {{3}}. Voyez la commande sur Sapotea. | There is a problem with the parcel for: {{1}}. Reason: {{2}}. The carrier says: {{3}}. See the order on Sapotea. |
| `parcel_shipped` | Votre produit : {{1}} a quitté l'entrepôt du transporteur et voyage vers votre pays. Suivez votre demande sur Sapotea. | Your product: {{1}} has left the carrier's warehouse, and is on its way to your country. Follow your request on Sapotea. |
| `parcel_arrived` | Votre produit : {{1}} est arrivé dans votre pays. Nous vous dirons quand vous pourrez l'avoir. | Your product: {{1}} has arrived in your country. We will tell you when you can have it. |
| `out_for_delivery` | Le livreur vous apporte : {{1}}. Votre code de livraison est {{2}}. Ne le donnez qu'une fois le colis entre vos mains. | The courier is bringing you: {{1}}. Your delivery code is {{2}}. Give it only when you have the parcel in your hands. |
| `ready_for_pickup` | Votre produit : {{1}} vous attend ici : {{2}}. Votre code de livraison est {{3}}. Ne le donnez qu'une fois le colis entre vos mains. | Your product: {{1}} is waiting for you at: {{2}}. Your delivery code is {{3}}. Give it only when you have the parcel in your hands. |
| `delivery_failed` | Le livreur n'a pas pu livrer : {{1}}. La raison : {{2}}. Il repassera, ou nous vous contacterons. | The courier could not deliver: {{1}}. The reason: {{2}}. They will come again, or we will contact you. |
| `parcel_delivered` | Votre produit : {{1}} vous a été livré. Si vous ne l'avez pas reçu, répondez à ce message. | Your product: {{1}} was delivered to you. If you did not receive it, answer this message. |
| `loss_refunded` | Votre produit : {{1}} a été perdu ou abîmé en route. Nous vous renvoyons tout ce que vous avez payé. | Your product: {{1}} was lost or damaged on its way. We are sending you back everything you paid. |
| `balance_due` | Le transporteur a vérifié : {{1}}. Nous allons vous envoyer le reste de votre argent. | The carrier checked: {{1}}. We will send you the rest of your money. |
| `balance_sent` | Le reste de votre argent pour : {{1}} est envoyé. | The rest of your money for: {{1}} is sent. |
| `request_expired` | Votre demande a expiré : {{1}}. Vous pouvez la renvoyer depuis « Mes demandes » sur Sapotea. | Your request has expired: {{1}}. You can send it again from "My requests" on Sapotea. |
| `shopper_approved` | Votre candidature d'acheteur est acceptée. Vous pouvez faire des offres sur Sapotea. | Your application as a shopper is accepted. You can make offers on Sapotea. |
| `shopper_rejected` | Nous n'avons pas retenu votre candidature d'acheteur. Vous pouvez la compléter et la renvoyer sur Sapotea. | We did not accept your application as a shopper. You can complete it and send it again on Sapotea. |
| `shopper_suspended` | Votre compte d'acheteur Sapotea est suspendu : vous ne pouvez plus faire d'offres. | Your Sapotea shopper account is suspended: you can no longer make offers. |

Until a template is approved, Meta refuses it and the email goes out. Meta may refuse the two templates with a code as "Utility": then take the code out of them, and send the customer to their request's page.

## Other messages

A message without a code is emailed to `SUPPORT_EMAIL`, through the outbox, with the sender's number. Support answers from their own WhatsApp: we have no inbox.

- Without that address, these messages are ignored, and our replies don't invite people to answer.
- Only text is forwarded. For a photo or a voice note, the email says that one arrived. Reactions are ignored.
- At most 10 messages an hour are forwarded per sender. The rest are dropped, with a warning in the log.
- Messages are not stored after the email is sent.

## Rules

- Check the `X-Hub-Signature-256` header against the raw body before reading it.
- Answer 200 to everything Meta signed, even if we ignore it, or Meta sends it again.
- Never log a message, a code or a number. The parser's error can quote them too.
- Free text may only be sent within 24 hours of the user's last message. Anything else needs a template that Meta approved.
- The Graph API version is in `server/src/whatsapp.rs`. Meta retires versions: check its changelog when you change this module.

## Set it up

A person does this once:

1. On developers.facebook.com, create a business app with the WhatsApp product, and add a phone number that no WhatsApp account uses.
2. In Meta's business settings, create a system user with access to the app and the WhatsApp account, and generate a token that doesn't expire, with the permission `whatsapp_business_messaging`.
3. Set the variables below. On Cloud Run, add a value to each `sapotea-<environment>-whatsapp_*` secret, then set the GitHub variable `STAGING_WHATSAPP_ENABLED` or `PRODUCTION_WHATSAPP_ENABLED` to `true` and deploy.
4. Submit the templates of [Notifications](#notifications) in WhatsApp Manager.
5. In the app's WhatsApp configuration, set the webhook to `<BASE_URL>/api/webhooks/whatsapp` with the verify token, and subscribe to `messages`. The server must already run with the variables: Meta checks it at once.

| Variable | Value |
|---|---|
| `WHATSAPP_NUMBER` | Our number, with its country code |
| `WHATSAPP_PHONE_NUMBER_ID` | Meta's id for that number, not the number itself |
| `WHATSAPP_ACCESS_TOKEN` | The system user's token |
| `WHATSAPP_APP_SECRET` | From the app's basic settings |
| `WHATSAPP_VERIFY_TOKEN` | Any random text, such as `openssl rand -hex 32` |
| `SUPPORT_EMAIL` | The address that receives other messages, and answers to our emails |

If only some of the first five are set, the server starts without WhatsApp and logs an error that names the missing ones.

Meta can't reach `localhost`. The tests in `server/tests/whatsapp_e2e.rs` and `notifications_e2e.rs` sign their own messages and use a fake Meta server.
