# API reference

[Português](api.pt-BR.md)

The same operations are reached in four ways. All of them take one JSON object and give one back.

| Way | How to ask `chats` |
| --- | --- |
| HTTP | `POST http://127.0.0.1:8791/v1/chats` |
| Terminal | `unofficial-whatsapp-api ask '{"op":"chats"}'` |
| AI (MCP) | the tool `chats`; the less common ones through the tool `more` |
| Unix socket, on Linux | `{"op":"chats"}` and a line break to `$XDG_RUNTIME_DIR/unofficial-whatsapp-api.sock`; one request for each connection |

## HTTP

`unofficial-whatsapp-api info` gives the address and the token. The same is in `api.json`, in the data folder.

| Address | What it does |
| --- | --- |
| `POST /v1/OPERATION` | Does the operation. The fields go in the body, in JSON, up to 8 MB |
| `GET /v1/OPERATION` | The same without fields, for those that only read |
| `GET /v1/events` | Server-sent events: `data: {…}` for each |
| `GET /files/NAME` | A file brought by `download` or given to `upload` |
| `GET /openapi.json` | This reference for other tools. No token needed |
| `GET /login` | The login page. It opens with the link that `login` gives in `page` |

All but the last two need the header `Authorization: Bearer TOKEN`. The answer closes the connection. Requests of other sites, and with another `Host`, are refused.

## Sound and picture of a call

The program uses the microphone and the speaker of the PC. With `"raw": true` in `call` or `answer`, it uses neither: the sound goes through here, and who uses the API decides where it comes from and where it goes. The picture always goes through here; the camera (with ffmpeg) and the window (with ffplay) of the PC take its place, except with `"raw": true`.

| Address | What it carries |
| --- | --- |
| `GET /call/sound` | What the other side says, until the call ends |
| `POST /call/sound` | What the other side will hear. It may be a whole file: it goes out at the pace of speech. With nothing, it is silence |
| `GET /call/video` | What the other side shows |
| `POST /call/video` | What the other side will see, sent at the pace it is to be seen |

Sound: PCM of 16 bits, little-endian, 16000 Hz, one channel. Picture: H.264 in Annex B. The body of the `POST` may have a length, come in chunks (`chunked`), or end when the connection closes. With no open call, the answer is `not_found`.

## Answers and errors

`ok` is always there. When it is `false`, `error` is a fixed code and `message` is a text to show, in Portuguese on a PC in Portuguese and in English on the others. `"lang": "en"` or `"pt"` in any request chooses.

```json
{"ok": false, "error": "not_found", "message": "This message is not kept here"}
```

| `error` | HTTP | When |
| --- | --- | --- |
| `bad_request` | 400, 405 | a field is missing or wrong |
| `unauthorized` | 401 | the token is missing or wrong |
| `forbidden` | 403 | asked from a site, another address or, on the socket, a sandbox |
| `not_found` | 404 | the message, file, call, contact or operation does not exist |
| `busy` | 409 | there is already a call, or an account |
| `failed` | 502 | WhatsApp, or a program of the PC, refused |
| `offline` | 503 | not connected, or nobody logged in |

## Logging in

1. Ask `login`. The answer has `code` (what the QR says), `svg` (the QR drawn) and `page` (a ready page for the browser). With `phone`, it also has `pair_code`, to type on the phone.
2. Show one of them.
3. Ask `status` each second, or follow `events`. The QR changes by itself: draw the new `code`, or ask `status` with `"image": true` for a new `svg`.
4. `entering` tells that the phone took the code. `status` turns to `online`.
5. After about 3 minutes without anybody, `status` is `expired`. Ask `login` again.

| `status` | What it is |
| --- | --- |
| `offline` | connecting, or without internet: it goes on trying |
| `pair` | waiting for the phone |
| `expired` | nobody logged in: ask `login` |
| `online` | connected |
| `logged_out` | the account left, here or on the phone; its chats were erased |
| `banned` | blocked by WhatsApp for a while |
| `outdated` | WhatsApp no longer takes this version |

`expires` and `pair_expires` are the seconds left of each code.

## Objects

