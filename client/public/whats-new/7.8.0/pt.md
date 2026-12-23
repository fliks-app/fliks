## Entrar com uma passkey
![A secção Passkeys das definições da conta](passkeys.webp)
Entre com a sua impressão digital, o seu rosto ou o PIN do seu dispositivo, sem palavra-passe.

### Adicionar a sua
- Em Definições da conta, Palavra-passe, escolha Adicionar uma passkey e confirme com a sua palavra-passe atual.
- Depois escolha Entrar com uma passkey na página de início de sessão. Funciona no navegador e nas aplicações de telemóvel e computador, que abrem uma página para isso. Não na TV.
- A sua palavra-passe continua a funcionar.

### Para admins
- As passkeys precisam de um nome de domínio em https como Endereço público, em Administração, Definições, Geral. Num navegador, abra o Fliks nesse endereço.
- Estão ativas por predefinição. Para as desativar: Administração, Utilizadores, Início de sessão único, Passkeys.

## Notificações com o Apprise
![O editor de uma ligação Apprise](apprise.webp)
As notificações do Fliks chegam agora ao Telegram, Pushover, email, Matrix, Teams e mais de uma centena de outros serviços através do Apprise.

### Como configurar
- Só para admins: em Administração, Integrações, Notificações, escolha Nova ligação e depois apprise como Tipo de serviço.
- Preencha URL da API Apprise e depois uma Chave de configuração guardada nesse servidor ou os URLs Apprise dos seus serviços.
- Etiquetas escolhe que serviços de uma configuração guardada recebem a mensagem.
- Depois de guardar, Enviar uma notificação de teste verifica que tudo funciona.
