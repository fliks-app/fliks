## Downloads that hold up
![The Downloads page](downloads.webp)
The Downloads page shows what is on its way, what you started and what is on the device.

### While it downloads
- Press play before a download ends. Without a connection, the phone and desktop apps play the part already there.
- A lost connection no longer fails a download: it waits, then carries on by itself.

### Before you leave
- In Downloads, open More, then Prepare a trip, and say how long you are away.
- Fliks picks what you started and your next episodes, within the space left. Untick what you don't want.

### Make room
- Select the storage bar to open Free up space: it lists what you have watched and what you have not opened for 60 days.
- Turn on Remove once watched there to delete each video you finish. It is off by default.

## Fliks without a connection
![The home page in offline mode](offline.webp)
When the server can't be reached, Home and your libraries show what is on the device.

### How it works
- It switches by itself, and back when the server answers. Your progress is then sent to the server.
- To use only what is on the device, turn on Offline mode in your account menu.
- Works on phones, tablets, computers and in the browser. Not on TV.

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
