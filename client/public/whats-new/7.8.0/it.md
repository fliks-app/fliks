## Accedi con una passkey
![La sezione Passkey delle impostazioni dell'account](passkeys.webp)
Accedi con l'impronta, il volto o il PIN del tuo dispositivo, senza password.

### Aggiungi la tua
- In Impostazioni dell'account, Password, scegli Aggiungi una passkey e conferma con la password attuale.
- Poi scegli Accedi con una passkey nella pagina di accesso. Funziona nel browser e nelle app per telefono e computer, che aprono una pagina apposita. Non sulla TV.
- La tua password continua a funzionare.

### Per gli admin
- Le passkey richiedono un nome di dominio in https come Indirizzo pubblico, in Amministrazione, Impostazioni, Generale. In un browser, apri Fliks a quell'indirizzo.
- Sono attive per impostazione predefinita. Per disattivarle: Amministrazione, Utenti, Autenticazione OAuth, Passkey.

## Notifiche con Apprise
![L'editor di una connessione Apprise](apprise.webp)
Le notifiche di Fliks raggiungono ora Telegram, Pushover, email, Matrix, Teams e oltre cento altri servizi grazie ad Apprise.

### Come configurarlo
- Solo per gli admin: in Amministrazione, Integrazioni, Notifiche, scegli Nuova connessione, poi apprise come Tipo di servizio.
- Compila URL dell'API Apprise, poi una Chiave di configurazione salvata su quel server oppure gli URL Apprise dei tuoi servizi.
- Tag sceglie quali servizi di una configurazione salvata ricevono il messaggio.
- Dopo il salvataggio, Invia una notifica di test verifica che tutto funzioni.
