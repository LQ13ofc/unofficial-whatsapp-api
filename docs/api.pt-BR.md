# Referência da API

[English](api.md)

Os mesmos pedidos são feitos por quatro caminhos. Todos recebem um objeto JSON e devolvem outro.

| Caminho | Como pedir `chats` |
| --- | --- |
| HTTP | `POST http://127.0.0.1:8791/v1/chats` |
| Terminal | `unofficial-whatsapp-api ask '{"op":"chats"}'` |
| IA (MCP) | a ferramenta `chats`; os menos comuns, pela ferramenta `more` |
| Socket Unix, no Linux | `{"op":"chats"}` e uma quebra de linha em `$XDG_RUNTIME_DIR/unofficial-whatsapp-api.sock`; um pedido por conexão |

## HTTP

`unofficial-whatsapp-api info` dá o endereço e a chave. O mesmo está em `api.json`, na pasta dos dados.

| Endereço | O que faz |
| --- | --- |
| `POST /v1/PEDIDO` | Faz o pedido. Os campos vão no corpo, em JSON, até 8 MB |
| `GET /v1/PEDIDO` | O mesmo sem campos, para os que só leem |
| `GET /v1/events` | Avisos na hora (server-sent events): `data: {…}` para cada um |
| `GET /files/NOME` | Um arquivo trazido por `download` ou dado a `upload` |
| `GET /openapi.json` | Esta referência para outras ferramentas. Sem chave |
| `GET /login` | A página de entrar. Abre com o link que `login` dá em `page` |

Menos os dois últimos, todos precisam do cabeçalho `Authorization: Bearer CHAVE`. A resposta fecha a conexão. Pedidos de outros sites, e com outro `Host`, são recusados.

## Som e vídeo de uma ligação

O programa toca a voz no microfone e na caixa de som do PC. Com `"raw": true` em `call` ou `answer`, não usa nenhum dos dois: o som passa por aqui, e quem usa a API decide de onde vem e para onde vai. O vídeo passa sempre por aqui; a câmera (com ffmpeg) e a janela (com ffplay) do PC tomam o lugar dele, menos com `"raw": true`.

| Endereço | O que leva |
| --- | --- |
| `GET /call/sound` | O que o outro lado fala, até a ligação acabar |
| `POST /call/sound` | O que o outro lado vai ouvir. Pode ser um arquivo inteiro: sai no ritmo da fala. Sem nada, é silêncio |
| `GET /call/video` | O que o outro lado mostra |
| `POST /call/video` | O que o outro lado vai ver, mandado no ritmo em que se quer ver |

Som: PCM de 16 bits, little-endian, 16000 Hz, um canal. Vídeo: H.264 em Annex B. O corpo do `POST` pode ter tamanho, vir em pedaços (`chunked`) ou só acabar quando a conexão fecha. Sem ligação aberta, a resposta é `not_found`.

## Respostas e erros

`ok` sempre vem. Quando é `false`, `error` é um código fixo e `message` é um texto para mostrar, em português num PC em português e em inglês nos outros. `"lang": "en"` ou `"pt"` em qualquer pedido escolhe.

```json
{"ok": false, "error": "not_found", "message": "Esta mensagem não está guardada"}
```

| `error` | HTTP | Quando |
| --- | --- | --- |
| `bad_request` | 400, 405 | falta um campo ou ele está errado |
| `unauthorized` | 401 | a chave falta ou está errada |
| `forbidden` | 403 | veio de um site, de outro endereço ou, no socket, de uma caixa isolada |
| `not_found` | 404 | a mensagem, o arquivo, a ligação, o contato ou o pedido não existe |
| `busy` | 409 | já há uma ligação, ou uma conta |
| `failed` | 502 | o WhatsApp, ou um programa do PC, recusou |
| `offline` | 503 | não está conectado, ou ninguém entrou |

## Entrar na conta

