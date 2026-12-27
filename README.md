# unofficial-whatsapp-api

WhatsApp sem navegador, comandado por uma API local: mensagens, arquivos, grupos, comunidades, status, canais e ligações de voz e vídeo. Um processo pequeno, para Linux.

*Unofficial WhatsApp API for Linux: one small process, no browser. Send one JSON line to a Unix socket, get one JSON line back. 90 operations, including voice and video calls. The documentation and the messages are in Portuguese; operation names, fields and error codes are in English.*

> **Não oficial.** Este projeto não tem ligação com o WhatsApp nem com a Meta. O WhatsApp proíbe programas não oficiais nos termos de uso e pode bloquear a conta, por um tempo ou de vez. Prefira um número secundário, e não use para mandar mensagem em massa.

| | Memória | Processos |
| --- | --- | --- |
| WhatsApp Web no Brave, ainda no código de entrar | 740 MB | 12 |
| Este, no mesmo ponto | 10 MB | 1 |
| Este, com uma conta de 92 conversas e 81 grupos | até 22 MB | 1 |

Medido em 27/12/2026. Parado, não usa processador.

## Instalar

Precisa de Rust 1.95 ou mais novo, um compilador C e `cmake`.

```bash
cargo install --locked --git https://github.com/LQ13ofc/unofficial-whatsapp-api
```

Para usar tudo:

| Programa | Para quê |
| --- | --- |
| `ffmpeg` | preparar fotos, vídeos, áudios e figurinhas; câmera e imagem da ligação (`ffplay`) |
| `parec`, `pacat`, `pactl` | som da ligação (`libpulse` ou `pulseaudio-utils`) |
| PipeWire, com o módulo `echo-cancel` | tirar da ligação o som da caixa. Sem ele, o microfone vai como é |

## Começar

Abra o programa e deixe-o aberto:

```bash
unofficial-whatsapp-api
```

Em outro terminal, entre na conta. Pelo QR, com `jq` e `qrencode`:

```bash
unofficial-whatsapp-api ask '{"op":"status"}' | jq -r .code | qrencode -t ansiutf8
```

Ou por um código de 8 letras, digitado no celular em **Aparelhos conectados › Conectar aparelho › Conectar com número de telefone**:

```bash
unofficial-whatsapp-api ask '{"op":"pair","phone":"5511999990000"}'
```

O QR muda a cada 20 a 60 segundos. Se ninguém entrar em uns 3 minutos, o programa fecha: abra de novo.

Mande uma mensagem:

```bash
unofficial-whatsapp-api ask '{"op":"send","chat":"5511999990000","text":"Olá"}'
```

### Abrir junto com o PC

Em `~/.config/systemd/user/unofficial-whatsapp-api.service`, e depois `systemctl --user enable --now unofficial-whatsapp-api`:

```ini
[Service]
ExecStart=%h/.cargo/bin/unofficial-whatsapp-api
Restart=on-failure

[Install]
WantedBy=default.target
```

## Usar de um programa

Conecte no socket, escreva uma linha JSON e leia uma linha JSON. Cada conexão leva um pedido. Em Python:

```python
import json, os, socket

def ask(op, **fields):
    with socket.socket(socket.AF_UNIX) as s:
        s.connect(os.environ["XDG_RUNTIME_DIR"] + "/unofficial-whatsapp-api.sock")
        s.sendall(json.dumps({"op": op, **fields}).encode() + b"\n")
        return json.loads(s.makefile().readline())

for chat in ask("chats")["chats"][:5]:
    print(chat["name"], chat["unread"], chat["last"])
```

A resposta sempre tem `ok`. Quando é `false`, vêm `error`, um código fixo, e `message`, um texto para mostrar:

