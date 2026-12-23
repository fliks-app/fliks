## Des téléchargements plus solides
![La page Téléchargements](downloads.webp)
La page Téléchargements montre ce qui est en cours, ce que vous avez commencé et ce qui est sur l'appareil.

### Pendant le téléchargement
- Lancez la lecture avant la fin. Sans connexion, les applis téléphone et ordinateur lisent la partie déjà reçue.
- Une connexion perdue ne fait plus échouer un téléchargement : il attend, puis reprend tout seul.

### Avant de partir
- Dans Téléchargements, ouvrez Plus, puis Préparer un voyage, et indiquez combien de temps vous partez.
- Fliks choisit ce que vous avez commencé et vos prochains épisodes, selon la place restante. Décochez ce que vous ne voulez pas.

### Faire de la place
- Sélectionnez la barre de stockage pour ouvrir Libérer de l'espace : vous y trouvez ce que vous avez vu et ce que vous n'avez pas ouvert depuis 60 jours.
- Activez-y Supprimer après visionnage pour effacer chaque vidéo terminée. C'est désactivé par défaut.

## Fliks sans connexion
![L'accueil en mode hors ligne](offline.webp)
Quand le serveur est injoignable, l'Accueil et vos bibliothèques montrent ce qui est sur l'appareil.

### Comment ça marche
- Le passage se fait tout seul, et le retour aussi dès que le serveur répond. Votre progression lui est alors envoyée.
- Pour n'utiliser que ce qui est sur l'appareil, activez Mode hors ligne dans le menu de votre compte.
- Cela marche sur téléphone, tablette, ordinateur et dans le navigateur. Pas sur TV.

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
