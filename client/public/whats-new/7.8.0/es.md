## Inicia sesión con un passkey
![La sección Passkeys de los ajustes de la cuenta](passkeys.webp)
Inicia sesión con tu huella, tu cara o el PIN de tu dispositivo, sin contraseña.

### Añade el tuyo
- En Ajustes de la cuenta, Contraseña, elige Añadir un passkey y confirma con tu contraseña actual.
- Después elige Iniciar sesión con passkey en la página de inicio de sesión. Funciona en el navegador y en las aplicaciones de móvil y ordenador, que abren una página para ello. No en la TV.
- Tu contraseña sigue funcionando.

### Para admins
- Los passkeys necesitan un nombre de dominio con https como Dirección pública, en Administración, Ajustes, General. En un navegador, abre Fliks en esa dirección.
- Están activados por defecto. Para desactivarlos: Administración, Usuarios, Inicio de sesión único, Passkeys.

## Notificaciones con Apprise
![El editor de una conexión Apprise](apprise.webp)
Las notificaciones de Fliks llegan ahora a Telegram, Pushover, correo, Matrix, Teams y más de cien servicios más gracias a Apprise.

### Cómo configurarlo
- Solo para admins: en Administración, Integraciones, Notificaciones, elige Nueva conexión y luego apprise como Tipo de servicio.
- Rellena URL de la API de Apprise y luego una Clave de configuración guardada en ese servidor o las URLs de Apprise de tus servicios.
- Etiquetas elige qué servicios de una configuración guardada reciben el mensaje.
- Una vez guardada, Enviar una notificación de prueba comprueba que todo funciona.
