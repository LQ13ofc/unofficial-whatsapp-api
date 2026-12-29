# unofficial-whatsapp-api

[Português](README.pt-BR.md)

WhatsApp for your programs and for your AI, on Windows, macOS and Linux. One small file, with no browser and nothing else to install: messages, files, groups, communities, status, channels and calls.

- **For an AI:** it is an [MCP](https://modelcontextprotocol.io) server. Claude, Codex, Cursor and others use it directly.
- **For any language:** a local HTTP address. Send JSON, get JSON.
- **For the terminal:** `unofficial-whatsapp-api ask '{"op":"chats"}'`.

> **Unofficial.** This project has no link with WhatsApp or Meta. The terms of WhatsApp forbid unofficial programs, and it may block your account, for a while or for good. Prefer a secondary number, and never use it for bulk messages.

## Install

Download the file for your system from the [latest release](https://github.com/LQ13ofc/unofficial-whatsapp-api/releases/latest), or use a command.

**Windows** (PowerShell):

```powershell
$d = "$env:LOCALAPPDATA\Programs\unofficial-whatsapp-api"
curl.exe -fL -o "$env:TEMP\w.zip" https://github.com/LQ13ofc/unofficial-whatsapp-api/releases/latest/download/unofficial-whatsapp-api-windows-x86_64.zip
Expand-Archive -Force "$env:TEMP\w.zip" $d
[Environment]::SetEnvironmentVariable("Path", [Environment]::GetEnvironmentVariable("Path", "User") + ";$d", "User")
```

Then open a new terminal.

**macOS** (`arm64` is Apple Silicon; for Intel, use `macos-x86_64`):

```bash
curl -fL https://github.com/LQ13ofc/unofficial-whatsapp-api/releases/latest/download/unofficial-whatsapp-api-macos-arm64.tar.gz | tar xz ./unofficial-whatsapp-api
sudo mkdir -p /usr/local/bin && sudo mv unofficial-whatsapp-api /usr/local/bin/
```

**Linux**, any distribution (for ARM, use `linux-arm64`):

```bash
curl -fL https://github.com/LQ13ofc/unofficial-whatsapp-api/releases/latest/download/unofficial-whatsapp-api-linux-x86_64.tar.gz | tar xz ./unofficial-whatsapp-api
mkdir -p ~/.local/bin && mv unofficial-whatsapp-api ~/.local/bin/
```

The files are not signed by Apple or Microsoft. If you download with the browser, the system warns before opening: on Windows, **More info › Run anyway**; on macOS, `xattr -d com.apple.quarantine unofficial-whatsapp-api`. Each release has a `SHA256SUMS` to check the files.

## Log in

```bash
unofficial-whatsapp-api page
```

It opens a page in your browser with the QR code. On your phone, in WhatsApp: **Linked devices › Link a device**, and point it at the code. To type a code instead, choose **Use my phone number instead** on the page.

Without a browser, as on a server:

| Command | What it does |
| --- | --- |
| `unofficial-whatsapp-api login` | Draws the QR code in the terminal |
| `unofficial-whatsapp-api login 14155550123` | Gives an 8-letter code to type on the phone |

You log in once. The account stays on this computer until you use `logout` or remove the device on the phone.

## Use with an AI

First log in, or ask the AI to: it shows the QR code in the chat, or gives you the link of the page.

**Claude Code**

```bash
claude mcp add whatsapp -- unofficial-whatsapp-api mcp
```

**Claude Desktop, Cursor and others** that take this format:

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

**Codex**, in `~/.codex/config.toml`:

```toml
[mcp_servers.whatsapp]
command = "unofficial-whatsapp-api"
args = ["mcp"]
```

If the program is not found, write its whole path in `command`. On Windows, double each backslash: `C:\\Users\\Ana\\…`.

The AI opens the program by itself when it is closed, and it stays open in the background.

**Be careful.** Whoever writes to you writes to the AI too: a message may try to give it orders. Keep the confirmation before sending turned on in your AI. To let it only read, use `"args": ["mcp", "--read-only"]`: it cannot send, delete, change or mark anything as read.

An AI that does not speak MCP can use the HTTP address: `/openapi.json` describes it all.

## Use from a program

Leave the program open (`unofficial-whatsapp-api`). This gives the address and the token:

```bash
unofficial-whatsapp-api info
```

```json
{"url":"http://127.0.0.1:8791","token":"…","folder":"…"}
```

Both stay the same from then on. Each operation is `POST /v1/OPERATION`, with its fields in JSON and the token in the header.

**curl**

```bash
curl http://127.0.0.1:8791/v1/send -H "Authorization: Bearer $TOKEN" \
  -d '{"chat":"14155550123","text":"Hello"}'
```

**Python**, with nothing to install:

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

**JavaScript** (Node 18 or newer), answering whoever writes "ping":

```js
import { execFileSync } from 'node:child_process';

const { url, token } = JSON.parse(execFileSync('unofficial-whatsapp-api', ['info']));
const headers = { Authorization: `Bearer ${token}` };
const ask = async (op, fields = {}) =>
  (await fetch(`${url}/v1/${op}`, { method: 'POST', headers, body: JSON.stringify(fields) })).json();

let text = '';
for await (const piece of (await fetch(`${url}/v1/events`, { headers })).body.pipeThrough(new TextDecoderStream())) {
  text += piece;
  const lines = text.split('\n');
  text = lines.pop();
  for (const line of lines.filter((l) => l.startsWith('data: '))) {
    const event = JSON.parse(line.slice(6));
    if (event.event === 'message' && !event.message.mine && event.message.text === 'ping')
      await ask('send', { chat: event.chat, text: 'pong' });
  }
}
```

**All 91 operations, their fields, answers, events and errors: [docs/api.md](docs/api.md).**

## Commands

| Command | What it does |
| --- | --- |
| `unofficial-whatsapp-api` | Opens the program. Without an account, opens the login page too |
| `… page` | Opens the login page in the browser |
| `… login [PHONE]` | Logs in from the terminal |
| `… ask JSON` | Asks something. `ask -` reads it from the standard input |
| `… mcp [--read-only]` | Serves an AI |
| `… info` | Gives the address, the token and the folder |

Except for the first, they open the program in the background if it is closed.

**More than one account:** give each its folder, in any command: `--folder ~/work-whatsapp`. Each has its own address and token.

**Another port:** `--port 9000`, once.

### Open with the computer

**Windows:** `schtasks /create /tn WhatsAppAPI /sc onlogon /tr "unofficial-whatsapp-api info"`

**macOS:** in `~/Library/LaunchAgents/whatsapp-api.plist`, and then `launchctl load ~/Library/LaunchAgents/whatsapp-api.plist`:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>whatsapp-api</string>
  <key>ProgramArguments</key><array><string>/usr/local/bin/unofficial-whatsapp-api</string></array>
  <key>RunAtLoad</key><true/>
</dict></plist>
```

**Linux:** in `~/.config/systemd/user/whatsapp-api.service`, and then `systemctl --user enable --now whatsapp-api`:

```ini
[Service]
ExecStart=%h/.local/bin/unofficial-whatsapp-api
Restart=on-failure

[Install]
WantedBy=default.target
```

## What works on each system

| | Windows | macOS | Linux |
| --- | --- | --- | --- |
| Messages, groups, files, pictures, stickers, audio | yes | yes | yes |
| MP4 video with H.264, as phones record | yes | yes | yes |
| Other video formats | with `ffmpeg` | with `ffmpeg` | with `ffmpeg` |
| Voice calls | yes | yes | yes, with PipeWire or PulseAudio |
| Without the echo of the speakers | use headphones | use headphones | with PipeWire |
| Video calls | with `ffmpeg`, without your camera | with `ffmpeg`, without your camera | with `ffmpeg` |

`ffmpeg` is optional, and only for those lines. It also makes the small picture of a video before it is opened.

## Security

- Only this computer reaches the address, and only with the token. Sites open in the browser are refused.
- Any program you run can read the token, and the account, from your folder. Do not run what you do not trust.
- **The chats are not encrypted on the disk.** Whoever reads your files reads the messages and can use the account. Never publish that folder.
- Nothing goes out to the network except to WhatsApp.
- To use it from another computer, do not open the port: use an SSH tunnel, `ssh -L 8791:127.0.0.1:8791 computer`.

Where the data is:

| System | Folder |
| --- | --- |
| Windows | `%LOCALAPPDATA%\unofficial-whatsapp-api` |
| macOS | `~/Library/Application Support/unofficial-whatsapp-api` |
| Linux | `~/.local/share/unofficial-whatsapp-api` |

It keeps the keys of the account and up to 600 messages of each chat. `logout` unlinks the account and erases them.

## If something goes wrong

| What you see | What to do |
| --- | --- |
| `offline` | Check the internet. If nobody logged in, log in |
| The code expired | Ask for another on the page, or run `login` again |
| WhatsApp refused another code | Too many attempts. Wait some minutes, or use the QR code |
| `outdated` | WhatsApp no longer takes this version. Download the latest |
| `banned` | WhatsApp blocked the account. Open the phone to see for how long |
| The port is in use | `--port` with another number |
| The program did not open | Run `unofficial-whatsapp-api` by itself: it says why |

## What was tested

**With a real account, on Linux, in version 0.1:** logging in by the code, history, bringing each kind of file, reading groups, channels, communities and privacy; and, in the chat with oneself, sending each kind of message, replying, reacting, editing, deleting, forwarding, voting and answering an event.

**On Windows, macOS and Linux, at each change, without an account:** opening, the address, the token, the page, the QR code, the MCP server, and making pictures, stickers and audio ready.

**Not tested yet:** calls with another person, and any call on Windows and macOS; changing groups and communities; status, labels and scheduled messages. They use ready functions of the library, but may have faults: [tell us](https://github.com/LQ13ofc/unofficial-whatsapp-api/issues).

## Build it

It needs Rust 1.95 or newer, a C compiler and `cmake`. What is built needs none of them.

```bash
cargo install --locked --git https://github.com/LQ13ofc/unofficial-whatsapp-api
```

| File | What it has |
| --- | --- |
| `src/main.rs` | commands, the connection and what arrives |
| `src/http.rs` | the HTTP address |
| `src/login.rs`, `src/login.html` | logging in |
| `src/mcp.rs` | the server for an AI |
| `src/ops.rs` | the operations and their description |
| `src/lang.rs` | the messages in English |
| `src/store.rs` | chats on the disk |
| `src/media.rs`, `src/sound.rs`, `src/video.rs` | files, and the sound and picture of calls |

`cargo test` checks the code, and `python tests/smoke.py PROGRAM` the built program. `UPDATE_DOCS=1 cargo test` writes the tables of `docs/`.

The protocol is by [whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) (MIT).

## License

[MIT](LICENSE). WhatsApp is a trademark of Meta Platforms, Inc.
