# unofficial-whatsapp-api

[English](README.md)

WhatsApp para os seus programas e para a sua IA, no Windows, no macOS e no Linux. Um arquivo pequeno, sem navegador e sem mais nada para instalar: mensagens, arquivos, grupos, comunidades, status, canais e ligações.

- **Para uma IA:** é um servidor [MCP](https://modelcontextprotocol.io). Claude, Codex, Cursor e outras usam direto.
- **Para qualquer linguagem:** um endereço HTTP local. Mande JSON, receba JSON.
- **Para o terminal:** `unofficial-whatsapp-api ask '{"op":"chats"}'`.

> **Não oficial.** Este projeto não tem ligação com o WhatsApp nem com a Meta. O WhatsApp proíbe programas não oficiais nos termos de uso e pode bloquear a conta, por um tempo ou de vez. Prefira um número secundário, e nunca use para mandar mensagem em massa.

## Instalar

Baixe o arquivo do seu sistema na [última versão](https://github.com/LQ13ofc/unofficial-whatsapp-api/releases/latest), ou use um comando.

**Windows** (PowerShell):

```powershell
$d = "$env:LOCALAPPDATA\Programs\unofficial-whatsapp-api"
curl.exe -fL -o "$env:TEMP\w.zip" https://github.com/LQ13ofc/unofficial-whatsapp-api/releases/latest/download/unofficial-whatsapp-api-windows-x86_64.zip
Expand-Archive -Force "$env:TEMP\w.zip" $d
[Environment]::SetEnvironmentVariable("Path", [Environment]::GetEnvironmentVariable("Path", "User") + ";$d", "User")
```

Depois, abra um terminal novo.

**macOS** (`arm64` é Apple Silicon; para Intel, use `macos-x86_64`):

```bash
curl -fL https://github.com/LQ13ofc/unofficial-whatsapp-api/releases/latest/download/unofficial-whatsapp-api-macos-arm64.tar.gz | tar xz ./unofficial-whatsapp-api
sudo mkdir -p /usr/local/bin && sudo mv unofficial-whatsapp-api /usr/local/bin/
```

**Linux**, qualquer distribuição (para ARM, use `linux-arm64`):

```bash
curl -fL https://github.com/LQ13ofc/unofficial-whatsapp-api/releases/latest/download/unofficial-whatsapp-api-linux-x86_64.tar.gz | tar xz ./unofficial-whatsapp-api
mkdir -p ~/.local/bin && mv unofficial-whatsapp-api ~/.local/bin/
```

Os arquivos não são assinados pela Apple nem pela Microsoft. Se você baixar pelo navegador, o sistema avisa antes de abrir: no Windows, **Mais informações › Executar assim mesmo**; no macOS, `xattr -d com.apple.quarantine unofficial-whatsapp-api`. Cada versão tem um `SHA256SUMS` para conferir os arquivos.

## Entrar na conta

```bash
unofficial-whatsapp-api page
```

Abre no navegador uma página com o código QR. No celular, no WhatsApp: **Aparelhos conectados › Conectar aparelho**, e aponte para o código. Para digitar um código no lugar, escolha **Usar o número do celular** na página.

Sem navegador, como num servidor:

| Comando | O que faz |
| --- | --- |
| `unofficial-whatsapp-api login` | Desenha o código QR no terminal |
| `unofficial-whatsapp-api login 5511999990000` | Dá um código de 8 letras para digitar no celular |

Você entra uma vez. A conta fica neste computador até você usar `logout` ou tirar o aparelho pelo celular.

## Usar com uma IA

Entre na conta antes, ou peça para a IA: ela mostra o código QR na conversa, ou dá o link da página.

**Claude Code**

```bash
claude mcp add whatsapp -- unofficial-whatsapp-api mcp
```

**Claude Desktop, Cursor e outras** que usam este formato:

```json
{
  "mcpServers": {
    "whatsapp": {
      "command": "unofficial-whatsapp-api",
      "args": ["mcp"]
    }
  }
}
```

**Codex**, em `~/.codex/config.toml`:

```toml
[mcp_servers.whatsapp]
command = "unofficial-whatsapp-api"
args = ["mcp"]
```

Se o programa não for achado, escreva o caminho inteiro dele em `command`. No Windows, dobre cada barra: `C:\\Users\\Ana\\…`.

A IA abre o programa sozinha quando ele está fechado, e ele fica aberto por trás.

**Cuidado.** Quem escreve para você também escreve para a IA: uma mensagem pode tentar dar ordens a ela. Deixe ligada, na sua IA, a confirmação antes de enviar. Para ela só ler, use `"args": ["mcp", "--read-only"]`: assim não manda, não apaga, não muda e não marca nada como lido.

Uma IA que não fala MCP pode usar o endereço HTTP: `/openapi.json` descreve tudo.

## Usar de um programa

Deixe o programa aberto (`unofficial-whatsapp-api`). Isto dá o endereço e a chave:

```bash
unofficial-whatsapp-api info
```

```json
{"url":"http://127.0.0.1:8791","token":"…","folder":"…"}
```

Os dois ficam os mesmos dali em diante. Cada pedido é `POST /v1/PEDIDO`, com os campos em JSON e a chave no cabeçalho.

**curl**

```bash
curl http://127.0.0.1:8791/v1/send -H "Authorization: Bearer $TOKEN" \
  -d '{"chat":"5511999990000","text":"Olá"}'
```

**Python**, sem instalar nada:

```python
import json, subprocess, urllib.request

info = json.loads(subprocess.check_output(["unofficial-whatsapp-api", "info"]))

def ask(op, **fields):
    request = urllib.request.Request(f"{info['url']}/v1/{op}", json.dumps(fields).encode(),
                                     {"Authorization": "Bearer " + info["token"]})
    return json.load(urllib.request.urlopen(request))

for chat in ask("chats")["chats"][:5]:
    print(chat["name"], chat["unread"], chat["last"])
```

O exemplo em JavaScript, que responde a quem escreve "ping", está no [README em inglês](README.md#use-from-a-program).

**Os 91 pedidos, com campos, respostas, avisos e erros: [docs/api.pt-BR.md](docs/api.pt-BR.md).**

## Comandos

| Comando | O que faz |
| --- | --- |
| `unofficial-whatsapp-api` | Abre o programa. Sem conta, abre também a página de entrar |
| `… page` | Abre a página de entrar no navegador |
| `… login [NÚMERO]` | Entra pelo terminal |
| `… ask JSON` | Faz um pedido. `ask -` lê da entrada padrão |
| `… mcp [--read-only]` | Atende uma IA |
| `… info` | Dá o endereço, a chave e a pasta |

Menos o primeiro, todos abrem o programa por trás se ele estiver fechado.

**Mais de uma conta:** dê uma pasta para cada, em qualquer comando: `--folder ~/whatsapp-trabalho`. Cada uma tem endereço e chave próprios.

**Outra porta:** `--port 9000`, uma vez.

### Abrir junto com o computador

**Windows:** `schtasks /create /tn WhatsAppAPI /sc onlogon /tr "unofficial-whatsapp-api info"`

**macOS e Linux:** os arquivos do `launchd` e do `systemd` estão no [README em inglês](README.md#open-with-the-computer).

## O que funciona em cada sistema

| | Windows | macOS | Linux |
| --- | --- | --- | --- |
| Mensagens, grupos, arquivos, fotos, figurinhas, áudios | sim | sim | sim |
| Vídeo MP4 com H.264, como os celulares gravam | sim | sim | sim |
| Outros formatos de vídeo | com `ffmpeg` | com `ffmpeg` | com `ffmpeg` |
| Ligação de voz | sim | sim | sim, com PipeWire ou PulseAudio |
| Sem o eco das caixas de som | use fone | use fone | com PipeWire |
| Ligação de vídeo | com `ffmpeg`, sem a sua câmera | com `ffmpeg`, sem a sua câmera | com `ffmpeg` |

O `ffmpeg` é opcional, e só para essas linhas. Ele também faz a imagem pequena de um vídeo antes de abrir.

## Segurança

- Só este computador alcança o endereço, e só com a chave. Sites abertos no navegador são recusados.
- Qualquer programa aberto por você pode ler a chave, e a conta, na sua pasta. Não abra o que você não confia.
- **As conversas não são cifradas no disco.** Quem lê seus arquivos lê as mensagens e pode usar a conta. Nunca publique essa pasta.
- Nada sai para a rede além do WhatsApp.
- Para usar de outro computador, não abra a porta: use um túnel SSH, `ssh -L 8791:127.0.0.1:8791 computador`.

Onde ficam os dados:

| Sistema | Pasta |
| --- | --- |
| Windows | `%LOCALAPPDATA%\unofficial-whatsapp-api` |
| macOS | `~/Library/Application Support/unofficial-whatsapp-api` |
| Linux | `~/.local/share/unofficial-whatsapp-api` |

Ela guarda as chaves da conta e até 600 mensagens de cada conversa. `logout` desvincula a conta e apaga tudo isso.

## Se algo der errado

| O que aparece | O que fazer |
| --- | --- |
| `offline` | Confira a internet. Se ninguém entrou, entre na conta |
| O código venceu | Peça outro na página, ou rode `login` de novo |
| O WhatsApp recusou mais um código | Tentativas demais. Espere alguns minutos, ou use o QR |
| `outdated` | O WhatsApp não aceita mais esta versão. Baixe a mais nova |
| `banned` | O WhatsApp bloqueou a conta. Abra o celular para ver o prazo |
| A porta está em uso | `--port` com outro número |
| O programa não abriu | Rode `unofficial-whatsapp-api` sozinho: ele diz o motivo |

## O que foi testado

**Com uma conta de verdade, no Linux, na versão 0.1:** entrar pelo código, histórico, baixar cada tipo de arquivo, ler grupos, canais, comunidades e privacidade; e, no chat consigo mesmo, enviar cada tipo de mensagem, responder, reagir, corrigir, apagar, encaminhar, votar e responder a um evento.

**No Windows, no macOS e no Linux, a cada mudança, sem conta:** abrir, o endereço, a chave, a página, o código QR, o servidor MCP, e preparar fotos, figurinhas e áudios.

**Ainda não testado:** ligações com outra pessoa, e qualquer ligação no Windows e no macOS; mudar grupos e comunidades; status, etiquetas e mensagens agendadas. Usam funções prontas da biblioteca, mas podem ter defeitos: [conte aqui](https://github.com/LQ13ofc/unofficial-whatsapp-api/issues).

## Compilar

Precisa de Rust 1.95 ou mais novo, um compilador C e `cmake`. O que é montado não precisa de nenhum deles.

```bash
cargo install --locked --git https://github.com/LQ13ofc/unofficial-whatsapp-api
```

O protocolo é da biblioteca [whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) (MIT).

## Licença

[MIT](LICENSE). WhatsApp é marca da Meta Platforms, Inc.
