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

Each template needs Meta's approval, in French (`fr`) and English (`en`), in the category "Utility". The name is the one in `notifications.rs`, and `{{1}}` is the product:

| Name | French | English |
|---|---|---|
| `offer_received` | Vous avez reçu une offre pour votre demande : {{1}}. Ouvrez « Mes demandes » sur Sapotea pour comparer les prix. | You received an offer for your request: {{1}}. Open "My requests" on Sapotea to compare the prices. |
| `offer_accepted` | Le client a accepté votre offre pour : {{1}}. N'achetez rien avant notre prochain message : le client doit d'abord payer. | The customer accepted your offer for: {{1}}. Don't buy anything until our next message: the customer has to pay first. |
| `offer_cancelled` | Le client a annulé sa demande : {{1}}. N'achetez rien. Votre offre n'est plus valable. | The customer cancelled their request: {{1}}. Don't buy anything. Your offer is no longer valid. |
| `request_reopened` | L'acheteur choisi pour votre demande n'est plus disponible : {{1}}. Vous n'avez rien à payer. Votre demande est de nouveau ouverte sur Sapotea. | The shopper you chose for your request is no longer available: {{1}}. You have nothing to pay. Your request is open again on Sapotea. |
| `request_expired` | Votre demande a expiré : {{1}}. Vous pouvez la renvoyer depuis « Mes demandes » sur Sapotea. | Your request has expired: {{1}}. You can send it again from "My requests" on Sapotea. |
| `shopper_approved` | Votre candidature d'acheteur est acceptée. Vous pouvez faire des offres sur Sapotea. | Your application as a shopper is accepted. You can make offers on Sapotea. |
| `shopper_rejected` | Nous n'avons pas retenu votre candidature d'acheteur. Vous pouvez la compléter et la renvoyer sur Sapotea. | We did not accept your application as a shopper. You can complete it and send it again on Sapotea. |
| `shopper_suspended` | Votre compte d'acheteur Sapotea est suspendu : vous ne pouvez plus faire d'offres. | Your Sapotea shopper account is suspended: you can no longer make offers. |

Until a template is approved, Meta refuses it and the email goes out.

## Other messages

A message without a code is emailed to `WHATSAPP_SUPPORT_EMAIL`, through the outbox, with the sender's number. Support answers from their own WhatsApp: we have no inbox.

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
3. Set the variables below. On Cloud Run, add a value to each `sapotea-whatsapp_*` secret, then set the GitHub variable `WHATSAPP_ENABLED` to `true` and deploy.
4. Submit the templates of [Notifications](#notifications) in WhatsApp Manager.
5. In the app's WhatsApp configuration, set the webhook to `<BASE_URL>/api/webhooks/whatsapp` with the verify token, and subscribe to `messages`. The server must already run with the variables: Meta checks it at once.

| Variable | Value |
|---|---|
| `WHATSAPP_NUMBER` | Our number, with its country code |
| `WHATSAPP_PHONE_NUMBER_ID` | Meta's id for that number, not the number itself |
| `WHATSAPP_ACCESS_TOKEN` | The system user's token |
| `WHATSAPP_APP_SECRET` | From the app's basic settings |
| `WHATSAPP_VERIFY_TOKEN` | Any random text, such as `openssl rand -hex 32` |
| `WHATSAPP_SUPPORT_EMAIL` | Optional: the address that receives other messages |

If only some of the first five are set, the server starts without WhatsApp and logs an error that names the missing ones.

Meta can't reach `localhost`. The tests in `server/tests/whatsapp_e2e.rs` and `notifications_e2e.rs` sign their own messages and use a fake Meta server.