**Chat:** `id`, `name`, `last` (start of the last text), `when`, `unread`, `archived`, `pinned`, `muted` (until when; 0 no, -1 always), `group`.

**Message:** `id`, `from`, `name`, `mine`, `when`, `kind`, `text` and, when there is:

| Field | What it is |
| --- | --- |
| `media` | `mime`, `size`, `name`, `seconds` |
| `reply` | the message answered: `id`, `from`, `text` |
| `reactions`, `votes`, `answers` | by person; `me` is you |
| `options`, `max` | of a poll |
| `latitude`, `longitude` | of a place |
| `vcard` | of a contact |
| `description`, `start`, `end`, `place`, `link`, `canceled` | of an event |
| `state` | of yours: `delivered`, `read`, `played` |
| `edited`, `deleted`, `starred`, `pinned` | `true` |

`kind` is `text`, `image`, `video`, `voice`, `audio`, `sticker`, `document`, `location`, `contact`, `poll` or `event`.

**Channel:** `chat`, `name`, `description`, `followers`, `picture`, `muted`.

**Call** (in `status`): `chat`, `name`, `phase` (`ringing`, `calling`, `talking`), `muted`, `video`, `video_asked` (the other side wants video: `video` accepts).

**Chat ids:** `chat` takes an id from `chats` or a phone number with the country code. Some numbers of Brazil are on WhatsApp without the 9: when in doubt, `check` gives the right id. Times are in seconds since 1970.

## Files

`send_file` takes the whole path of a file of this PC, or the name of one given before to `upload`, in pieces of up to 5 MB with `append`. Up to 100 MB for each file.

| Kind | What is taken | What is sent |
| --- | --- | --- |
| `image` | JPEG, PNG, WebP, GIF, BMP | JPEG |
| `sticker` | the same | WebP, 512 by 512, up to 100 KB |
| `voice`, `audio` | MP3, M4A, OGG, WAV, FLAC | Ogg with Opus. MP3 and M4A go as they are in `audio` |
| `video`, `gif` | MP4 or MOV with H.264; others go as `document`, or are converted if built with ffmpeg | MP4 |
| `document` | anything | the same |

## Events

`events` keeps the line open. Who cannot keep one open asks `changes` with the last number seen, and repeats with the `last` of the answer. If `lost` is `true`, read the lists again.

| `event` | When | Fields |
| --- | --- | --- |
| `status` | the state changed | `status` |
| `message` | a message came or went | `chat`, `name`, `unread`, `message` |
| `changed` | a message changed | `chat`, `id`, `set`: only what changed; `null` takes a field out |
| `chats` | the list of chats changed | |
| `typing` | someone types or records | `chat`, `from`, `name`, `state` |
| `presence` | someone you asked to `watch` came or left | `chat`, `online`, `last_seen` |
| `group` | a group changed | `chat` |
| `call` | a call rang, began, changed or ended | `call`; `null` when it ended |
| `scheduled` | a message was scheduled | `chat`, `when` |

## The 91 operations

`help` gives this list in JSON. `?` is a field that may be left out. The column of answers says what comes besides `ok`.

<!-- operations -->

### Connection

| Operation | Fields | What it does | Answer |
| --- | --- | --- | --- |
| `help` |  | This list and the version | `version`, `ffmpeg` and `ffplay` (built with each), `ops` (`op`, `fields`, `does`, `answers`) |
| `status` | `image?` | State of the connection, unread messages and the open call | `status`, `unread`, `call`, and while logging in `code`, `expires`, `pair_code`, `pair_expires`, `entering` |
| `events` |  | Keeps the line open and gives each event as it happens | One event per line |
| `changes` | `since` | Events after a number, for who cannot keep a line open. With lost, read the lists again | `last`, `lost`, `events` |
| `login` | `phone?` | Starts logging in, or goes on with it: gives the QR code and, with phone, the 8-letter code to type on the phone. Then ask status until it says online | The same as `status`, and `svg` (the QR drawn) and `page` (a login page for the browser, opened once) |
| `pair` | `phone` | The 8-letter code to log in without the QR. The same as login with phone | `code` |
| `logout` |  | Unlinks this device and erases everything kept here | `unlinked`: false if WhatsApp did not confirm, and the device has to be removed on the phone |

