## Mit einem Passkey anmelden
![Der Bereich Passkeys in den Kontoeinstellungen](passkeys.webp)
Melden Sie sich mit Fingerabdruck, Gesicht oder der PIN Ihres Geräts an, ganz ohne Passwort.

### Ihren Passkey hinzufügen
- Wählen Sie unter Kontoeinstellungen, Passwort die Option Passkey hinzufügen und bestätigen Sie mit Ihrem aktuellen Passwort.
- Wählen Sie danach auf der Anmeldeseite Mit Passkey anmelden. Das geht im Browser sowie in den Apps für Smartphone und Computer, die dafür eine Seite öffnen. Nicht auf dem TV.
- Ihr Passwort funktioniert weiterhin.

### Für Admins
- Passkeys brauchen einen Domainnamen mit https als Öffentliche Adresse, unter Administration, Einstellungen, Allgemein. Öffnen Sie Fliks im Browser unter dieser Adresse.
- Sie sind standardmäßig aktiviert. Zum Deaktivieren: Administration, Benutzer, OAuth-Authentifizierung, Passkeys.

## Benachrichtigungen über Apprise
![Der Editor für eine Apprise-Verbindung](apprise.webp)
Benachrichtigungen von Fliks erreichen jetzt über Apprise Telegram, Pushover, E-Mail, Matrix, Teams und mehr als hundert weitere Dienste.

### So richten Sie es ein
- Nur für Admins: Wählen Sie unter Administration, Integrationen, Benachrichtigungen Neue Verbindung und dann apprise als Diensttyp.
- Tragen Sie die Apprise-API-URL ein, dann einen auf diesem Server gespeicherten Konfigurationsschlüssel oder die Apprise-URLs Ihrer Dienste.
- Tags wählt aus, welche Dienste einer gespeicherten Konfiguration die Nachricht erhalten.
- Nach dem Speichern prüft Testbenachrichtigung senden, ob alles funktioniert.
