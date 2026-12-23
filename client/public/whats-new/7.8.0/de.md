## Zuverlässigere Downloads
![Die Seite Downloads](downloads.webp)
Die Seite Downloads zeigt, was gerade geladen wird, was Sie begonnen haben und was auf dem Gerät ist.

### Während des Downloads
- Starten Sie die Wiedergabe, bevor ein Download fertig ist. Ohne Verbindung spielen die Apps für Smartphone und Computer den schon geladenen Teil ab.
- Eine verlorene Verbindung lässt einen Download nicht mehr scheitern: Er wartet und läuft dann von selbst weiter.

### Vor der Abreise
- Öffnen Sie unter Downloads Mehr, dann Reise vorbereiten, und geben Sie an, wie lange Sie weg sind.
- Fliks wählt, was Sie begonnen haben, und Ihre nächsten Folgen, soweit der Platz reicht. Entfernen Sie das Häkchen bei allem, was Sie nicht möchten.

### Platz schaffen
- Wählen Sie die Speicheranzeige, um Speicher freigeben zu öffnen: Dort steht, was Sie gesehen und was Sie seit 60 Tagen nicht geöffnet haben.
- Aktivieren Sie dort Nach dem Ansehen entfernen, um jedes fertig gesehene Video zu löschen. Das ist standardmäßig deaktiviert.

## Fliks ohne Verbindung
![Die Startseite im Offline-Modus](offline.webp)
Ist der Server nicht erreichbar, zeigen die Startseite und Ihre Bibliotheken, was auf dem Gerät ist.

### So funktioniert es
- Der Wechsel geschieht von selbst, auch zurück, sobald der Server antwortet. Ihr Fortschritt wird dann an ihn gesendet.
- Um nur zu nutzen, was auf dem Gerät ist, aktivieren Sie Offline-Modus in Ihrem Kontomenü.
- Das geht auf Smartphone, Tablet, Computer und im Browser. Nicht auf dem TV.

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