1. Peça `login`. A resposta tem `code` (o que o QR diz), `svg` (o QR desenhado) e `page` (uma página pronta para o navegador). Com `phone`, tem também `pair_code`, para digitar no celular.
2. Mostre um deles.
3. Peça `status` a cada segundo, ou siga `events`. O QR troca sozinho: desenhe o novo `code`, ou peça `status` com `"image": true` para receber um novo `svg`.
4. `entering` diz que o celular aceitou o código. `status` passa a `online`.
5. Depois de uns 3 minutos sem ninguém, `status` é `expired`. Peça `login` de novo.

| `status` | O que é |
| --- | --- |
| `offline` | conectando, ou sem internet: continua tentando |
| `pair` | esperando o celular |
| `expired` | ninguém entrou: peça `login` |
| `online` | conectado |
| `logged_out` | a conta saiu, daqui ou pelo celular; as conversas foram apagadas |
| `banned` | bloqueada pelo WhatsApp por um tempo |
| `outdated` | o WhatsApp não aceita mais esta versão |

`expires` e `pair_expires` são os segundos que faltam para cada código vencer.

## Objetos

**Conversa (Chat):** `id`, `name`, `last` (começo do último texto), `when`, `unread`, `archived`, `pinned`, `muted` (até quando; 0 não, -1 sempre), `group`.

**Mensagem (Message):** `id`, `from`, `name`, `mine`, `when`, `kind`, `text` e, quando há:

| Campo | O que é |
| --- | --- |
| `media` | `mime`, `size`, `name`, `seconds` |
| `reply` | a mensagem respondida: `id`, `from`, `text` |
| `reactions`, `votes`, `answers` | por pessoa; `me` é você |
| `options`, `max` | de uma enquete |
| `latitude`, `longitude` | de um lugar |
| `vcard` | de um contato |
| `description`, `start`, `end`, `place`, `link`, `canceled` | de um evento |
| `state` | das suas: `delivered`, `read`, `played` |
| `edited`, `deleted`, `starred`, `pinned` | `true` |

`kind` é `text`, `image`, `video`, `voice`, `audio`, `sticker`, `document`, `location`, `contact`, `poll` ou `event`.

**Canal (Channel):** `chat`, `name`, `description`, `followers`, `picture`, `muted`.

**Ligação** (em `status`): `chat`, `name`, `phase` (`ringing`, `calling`, `talking`), `muted`, `video`, `video_asked` (o outro lado quer vídeo: `video` aceita).

**Ids:** `chat` aceita um id de `chats` ou um número com o código do país. Alguns números do Brasil estão no WhatsApp sem o 9: na dúvida, `check` dá o id certo. As horas são em segundos desde 1970.

## Arquivos

`send_file` aceita o caminho inteiro de um arquivo deste PC, ou o nome de um dado antes a `upload`, em pedaços de até 5 MB com `append`. Até 100 MB por arquivo.

| Tipo | O que aceita | O que manda |
| --- | --- | --- |
| `image` | JPEG, PNG, WebP, GIF, BMP | JPEG |
| `sticker` | os mesmos | WebP, 512 por 512, até 100 KB |
| `voice`, `audio` | MP3, M4A, OGG, WAV, FLAC | Ogg com Opus. MP3 e M4A vão como estão em `audio` |
| `video`, `gif` | MP4 ou MOV com H.264; outros vão como `document`, ou são convertidos se montado com ffmpeg | MP4 |
| `document` | qualquer um | o mesmo |

## Avisos

`events` mantém a linha aberta. Quem não pode manter uma aberta pede `changes` com o último número que viu, e repete com o `last` da resposta. Se `lost` for `true`, leia as listas de novo.

