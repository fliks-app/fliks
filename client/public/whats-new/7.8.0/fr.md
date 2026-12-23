## Se connecter avec une clé d'accès
![La section Clés d'accès des paramètres du compte](passkeys.webp)
Connectez-vous avec votre empreinte, votre visage ou le code de votre appareil, sans mot de passe.

### Ajouter la vôtre
- Dans Paramètres du compte, Mot de passe, choisissez Ajouter une clé d'accès et confirmez avec votre mot de passe actuel.
- Choisissez ensuite Se connecter avec une clé d'accès sur la page de connexion. Cela marche dans le navigateur et dans les applis téléphone et ordinateur, qui ouvrent une page pour cela. Pas sur TV.
- Votre mot de passe fonctionne toujours.

### Pour les admins
- Les clés d'accès demandent un nom de domaine en https comme Adresse publique, dans Administration, Paramètres, Général. Dans un navigateur, ouvrez Fliks à cette adresse.
- Elles sont activées par défaut. Pour les désactiver : Administration, Utilisateurs, Authentification OAuth, Clés d'accès.

## Notifications via Apprise
![L'éditeur de connexion Apprise](apprise.webp)
Les notifications de Fliks atteignent maintenant Telegram, Pushover, l'e-mail, Matrix, Teams et plus d'une centaine d'autres services grâce à Apprise.

### Comment l'activer
- Réservé aux admins : dans Administration, Intégrations, Notifications, choisissez Nouvelle connexion, puis apprise comme Type de service.
- Renseignez URL de l'API Apprise, puis une Clé de configuration enregistrée sur ce serveur ou les URLs Apprise de vos services.
- Tags choisit les services d'une configuration enregistrée qui reçoivent le message.
- Une fois la connexion enregistrée, Envoyer une notification de test vérifie que tout fonctionne.
