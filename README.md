# unofficial-whatsapp-api

[Português](README.pt-BR.md)

WhatsApp as a tool, for programs and for AIs. One file, with nothing else to install, on Windows, macOS and Linux.

There are 91 operations: messages, files, groups, communities, status, channels, profile and calls. All of them work in any of these ways:

| Way | How |
| --- | --- |
| Local HTTP | `POST http://127.0.0.1:8791/v1/send` |
| AI ([MCP](https://modelcontextprotocol.io)) | `unofficial-whatsapp-api mcp` |
| Terminal | `unofficial-whatsapp-api ask '{"op":"chats"}'` |

**All operations, fields, answers, events and errors: [docs/api.md](docs/api.md).**

> **Unofficial.** Not connected to WhatsApp or Meta. WhatsApp forbids unofficial programs and may block the account. Prefer a secondary number, and never send messages in bulk.

## Download

[Latest release](https://github.com/LQ13ofc/unofficial-whatsapp-api/releases/latest), for `windows-x86_64`, `macos-arm64`, `macos-x86_64`, `linux-x86_64` and `linux-arm64`. Unpack it and use it.

Each system has three files:

| File | `ffmpeg` and `ffplay` |
| --- | --- |
| pure | not used |
| `-ffmpeg` | uses the ones installed in the PC |
| `-full` | carried inside (much larger; they are GPL, see `FFMPEG-LICENSE.txt`) |

`-full` exists only where there is a program that may be distributed.

The file is not signed. If Windows warns: **More info › Run anyway**. On macOS: `xattr -d com.apple.quarantine unofficial-whatsapp-api`.

## Commands

| Command | What it does |
| --- | --- |
| `unofficial-whatsapp-api` | Opens the program. Without an account, opens the login page |
| `… login [PHONE]` | Logs in from the terminal: QR code or, with the number, 8 letters to type on the phone |
| `… page` | Logs in by the page, in the browser |
| `… info` | Gives the address, the token and the folder of the data |
| `… ask JSON` | Asks something. `ask -` reads it from the standard input |
| `… mcp [--read-only]` | Serves an AI. With `--read-only`, it only reads |

Except for the first, they open the program in the background if it is closed. `--folder FOLDER` uses another account, and `--port PORT` another port.

## From a program

```python
import json, subprocess, urllib.request

info = json.loads(subprocess.check_output(["unofficial-whatsapp-api", "info"]))

def ask(op, **fields):
    request = urllib.request.Request(f"{info['url']}/v1/{op}", json.dumps(fields).encode(),
                                     {"Authorization": "Bearer " + info["token"]})
    return json.load(urllib.request.urlopen(request))

ask("send", chat="14155550123", text="Hello")
```

`/openapi.json` describes it all for tools that generate code.

## From an AI

The MCP server is the command `unofficial-whatsapp-api` with the argument `mcp`. In the most common format:

```json
{"mcpServers": {"whatsapp": {"command": "unofficial-whatsapp-api", "args": ["mcp"]}}}
```

Use the whole path of the program if it is not in the `PATH`.

**Careful:** a message you receive may try to give orders to the AI. Keep on, in your AI, the confirmation before sending, or use `--read-only`.

## Security

- Only this computer reaches the address, and only with the token. Sites open in the browser are refused.
- **The chats are not encrypted on the disk.** Whoever reads the folder of the data reads the messages and can use the account.
- Nothing goes out to the network except to WhatsApp.

## What was tested

- **With a real account, in version 0.1, on Linux:** logging in by the code, history, files, and each kind of message in the chat with oneself.
- **On the three systems, at each change, without an account:** opening, logging in up to the code, HTTP, MCP, and making pictures, stickers and audio ready.
- **Not yet:** calls, with the raw sound and picture too; changing groups and communities; status, labels and scheduled messages. [Tell us what fails](https://github.com/LQ13ofc/unofficial-whatsapp-api/issues).

## Build it

With Rust 1.95, a C compiler and `cmake`:

```bash
cargo install --locked --git https://github.com/LQ13ofc/unofficial-whatsapp-api
```

This gives the pure program, the same as the releases. `ffmpeg` and `ffplay` are optional, and each has three choices:

| | How to build |
| --- | --- |
| Not used | as above |
| Use the one of the PC | `--features ffmpeg,ffplay` |
| Carried inside the file | the same, with `EMBED_FFMPEG=/path/ffmpeg` and `EMBED_FFPLAY=/path/ffplay` before the command |

You may ask for only one of them. To carry them inside, use static programs (that need nothing else). Who gives the result to others also follows their license.

| | What changes |
| --- | --- |
| `ffmpeg` | other videos and moving GIFs are converted, videos get a small picture, and a call uses the camera (on Linux) |
| `ffplay` | a video call opens in a window |

Without them, or with `"raw": true`, the picture of a call goes by `/call/video`, and other videos go as documents.

The protocol is by [whatsapp-rust](https://github.com/oxidezap/whatsapp-rust). License [MIT](LICENSE). WhatsApp is a trademark of Meta Platforms, Inc.