### Chats and messages

| Operation | Fields | What it does | Answer |
| --- | --- | --- | --- |
| `chats` | `archived?` | Chats, newest first, the pinned ones before | `chats`: list of Chat |
| `messages` | `chat`, `limit?`, `before?` | Messages of a chat, oldest first | `messages`: list of Message |
| `older` | `chat` | Asks the phone for 50 older messages; they arrive later, with the event chats |  |
| `search` | `text`, `chat?` | Looks in the messages kept here | `messages`: list of Message, with `chat` |
| `starred` |  | Starred messages | `messages`: list of Message, with `chat` |

### Sending

| Operation | Fields | What it does | Answer |
| --- | --- | --- | --- |
| `send` | `chat`, `text`, `reply?`, `mentions?` | Sends a text | `id` |
| `send_file` | `chat`, `file`, `kind?`, `caption?`, `reply?`, `view_once?` | Sends a file. kind: image, video, gif, audio, voice, sticker, document; without it, goes by the name. A video that is not MP4 with H.264 is converted with ffmpeg, and goes as a document without it | `id` |
| `send_location` | `chat`, `latitude`, `longitude`, `name?` | Sends a place | `id` |
| `send_contact` | `chat`, `name`, `phone` | Sends a contact | `id` |
| `send_poll` | `chat`, `question`, `options`, `max?` | Sends a poll. max: how many options each person may choose | `id` |
| `vote` | `chat`, `id`, `options` | Votes in a poll; an empty list takes the vote back |  |
| `send_event` | `chat`, `name`, `start`, `end?`, `description?`, `place?`, `link?` | Sends an event, with the times in seconds | `id` |
| `event_reply` | `chat`, `id`, `answer` | Answers an event. answer: going, maybe, not_going |  |
| `schedule` | `chat`, `text`, `when` | Sends a text at a given time, in seconds | `id`, `when` |

### Acting on a message

| Operation | Fields | What it does | Answer |
| --- | --- | --- | --- |
| `react` | `chat`, `id`, `emoji` | Reacts to a message; an empty emoji takes it back |  |
| `edit` | `chat`, `id`, `text` | Corrects a text of yours |  |
| `delete` | `chat`, `id`, `everyone?` | Deletes a message for you, or for everyone |  |
| `forward` | `chat`, `id`, `to` | Forwards a message to another chat | `id` |
| `star` | `chat`, `id`, `on` | Stars a message |  |
| `pin_message` | `chat`, `id`, `on`, `days?` | Pins a message in the chat for 1, 7 or 30 days |  |

### Files

| Operation | Fields | What it does | Answer |
| --- | --- | --- | --- |
| `download` | `chat`, `id` | Brings the file of a message | `file` (its name here), `path` |
| `upload` | `name`, `data`, `append?` | Keeps a piece of a file, in Base64, to send later | `file`, `size` |
| `files_clear` |  | Erases the files brought and uploaded |  |

### Chat settings

| Operation | Fields | What it does | Answer |
| --- | --- | --- | --- |
| `read` | `chat` | Marks a chat as read |  |
| `unread` | `chat` | Marks a chat as unread |  |
| `played` | `chat`, `id` | Tells that a voice message was heard |  |
| `typing` | `chat`, `state` | Shows that you are typing. state: composing, recording, paused |  |
| `archive` | `chat`, `on` | Archives a chat |  |
| `pin` | `chat`, `on` | Pins a chat at the top of the list |  |
| `mute` | `chat`, `seconds` | Mutes a chat for some seconds; -1 is always, 0 unmutes |  |
| `clear` | `chat` | Erases the messages of a chat |  |
| `remove_chat` | `chat` | Erases a chat |  |
| `disappearing` | `chat?`, `seconds` | Disappearing messages; without chat, for new chats. seconds: 0, 86400, 604800, 7776000 |  |

### People