| `error` | Quando |
| --- | --- |
| `bad_request` | falta um campo ou ele está errado |
| `offline` | não está conectado |
| `not_found` | a mensagem, o arquivo, a ligação ou o contato não existe |
| `busy` | já há uma ligação |
| `forbidden` | quem pediu está dentro de uma caixa isolada (veja [Segurança](#segurança)) |
| `failed` | o WhatsApp ou um programa do PC recusou |

### Saber o que acontece

`events` mantém a conexão aberta e escreve um aviso por linha:

```bash
unofficial-whatsapp-api ask '{"op":"events"}'
```

Quem não pode manter a conexão aberta pede `changes` com o último número que viu, e repete com o `last` da resposta. Se vier `lost: true`, leia as listas de novo.

| Aviso | Quando |
| --- | --- |
| `status` | mudou o estado: `offline`, `pair`, `online`, `logged_out`, `banned`, `outdated` |
| `message` | chegou ou saiu uma mensagem |
| `changed` | uma mensagem mudou: `set` tem só os campos que mudaram; `null` tira o campo |
| `chats` | a lista de conversas mudou |
| `typing`, `presence` | alguém digita; alguém que você pediu para acompanhar (`watch`) ficou online |
| `group` | um grupo mudou |
| `call` | a ligação tocou, começou, mudou ou acabou (`call` vazio) |
| `scheduled` | uma mensagem foi agendada |

### Conversas e mensagens

`chat` é o id que vem em `chats`, ou o número com o código do país. Alguns números do Brasil estão no WhatsApp sem o 9: na dúvida, `check` devolve o id certo. As horas são em segundos.

**Mensagem:** `id`, `from`, `name`, `mine`, `when`, `kind`, `text` e, quando há:

- `media`: `mime`, `size`, `name`, `seconds`
- `reply`: a mensagem respondida
- `reactions`, `votes` (enquete) e `answers` (evento): por pessoa; `me` é você
- `state`: `delivered`, `read`, `played`
- `edited`, `deleted`, `starred`, `pinned`

**Arquivos:** `send_file` aceita o caminho completo de um arquivo do PC, ou o nome de um mandado antes por `upload`. Uma linha tem até 8 MB: mande em pedaços de até 5 MB com `append`. `download` devolve o caminho. Até 100 MB por arquivo.

**Ligação:** `status` traz `call` com `phase` (`ringing`, `calling`, `talking`), `muted`, `video`, `camera` e `video_asked`. O vídeo da outra pessoa aparece numa janela do `ffplay`. Quando ela pede vídeo, `video_asked` fica verdadeiro, e `video` aceita.

## Os 90 pedidos

`help` devolve esta lista em JSON, para montar uma tela a partir dela. `?` é um campo que pode faltar.

### Conexão

| Pedido | Campos | O que faz |
| --- | --- | --- |
| `help` |  | Esta lista e a versão |
| `status` |  | Estado da conexão, código do QR, não lidas e ligação em curso |
| `events` |  | Mantém a linha aberta com os avisos. Só direto no socket |
| `changes` | `since` | Avisos depois de um número. `lost`: leia as listas de novo |
| `pair` | `phone` | Código de 8 letras para entrar sem QR, digitado no celular |
| `logout` |  | Desvincula e apaga tudo daqui |

### Conversas e mensagens

| Pedido | Campos | O que faz |
| --- | --- | --- |
| `chats` | `archived?` | Conversas, da mais nova à mais antiga, as fixadas antes |
| `messages` | `chat, limit?, before?` | Mensagens de uma conversa |
| `older` | `chat` | Pede ao celular 50 mensagens mais antigas; elas chegam depois, com o aviso `chats` |
| `search` | `text, chat?` | Procura nas mensagens guardadas |
| `starred` |  | Mensagens com estrela |

### Enviar

| Pedido | Campos | O que faz |
| --- | --- | --- |
| `send` | `chat, text, reply?, mentions?` | Texto |
| `send_file` | `chat, file, kind?, caption?, reply?, view_once?` | Arquivo. kind: image, video, gif, audio, voice, sticker, document |
| `send_location` | `chat, latitude, longitude, name?` | Lugar |
| `send_contact` | `chat, name, phone` | Contato |
| `send_poll` | `chat, question, options, max?` | Enquete |
| `vote` | `chat, id, options` | Vota numa enquete; lista vazia retira o voto |
| `send_event` | `chat, name, start, end?, description?, place?, link?` | Evento, com as horas em segundos |
| `event_reply` | `chat, id, answer` | Responde a um evento. answer: going, maybe, not_going |
| `schedule` | `chat, text, when` | Texto para uma hora marcada, em segundos |

### Agir numa mensagem

| Pedido | Campos | O que faz |
| --- | --- | --- |
| `react` | `chat, id, emoji` | Reage; emoji vazio retira |
| `edit` | `chat, id, text` | Corrige um texto seu |
| `delete` | `chat, id, everyone?` | Apaga para você ou para todos |
| `forward` | `chat, id, to` | Encaminha |
| `star` | `chat, id, on` | Estrela |
| `pin_message` | `chat, id, on, days?` | Fixa na conversa por 1, 7 ou 30 dias |

### Arquivos

| Pedido | Campos | O que faz |
| --- | --- | --- |
| `download` | `chat, id` | Baixa o arquivo de uma mensagem |
| `upload` | `name, data, append?` | Guarda um pedaço de arquivo, em Base64, para enviar depois |
| `files_clear` |  | Apaga os arquivos baixados e enviados |

### Conversa

| Pedido | Campos | O que faz |
| --- | --- | --- |
| `read` | `chat` | Marca como lida |
| `unread` | `chat` | Marca como não lida |
| `played` | `chat, id` | Diz que o áudio foi ouvido |
| `typing` | `chat, state` | state: composing, recording, paused |
| `archive` | `chat, on` | Arquiva |
| `pin` | `chat, on` | Fixa no alto da lista |
| `mute` | `chat, seconds` | Silencia: segundos, -1 para sempre, 0 volta |
| `clear` | `chat` | Apaga as mensagens da conversa |
| `remove_chat` | `chat` | Apaga a conversa |
| `disappearing` | `chat?, seconds` | Mensagens temporárias; sem chat, vale para conversas novas |

### Pessoas

| Pedido | Campos | O que faz |
| --- | --- | --- |
| `contacts` |  | Sua lista de contatos |
| `check` | `phones` | Diz quais números têm WhatsApp |
| `person` | `chat` | Recado, foto e números de uma pessoa ou grupo |
| `watch` | `chat, on` | Avisa quando a pessoa fica online |
| `available` | `on` | Aparecer online |
| `save_contact` | `chat, name` | Guarda um contato |
| `remove_contact` | `chat` | Tira um contato |
| `block` | `chat, on` | Bloqueia |
| `blocked` |  | Bloqueados |

### Grupos

| Pedido | Campos | O que faz |
| --- | --- | --- |
| `groups` |  | Grupos de que participa |
| `group` | `chat` | Dados e participantes de um grupo |
| `group_create` | `name, people` | Cria um grupo |
| `group_set` | `chat, name?, description?, picture?, locked?, announce?, approval?, everyone_adds?` | Muda um grupo |
| `group_people` | `chat, action, people` | action: add, remove, promote, demote, approve, reject |
| `group_requests` | `chat` | Quem pediu para entrar |
| `group_link` | `chat, reset?` | Link de convite |
| `group_join` | `link` | Entra por um link |
| `group_leave` | `chat` | Sai |

### Comunidades, etiquetas e lojas

| Pedido | Campos | O que faz |
| --- | --- | --- |
| `communities` |  | Comunidades de que participa |
| `community` | `chat` | Grupos de uma comunidade |
| `community_create` | `name, description?` | Cria uma comunidade |
| `community_group` | `chat, name, people` | Cria um grupo dentro dela |
| `community_link` | `chat, group, on` | Põe ou tira um grupo que já existe |
| `community_join` | `chat, group` | Entra num grupo dela |
| `community_end` | `chat` | Desfaz a comunidade; os grupos ficam |
| `labels` |  | Listas e etiquetas, com as conversas de cada uma |
| `label_set` | `name, id?, color?` | Cria ou muda uma etiqueta |
| `label_remove` | `id` | Apaga uma etiqueta |
| `label` | `chat, id, on` | Põe ou tira a etiqueta de uma conversa |
| `catalog` | `chat, after?` | Produtos de uma loja |

### Perfil e privacidade

| Pedido | Campos | O que faz |
| --- | --- | --- |
| `profile` |  | Seu nome e números |
| `profile_set` | `name?, about?, picture?` | Muda seu perfil; picture vazio tira a foto |
| `privacy` |  | Ajustes de privacidade |
| `privacy_set` | `what, who` | what: last, online, profile, status, groupadd, readreceipts, calladd, messages. who: all, contacts, none, match_last_seen, known |

### Status e canais

| Pedido | Campos | O que faz |
| --- | --- | --- |
| `statuses` |  | Status dos contatos nas últimas 24 horas |
| `status_send` | `text?, file?, caption?` | Publica um status para os seus contatos |
| `status_delete` | `id` | Apaga um status seu |
| `channels` |  | Canais que segue |
| `channel_find` | `link` | Acha um canal pelo link |
| `channel_follow` | `chat, on` | Segue ou deixa um canal |
| `channel_messages` | `chat, limit?` | Mensagens de um canal |

### Ligações

| Pedido | Campos | O que faz |
| --- | --- | --- |
| `calls` |  | Ligações feitas, recebidas e perdidas |
| `call` | `chat?, people?, link?, video?` | Liga para uma pessoa, um grupo, várias pessoas ou um link |
| `answer` | `video?` | Atende |
| `hangup` |  | Desliga ou recusa |
| `microphone` | `on` | Liga ou cala o microfone |
| `video` | `on` | Passa a ligação para vídeo, aceita o vídeo do outro lado, ou volta para voz |
| `camera` | `on, device?` | Mostra a câmera ou uma imagem escura. device: /dev/video0 |
| `invite` | `chat` | Chama mais alguém para a ligação |
| `hand` | `on` | Levanta a mão numa ligação em grupo |
| `call_link` | `video?` | Cria um link de ligação |

## Onde ficam os dados

Sem dizer nada, a conta fica em `~/.local/share/unofficial-whatsapp-api` e o socket em `$XDG_RUNTIME_DIR/unofficial-whatsapp-api.sock`. Para outros lugares, ou para mais de uma conta:

```bash
unofficial-whatsapp-api PASTA SOCKET
```

A pasta guarda as chaves da conta e até 600 mensagens por conversa. `logout` desvincula e apaga tudo isso.

## Segurança

- Só o dono lê a pasta (0700) e fala com o socket (0600). Qualquer programa aberto por você, fora de uma caixa, pode comandar a conta.
- Programas dentro de um contêiner ou de uma caixa (`bubblewrap`, Flatpak) são recusados, para um jogo não ler suas conversas nem ligar a câmera.
- **As conversas não são cifradas no disco.** Quem lê seus arquivos lê as mensagens e pode usar a conta. Não publique essa pasta.
- Nada sai para a rede além do WhatsApp. Para usar de outro aparelho, ponha na frente um servidor seu, com senha.

## O que foi testado

**Com uma conta de verdade:** entrar pelo código, histórico, baixar cada tipo de arquivo, ler grupos, canais, comunidades e privacidade; e, no chat consigo mesmo, enviar cada tipo de mensagem, responder, reagir, corrigir, apagar, encaminhar, votar e responder a um evento.

**Sem conta:** som da ligação sem eco, troca de câmera, renovação do QR, tudo que fica guardado.

**Ainda não testado com outra pessoa:** ligações, entregue e lida, "digitando", mudar grupos e comunidades, publicar status, etiquetas e agendar. Usam funções prontas da biblioteca, mas podem ter defeitos: [conte aqui](https://github.com/LQ13ofc/unofficial-whatsapp-api/issues).

**Limites:** uma mensagem agendada só aparece na conversa quando é entregue. Uma ligação por vez.

## Por dentro

O protocolo é da biblioteca [whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) (MIT).

| Arquivo | O que tem |
| --- | --- |
| `src/main.rs` | socket, avisos e o que chega |
| `src/ops.rs` | os pedidos |
| `src/store.rs` | conversas no disco |
| `src/media.rs` | arquivos, com o `ffmpeg` |
| `src/sound.rs`, `src/video.rs` | som e imagem da ligação |

O que o deixa leve: o histórico é lido uma conversa por vez, na memória fica só a lista de conversas, fotos e vídeos só vêm quando pedidos, e o som só existe durante a ligação.

```bash
cargo test
```

## Licença

[MIT](LICENSE). WhatsApp é marca da Meta Platforms, Inc.