| `event` | Quando | Campos |
| --- | --- | --- |
| `status` | mudou o estado | `status` |
| `message` | chegou ou saiu uma mensagem | `chat`, `name`, `unread`, `message` |
| `changed` | uma mensagem mudou | `chat`, `id`, `set`: só o que mudou; `null` tira o campo |
| `chats` | a lista de conversas mudou | |
| `typing` | alguém digita ou grava | `chat`, `from`, `name`, `state` |
| `presence` | alguém que você pediu em `watch` entrou ou saiu | `chat`, `online`, `last_seen` |
| `group` | um grupo mudou | `chat` |
| `call` | uma ligação tocou, começou, mudou ou acabou | `call`; `null` quando acabou |
| `scheduled` | uma mensagem foi agendada | `chat`, `when` |

## Os 91 pedidos

`help` dá esta lista em JSON. `?` é um campo que pode faltar. A coluna da resposta, em inglês, diz o que vem além de `ok`. O tipo de cada campo está na [referência em inglês](api.md#every-field).

<!-- operations -->

### Conexão

| Pedido | Campos | O que faz | Resposta |
| --- | --- | --- | --- |
| `help` |  | Esta lista e a versão | `version`, `ffmpeg` and `ffplay` (built with each), `ops` (`op`, `fields`, `does`, `answers`) |
| `status` | `image?` | Estado da conexão, código do QR, não lidas e ligação em curso | `status`, `unread`, `call`, and while logging in `code`, `expires`, `pair_code`, `pair_expires`, `entering` |
| `events` |  | Mantém a linha aberta e dá cada aviso na hora | One event per line |
| `changes` | `since` | Avisos depois de um número. `lost`: leia as listas de novo | `last`, `lost`, `events` |
| `login` | `phone?` | Começa a entrar, ou continua: dá o código QR e, com phone, o código de 8 letras para digitar no celular. Depois, peça status até vir online | The same as `status`, and `svg` (the QR drawn) and `page` (a login page for the browser, opened once) |
| `pair` | `phone` | Código de 8 letras para entrar sem QR. O mesmo que login com phone | `code` |
| `logout` |  | Desvincula e apaga tudo daqui | `unlinked`: false if WhatsApp did not confirm, and the device has to be removed on the phone |

### Conversas e mensagens

| Pedido | Campos | O que faz | Resposta |
| --- | --- | --- | --- |
| `chats` | `archived?` | Conversas, da mais nova à mais antiga, as fixadas antes | `chats`: list of Chat |
| `messages` | `chat`, `limit?`, `before?` | Mensagens de uma conversa | `messages`: list of Message |
| `older` | `chat` | Pede ao celular 50 mensagens mais antigas; elas chegam depois, com o aviso `chats` |  |
| `search` | `text`, `chat?` | Procura nas mensagens guardadas | `messages`: list of Message, with `chat` |
| `starred` |  | Mensagens com estrela | `messages`: list of Message, with `chat` |

### Enviar

| Pedido | Campos | O que faz | Resposta |
| --- | --- | --- | --- |
| `send` | `chat`, `text`, `reply?`, `mentions?` | Texto | `id` |
| `send_file` | `chat`, `file`, `kind?`, `caption?`, `reply?`, `view_once?` | Arquivo. kind: image, video, gif, audio, voice, sticker, document. Um vídeo que não é MP4 com H.264 é convertido com ffmpeg, e vai como document sem ele | `id` |
| `send_location` | `chat`, `latitude`, `longitude`, `name?` | Lugar | `id` |
| `send_contact` | `chat`, `name`, `phone` | Contato | `id` |
| `send_poll` | `chat`, `question`, `options`, `max?` | Enquete | `id` |
| `vote` | `chat`, `id`, `options` | Vota numa enquete; lista vazia retira o voto |  |
| `send_event` | `chat`, `name`, `start`, `end?`, `description?`, `place?`, `link?` | Evento, com as horas em segundos | `id` |
| `event_reply` | `chat`, `id`, `answer` | Responde a um evento. answer: going, maybe, not_going |  |
| `schedule` | `chat`, `text`, `when` | Texto para uma hora marcada, em segundos | `id`, `when` |

### Agir numa mensagem

| Pedido | Campos | O que faz | Resposta |
| --- | --- | --- | --- |
| `react` | `chat`, `id`, `emoji` | Reage; emoji vazio retira |  |
| `edit` | `chat`, `id`, `text` | Corrige um texto seu |  |
| `delete` | `chat`, `id`, `everyone?` | Apaga para você ou para todos |  |
| `forward` | `chat`, `id`, `to` | Encaminha | `id` |
| `star` | `chat`, `id`, `on` | Estrela |  |
| `pin_message` | `chat`, `id`, `on`, `days?` | Fixa na conversa por 1, 7 ou 30 dias |  |

### Arquivos

| Pedido | Campos | O que faz | Resposta |
| --- | --- | --- | --- |
| `download` | `chat`, `id` | Baixa o arquivo de uma mensagem | `file` (its name here), `path` |
| `upload` | `name`, `data`, `append?` | Guarda um pedaço de arquivo, em Base64, para enviar depois | `file`, `size` |
| `files_clear` |  | Apaga os arquivos baixados e enviados |  |

### Conversa

| Pedido | Campos | O que faz | Resposta |
| --- | --- | --- | --- |
| `read` | `chat` | Marca como lida |  |
| `unread` | `chat` | Marca como não lida |  |
| `played` | `chat`, `id` | Diz que o áudio foi ouvido |  |
| `typing` | `chat`, `state` | state: composing, recording, paused |  |
| `archive` | `chat`, `on` | Arquiva |  |
| `pin` | `chat`, `on` | Fixa no alto da lista |  |
| `mute` | `chat`, `seconds` | Silencia: segundos, -1 para sempre, 0 volta |  |
| `clear` | `chat` | Apaga as mensagens da conversa |  |
| `remove_chat` | `chat` | Apaga a conversa |  |
| `disappearing` | `chat?`, `seconds` | Mensagens temporárias; sem chat, vale para conversas novas |  |

### Pessoas

| Pedido | Campos | O que faz | Resposta |
| --- | --- | --- | --- |
| `contacts` |  | Sua lista de contatos | `people`: `chat`, `name` |
| `check` | `phones` | Diz quais números têm WhatsApp | `people`: `chat`, `exists`, `business` |
| `person` | `chat` | Recado, foto e números de uma pessoa ou grupo | `chat`, `name`, `picture` (address), `about`, `business`, `phone` |
| `watch` | `chat`, `on` | Avisa quando a pessoa fica online |  |
| `available` | `on` | Aparecer online |  |
| `save_contact` | `chat`, `name` | Guarda um contato |  |
| `remove_contact` | `chat` | Tira um contato |  |
| `block` | `chat`, `on` | Bloqueia |  |
| `blocked` |  | Bloqueados | `people`: `chat`, `name` |

### Grupos

| Pedido | Campos | O que faz | Resposta |
| --- | --- | --- | --- |
| `groups` |  | Grupos de que participa | `groups`: `chat`, `name`, `people` (how many) |
| `group` | `chat` | Dados e participantes de um grupo | `chat`, `name`, `description`, `created`, `people`: `chat`, `name`, `phone`, `admin` |
| `group_create` | `name`, `people` | Cria um grupo | `chat` |
| `group_set` | `chat`, `name?`, `description?`, `picture?`, `locked?`, `announce?`, `approval?`, `everyone_adds?` | Muda um grupo |  |
| `group_people` | `chat`, `action`, `people` | action: add, remove, promote, demote, approve, reject | `people`: `chat`, `error` |
| `group_requests` | `chat` | Quem pediu para entrar | `people`: `chat`, `name`, `when` |
| `group_link` | `chat`, `reset?` | Link de convite | `link` |
| `group_join` | `link` | Entra por um link |  |
| `group_leave` | `chat` | Sai |  |

### Comunidades, etiquetas e lojas

| Pedido | Campos | O que faz | Resposta |
| --- | --- | --- | --- |
| `communities` |  | Comunidades de que participa | `communities`: `chat`, `name` |
| `community` | `chat` | Grupos de uma comunidade | `groups`: `chat`, `name`, `people`, `announcements` |
| `community_create` | `name`, `description?` | Cria uma comunidade | `chat` |
| `community_group` | `chat`, `name`, `people` | Cria um grupo dentro dela | `chat` |
| `community_link` | `chat`, `group`, `on` | Põe ou tira um grupo que já existe |  |
| `community_join` | `chat`, `group` | Entra num grupo dela |  |
| `community_end` | `chat` | Desfaz a comunidade; os grupos ficam |  |
| `labels` |  | Listas e etiquetas, com as conversas de cada uma | `labels`: `id`, `name`, `color`, `chats` |
| `label_set` | `name`, `id?`, `color?` | Cria ou muda uma etiqueta | `id` |
| `label_remove` | `id` | Apaga uma etiqueta |  |
| `label` | `chat`, `id`, `on` | Põe ou tira a etiqueta de uma conversa |  |
| `catalog` | `chat`, `after?` | Produtos de uma loja | `products`: `id`, `name`, `description`, `link`, `price` (`value`, `currency`); `after` for the next page |

### Perfil e privacidade

| Pedido | Campos | O que faz | Resposta |
| --- | --- | --- | --- |
| `profile` |  | Seu nome e números | `name`, `phone`, `chat` |
| `profile_set` | `name?`, `about?`, `picture?` | Muda seu perfil; picture vazio tira a foto |  |
| `privacy` |  | Ajustes de privacidade | `privacy`: each setting and who sees it |
| `privacy_set` | `what`, `who` | what: last, online, profile, status, groupadd, readreceipts, calladd, messages. who: all, contacts, none, match_last_seen, known |  |

### Status e canais

| Pedido | Campos | O que faz | Resposta |
| --- | --- | --- | --- |
| `statuses` |  | Status dos contatos nas últimas 24 horas | `messages`: list of Message, with `chat` |
| `status_send` | `text?`, `file?`, `caption?` | Publica um status para os seus contatos | `id` |
| `status_delete` | `id` | Apaga um status seu |  |
| `channels` |  | Canais que segue | `channels`: list of Channel |
| `channel_find` | `link` | Acha um canal pelo link | Channel |
| `channel_follow` | `chat`, `on` | Segue ou deixa um canal |  |
| `channel_messages` | `chat`, `limit?` | Mensagens de um canal | `messages`: list of Message, without `from` |

### Ligações

| Pedido | Campos | O que faz | Resposta |
| --- | --- | --- | --- |
| `calls` |  | Ligações feitas, recebidas e perdidas | `calls`: list of Message, with `kind` made, answered or missed, and `seconds` |
| `call` | `chat?`, `people?`, `link?`, `video?`, `raw?` | Liga para uma pessoa, um grupo, várias pessoas ou um link | The same as `status` |
| `answer` | `video?`, `raw?` | Atende | The same as `status` |
| `hangup` |  | Desliga ou recusa |  |
| `microphone` | `on` | Liga ou cala o microfone | The same as `status` |
| `video` | `on`, `raw?` | Passa a ligação para vídeo, aceita o vídeo do outro lado, ou volta para voz. A imagem passa por `/call/video`; com ffmpeg, a câmera do PC; com ffplay, uma janela | The same as `status` |
| `camera` | `on`, `device?` | Só com ffmpeg: mostra a câmera ou uma imagem escura. device: /dev/video0 | The same as `status` |
| `invite` | `chat` | Chama mais alguém para a ligação |  |
| `hand` | `on` | Levanta a mão numa ligação em grupo |  |
| `call_link` | `video?` | Cria um link de ligação | `link` |

<!-- end of operations -->

## Limites

- Uma mensagem agendada só aparece na conversa quando é entregue.
- Uma ligação por vez.
- Ficam guardadas aqui até 600 mensagens de cada conversa. `older` pede mais ao celular.