| Operation | Fields | What it does | Answer |
| --- | --- | --- | --- |
| `contacts` |  | Your contacts | `people`: `chat`, `name` |
| `check` | `phones` | Tells which numbers are on WhatsApp | `people`: `chat`, `exists`, `business` |
| `person` | `chat` | About, picture and numbers of a person or group | `chat`, `name`, `picture` (address), `about`, `business`, `phone` |
| `watch` | `chat`, `on` | Tells with the event presence when the person is online |  |
| `available` | `on` | Appear online |  |
| `save_contact` | `chat`, `name` | Saves a contact |  |
| `remove_contact` | `chat` | Removes a contact |  |
| `block` | `chat`, `on` | Blocks a person |  |
| `blocked` |  | Blocked people | `people`: `chat`, `name` |

### Groups

| Operation | Fields | What it does | Answer |
| --- | --- | --- | --- |
| `groups` |  | Groups you are in | `groups`: `chat`, `name`, `people` (how many) |
| `group` | `chat` | Details and people of a group | `chat`, `name`, `description`, `created`, `people`: `chat`, `name`, `phone`, `admin` |
| `group_create` | `name`, `people` | Creates a group | `chat` |
| `group_set` | `chat`, `name?`, `description?`, `picture?`, `locked?`, `announce?`, `approval?`, `everyone_adds?` | Changes a group; an empty picture or description takes it out |  |
| `group_people` | `chat`, `action`, `people` | Changes the people of a group. action: add, remove, promote, demote, approve, reject | `people`: `chat`, `error` |
| `group_requests` | `chat` | Who asked to join | `people`: `chat`, `name`, `when` |
| `group_link` | `chat`, `reset?` | Invite link; reset makes a new one | `link` |
| `group_join` | `link` | Joins by a link |  |
| `group_leave` | `chat` | Leaves a group |  |

### Communities, labels and shops

| Operation | Fields | What it does | Answer |
| --- | --- | --- | --- |
| `communities` |  | Communities you are in | `communities`: `chat`, `name` |
| `community` | `chat` | Groups of a community | `groups`: `chat`, `name`, `people`, `announcements` |
| `community_create` | `name`, `description?` | Creates a community | `chat` |
| `community_group` | `chat`, `name`, `people` | Creates a group inside a community | `chat` |
| `community_link` | `chat`, `group`, `on` | Puts an existing group in a community, or takes it out |  |
| `community_join` | `chat`, `group` | Joins a group of a community |  |
| `community_end` | `chat` | Ends a community; its groups stay |  |
| `labels` |  | Lists and labels, with the chats of each | `labels`: `id`, `name`, `color`, `chats` |
| `label_set` | `name`, `id?`, `color?` | Creates or changes a label | `id` |
| `label_remove` | `id` | Erases a label |  |
| `label` | `chat`, `id`, `on` | Puts a label on a chat, or takes it off |  |
| `catalog` | `chat`, `after?` | Products of a shop | `products`: `id`, `name`, `description`, `link`, `price` (`value`, `currency`); `after` for the next page |

### Profile and privacy

| Operation | Fields | What it does | Answer |
| --- | --- | --- | --- |
| `profile` |  | Your name and numbers | `name`, `phone`, `chat` |
| `profile_set` | `name?`, `about?`, `picture?` | Changes your profile; an empty picture takes it out |  |
| `privacy` |  | Privacy settings | `privacy`: each setting and who sees it |
| `privacy_set` | `what`, `who` | Changes a privacy setting. what: last, online, profile, status, groupadd, readreceipts, calladd, messages. who: all, contacts, none, match_last_seen, known |  |

### Status and channels

| Operation | Fields | What it does | Answer |
| --- | --- | --- | --- |
| `statuses` |  | Status updates of your contacts in the last 24 hours | `messages`: list of Message, with `chat` |
| `status_send` | `text?`, `file?`, `caption?` | Posts a status update to your contacts | `id` |
| `status_delete` | `id` | Erases a status update of yours |  |
| `channels` |  | Channels you follow | `channels`: list of Channel |
| `channel_find` | `link` | Finds a channel by its link | Channel |
| `channel_follow` | `chat`, `on` | Follows or leaves a channel |  |
| `channel_messages` | `chat`, `limit?` | Messages of a channel | `messages`: list of Message, without `from` |

