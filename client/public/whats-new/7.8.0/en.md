## Sign in with a passkey
![The Passkeys section of the account settings](passkeys.webp)
Sign in with your fingerprint, your face or your device's PIN instead of your password.

### Add yours
- In Account settings, Password, choose Add a passkey and confirm with your current password.
- Then choose Sign in with a passkey on the login page. It works in the browser and in the phone and desktop apps, which open a page for it. Not on TV.
- Your password still works.

### For admins
- Passkeys need a domain name in https as the Public address, in Administration, Settings, General. In a browser, open Fliks at that address.
- They are on by default. To turn them off: Administration, Users, OAuth authentication, Passkeys.

## Notifications through Apprise
![The Apprise connection editor](apprise.webp)
Fliks notifications now reach Telegram, Pushover, email, Matrix, Teams and more than a hundred other services through Apprise.

### How to set it up
- Admin only: in Administration, Integrations, Notifications, choose New connection, then apprise as Service type.
- Fill in Apprise API URL, then a Config key saved on that server or the Apprise URLs of your services.
- Tags picks which services of a saved configuration get the message.
- Once saved, Send a test notification checks that it works.
