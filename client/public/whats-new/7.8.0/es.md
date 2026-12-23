## Descargas más fiables
![La página Descargas](downloads.webp)
La página Descargas muestra lo que está en curso, lo que has empezado y lo que hay en el dispositivo.

### Mientras se descarga
- Empieza a ver antes de que termine la descarga. Sin conexión, las aplicaciones de móvil y ordenador reproducen la parte ya recibida.
- Perder la conexión ya no hace fallar una descarga: espera y luego sigue sola.

### Antes de salir
- En Descargas, abre Más, luego Preparar un viaje, e indica cuánto tiempo estarás fuera.
- Fliks elige lo que has empezado y tus próximos episodios, según el espacio libre. Desmarca lo que no quieras.

### Hacer sitio
- Selecciona la barra de almacenamiento para abrir Liberar espacio: muestra lo que has visto y lo que no has abierto desde hace 60 días.
- Activa ahí Borrar después de verlo para eliminar cada vídeo que termines. Está desactivado por defecto.

## Fliks sin conexión
![La página de inicio en modo sin conexión](offline.webp)
Cuando no se puede acceder al servidor, Inicio y tus bibliotecas muestran lo que hay en el dispositivo.

### Cómo funciona
- El cambio es automático, y también la vuelta cuando el servidor responde. Tu progreso se le envía entonces.
- Para usar solo lo que hay en el dispositivo, activa Modo sin conexión en el menú de tu cuenta.
- Funciona en móvil, tableta, ordenador y en el navegador. No en la TV.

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