### Calls

| Operation | Fields | What it does | Answer |
| --- | --- | --- | --- |
| `calls` |  | Calls made, answered and missed | `calls`: list of Message, with `kind` made, answered or missed, and `seconds` |
| `call` | `chat?`, `people?`, `link?`, `video?`, `raw?` | Calls a person, a group, several people or a link | The same as `status` |
| `answer` | `video?`, `raw?` | Answers the call | The same as `status` |
| `hangup` |  | Ends or refuses the call |  |
| `microphone` | `on` | Turns the microphone on or off | The same as `status` |
| `video` | `on`, `raw?` | Turns video on, accepts the video of the other side, or goes back to voice. The picture goes by `/call/video`; with ffmpeg, the camera of the PC; with ffplay, a window | The same as `status` |
| `camera` | `on`, `device?` | Only with ffmpeg: shows the camera, or a dark picture. device: /dev/video0 | The same as `status` |
| `invite` | `chat` | Calls one more person into the call |  |
| `hand` | `on` | Raises your hand in a group call |  |
| `call_link` | `video?` | Creates a call link | `link` |

### Every field

| Field | Type | What it is |
| --- | --- | --- |
| `chat` | string | Id of a chat, as chats gives it, or a phone number with the country code |
| `id` | string | Id of a message, or of a label |
| `text` | string | The text |
| `limit` | integer | How many at most |
| `before` | string | Only messages older than this id |
| `since` | integer | The last number seen; 0 to begin |
| `image` | boolean | Also give the QR drawn, as svg |
| `phone` | string | Phone number with the country code, as in 14155550123 |
| `phones` | array | Phone numbers with the country code |
| `people` | array | Ids or phone numbers of people |
| `mentions` | array | Ids or phone numbers of who the text names with @ |
| `reply` | string | Id of the message being answered |
| `file` | string | Whole path of a file of this PC, or the name of one given to upload |
| `kind` | string | image, video, gif, audio, voice, sticker or document |
| `caption` | string | Text under the file |
| `view_once` | boolean | It can be opened only once |
| `latitude` | number | In degrees |
| `longitude` | number | In degrees |
| `name` | string | The name |
| `question` | string | The question |
| `options` | array | The options |
| `max` | integer | How many options may be chosen |
| `start` | integer | Time, in seconds since 1970 |
| `end` | integer | Time, in seconds since 1970 |
| `when` | integer | Time, in seconds since 1970 |
| `description` | string | The description |
| `place` | string | Name of the place |
| `link` | string | The link |
| `answer` | string | going, maybe or not_going |
| `emoji` | string | One emoji |
| `everyone` | boolean | For everyone, and not only for you |
| `to` | string | The chat it goes to |
| `on` | boolean | true to do it, false to undo it |
| `days` | integer | 1, 7 or 30 |
| `data` | string | Up to 5 MB, in Base64 |
| `append` | boolean | Put after what was already given |
| `state` | string | composing, recording or paused |
| `archived` | boolean | The archived ones |
| `seconds` | integer | How long |
| `picture` | string | A file, as in file; empty takes the picture out |
| `locked` | boolean | Only administrators change the group |
| `announce` | boolean | Only administrators write |
| `approval` | boolean | Administrators approve who joins |
| `everyone_adds` | boolean | Anyone may add people |
| `action` | string | add, remove, promote, demote, approve or reject |
| `reset` | boolean | Make a new link; the old one stops working |
| `group` | string | Id of the group |
| `color` | integer | Number of the color |
| `after` | string | The after of the last answer |
| `about` | string | Your about text |
| `what` | string | Which setting |
| `who` | string | Who sees it |
| `video` | boolean | With video |
| `device` | string | The camera, on Linux: /dev/video0 |
| `raw` | boolean | Without the devices of this PC: the sound goes by /call/sound, and the picture by /call/video |

<!-- end of operations -->

## Limits

- A scheduled message only shows in the chat when it is delivered.
- One call at a time.
- Up to 600 messages of each chat are kept here. `older` asks the phone for more.
