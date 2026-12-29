# unofficial-whatsapp-api

[English](README.md)

WhatsApp como ferramenta, para programas e para IAs. Um arquivo, sem nada para instalar junto, no Windows, no macOS e no Linux.

São 91 pedidos: mensagens, arquivos, grupos, comunidades, status, canais, perfil e ligações. Todos funcionam por qualquer caminho:

| Caminho | Como |
| --- | --- |
| HTTP local | `POST http://127.0.0.1:8791/v1/send` |
| IA ([MCP](https://modelcontextprotocol.io)) | `unofficial-whatsapp-api mcp` |
| Terminal | `unofficial-whatsapp-api ask '{"op":"chats"}'` |

**Todos os pedidos, campos, respostas, avisos e erros: [docs/api.pt-BR.md](docs/api.pt-BR.md).**

> **Não oficial.** Sem ligação com o WhatsApp nem com a Meta. O WhatsApp proíbe programas não oficiais e pode bloquear a conta. Prefira um número secundário, e nunca mande mensagem em massa.

## Baixar

[Última versão](https://github.com/LQ13ofc/unofficial-whatsapp-api/releases/latest), para `windows-x86_64`, `macos-arm64`, `macos-x86_64`, `linux-x86_64` e `linux-arm64`. Descompacte e use.

Cada sistema tem três arquivos:

| Arquivo | `ffmpeg` e `ffplay` |
| --- | --- |
| puro | não usa |
| `-ffmpeg` | usa os instalados no PC |
| `-full` | já vêm dentro (é bem maior; eles são GPL, ver `FFMPEG-LICENSE.txt`) |

O `-full` só existe onde há um executável que pode ser distribuído.

Os arquivos não são assinados. Se o Windows avisar: **Mais informações › Executar assim mesmo**. No macOS: `xattr -d com.apple.quarantine unofficial-whatsapp-api`.

## Comandos

| Comando | O que faz |
| --- | --- |
| `unofficial-whatsapp-api` | Abre o programa. Sem conta, abre a página de entrar |
| `… login [NÚMERO]` | Entra pelo terminal: código QR ou, com o número, 8 letras para digitar no celular |
| `… page` | Entra pela página, no navegador |
| `… info` | Dá o endereço, a chave e a pasta dos dados |
| `… ask JSON` | Faz um pedido. `ask -` lê da entrada padrão |
| `… mcp [--read-only]` | Atende uma IA. Com `--read-only`, ela só lê |

Menos o primeiro, todos abrem o programa por trás se ele estiver fechado. `--folder PASTA` usa outra conta, e `--port PORTA` outra porta.

## De um programa

```python
import json, subprocess, urllib.request

info = json.loads(subprocess.check_output(["unofficial-whatsapp-api", "info"]))

def ask(op, **fields):
    request = urllib.request.Request(f"{info['url']}/v1/{op}", json.dumps(fields).encode(),
                                     {"Authorization": "Bearer " + info["token"]})
    return json.load(urllib.request.urlopen(request))

ask("send", chat="5511999990000", text="Olá")
```

`/openapi.json` descreve tudo para ferramentas que geram código.

## De uma IA

O servidor MCP é o comando `unofficial-whatsapp-api` com o argumento `mcp`. No formato mais comum:

```json
{"mcpServers": {"whatsapp": {"command": "unofficial-whatsapp-api", "args": ["mcp"]}}}
```

Use o caminho inteiro do programa se ele não estiver no `PATH`.

**Cuidado:** uma mensagem recebida pode tentar dar ordens à IA. Deixe ligada, na sua IA, a confirmação antes de enviar, ou use `--read-only`.

## Segurança

- Só este computador alcança o endereço, e só com a chave. Sites abertos no navegador são recusados.
- **As conversas não são cifradas no disco.** Quem lê a pasta dos dados lê as mensagens e pode usar a conta.
- Nada sai para a rede além do WhatsApp.

## O que foi testado

- **Com uma conta de verdade, na versão 0.1, no Linux:** entrar pelo código, histórico, arquivos, e cada tipo de mensagem no chat consigo mesmo.
- **Nos três sistemas, a cada mudança, sem conta:** abrir, entrar até o código, HTTP, MCP, e preparar fotos, figurinhas e áudios.
- **Ainda não:** ligações, com o som e o vídeo puros também; mudar grupos e comunidades; status, etiquetas e mensagens agendadas. [Conte o que falhar](https://github.com/LQ13ofc/unofficial-whatsapp-api/issues).

## Compilar

Com Rust 1.95, um compilador C e `cmake`:

```bash
cargo install --locked --git https://github.com/LQ13ofc/unofficial-whatsapp-api
```

Isso dá o programa puro, igual ao das versões prontas. `ffmpeg` e `ffplay` são opcionais, e cada um tem três escolhas:

| | Como montar |
| --- | --- |
| Não usar | como acima |
| Usar o do PC | `--features ffmpeg,ffplay` |
| Levar dentro do arquivo | o mesmo, com `EMBED_FFMPEG=/caminho/ffmpeg` e `EMBED_FFPLAY=/caminho/ffplay` antes do comando |

Dá para pedir só um dos dois. Para levar dentro, use executáveis estáticos (que não precisam de mais nada). Ao distribuir o resultado, vale também a licença deles.

| | O que muda |
| --- | --- |
| `ffmpeg` | outros vídeos e GIF animado são convertidos, vídeos ganham miniatura, e a ligação usa a câmera (no Linux) |
| `ffplay` | a ligação de vídeo abre numa janela |

Sem eles, ou com `"raw": true`, a imagem da ligação passa por `/call/video`, e os outros vídeos vão como documento.

O protocolo é da biblioteca [whatsapp-rust](https://github.com/oxidezap/whatsapp-rust). Licença [MIT](LICENSE). WhatsApp é marca da Meta Platforms, Inc.
