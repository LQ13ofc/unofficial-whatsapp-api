//! What can be asked. `help` answers with the table below, so that a screen or a site can be built from it.

use crate::{Answer, App, CALLS, Call, Problem, STATUS, bad, failed, is_group, lang, login, media, now, pack, raw, sound, unpack};
#[cfg(any(feature = "ffmpeg", feature = "ffplay"))]
use crate::video;
use base64::Engine;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use wacore::iq::privacy::{PrivacyCategory, PrivacyValue};
use wacore::types::group_call::CallLinkMedia;
use wacore::proto_helpers::{MessageBuilderExt, MessageExt};
use waproto::{proto, whatsapp as wa};
use whatsapp_rust::prelude::*;
use whatsapp_rust::voip::CallHandle;
use whatsapp_rust::{
    GroupCreateOptions, GroupDescription, GroupParticipantOptions, GroupSubject, Jid, MemberAddMode, MembershipApprovalMode, MessageId, MessageRef,
    PinDuration, PreviousDescription, RevokeType, wacore, waproto,
};

/// One of the things that can be asked.
pub struct Op {
    pub name: &'static str,
    /// `?` may be left out.
    pub fields: &'static str,
    pub portuguese: &'static str,
    pub english: &'static str,
    /// What the answer has besides `ok`.
    pub answers: &'static str,
}

const fn op(name: &'static str, fields: &'static str, portuguese: &'static str, english: &'static str, answers: &'static str) -> Op {
    Op { name, fields, portuguese, english, answers }
}

pub const OPS: &[Op] = &[
    op("help", "", "Esta lista e a versão",
        "This list and the version", "`version`, `ffmpeg` and `ffplay` (built with each), `ops` (`op`, `fields`, `does`, `answers`)"),
    op("status", "image?", "Estado da conexão, código do QR, não lidas e ligação em curso",
        "State of the connection, unread messages and the open call", "`status`, `unread`, `call`, and while logging in `code`, `expires`, `pair_code`, `pair_expires`, `entering`"),
    op("events", "", "Mantém a linha aberta e dá cada aviso na hora",
        "Keeps the line open and gives each event as it happens", "One event per line"),
    op("changes", "since", "Avisos depois de um número. `lost`: leia as listas de novo",
        "Events after a number, for who cannot keep a line open. With lost, read the lists again", "`last`, `lost`, `events`"),
    op("login", "phone?", "Começa a entrar, ou continua: dá o código QR e, com phone, o código de 8 letras para digitar no celular. Depois, peça status até vir online",
        "Starts logging in, or goes on with it: gives the QR code and, with phone, the 8-letter code to type on the phone. Then ask status until it says online", "The same as `status`, and `svg` (the QR drawn) and `page` (a login page for the browser, opened once)"),
    op("pair", "phone", "Código de 8 letras para entrar sem QR. O mesmo que login com phone",
        "The 8-letter code to log in without the QR. The same as login with phone", "`code`"),
    op("logout", "", "Desvincula e apaga tudo daqui",
        "Unlinks this device and erases everything kept here", "`unlinked`: false if WhatsApp did not confirm, and the device has to be removed on the phone"),
    op("chats", "archived?", "Conversas, da mais nova à mais antiga, as fixadas antes",
        "Chats, newest first, the pinned ones before", "`chats`: list of Chat"),
    op("messages", "chat, limit?, before?", "Mensagens de uma conversa",
        "Messages of a chat, oldest first", "`messages`: list of Message"),
    op("older", "chat", "Pede ao celular 50 mensagens mais antigas; elas chegam depois, com o aviso `chats`",
        "Asks the phone for 50 older messages; they arrive later, with the event chats", ""),
    op("search", "text, chat?", "Procura nas mensagens guardadas",
        "Looks in the messages kept here", "`messages`: list of Message, with `chat`"),
    op("starred", "", "Mensagens com estrela",
        "Starred messages", "`messages`: list of Message, with `chat`"),
    op("send", "chat, text, reply?, mentions?", "Texto",
        "Sends a text", "`id`"),
    op("send_file", "chat, file, kind?, caption?, reply?, view_once?", "Arquivo. kind: image, video, gif, audio, voice, sticker, document. Um vídeo que não é MP4 com H.264 é convertido com ffmpeg, e vai como document sem ele",
        "Sends a file. kind: image, video, gif, audio, voice, sticker, document; without it, goes by the name. A video that is not MP4 with H.264 is converted with ffmpeg, and goes as a document without it", "`id`"),
    op("send_location", "chat, latitude, longitude, name?", "Lugar",
        "Sends a place", "`id`"),
    op("send_contact", "chat, name, phone", "Contato",
        "Sends a contact", "`id`"),
    op("send_poll", "chat, question, options, max?", "Enquete",
        "Sends a poll. max: how many options each person may choose", "`id`"),
    op("vote", "chat, id, options", "Vota numa enquete; lista vazia retira o voto",
        "Votes in a poll; an empty list takes the vote back", ""),
    op("send_event", "chat, name, start, end?, description?, place?, link?", "Evento, com as horas em segundos",
        "Sends an event, with the times in seconds", "`id`"),
    op("event_reply", "chat, id, answer", "Responde a um evento. answer: going, maybe, not_going",
        "Answers an event. answer: going, maybe, not_going", ""),
    op("schedule", "chat, text, when", "Texto para uma hora marcada, em segundos",
        "Sends a text at a given time, in seconds", "`id`, `when`"),
    op("react", "chat, id, emoji", "Reage; emoji vazio retira",
        "Reacts to a message; an empty emoji takes it back", ""),
    op("edit", "chat, id, text", "Corrige um texto seu",
        "Corrects a text of yours", ""),
    op("delete", "chat, id, everyone?", "Apaga para você ou para todos",
        "Deletes a message for you, or for everyone", ""),
    op("forward", "chat, id, to", "Encaminha",
        "Forwards a message to another chat", "`id`"),
    op("star", "chat, id, on", "Estrela",
        "Stars a message", ""),
    op("pin_message", "chat, id, on, days?", "Fixa na conversa por 1, 7 ou 30 dias",
        "Pins a message in the chat for 1, 7 or 30 days", ""),
    op("download", "chat, id", "Baixa o arquivo de uma mensagem",
        "Brings the file of a message", "`file` (its name here), `path`"),
    op("upload", "name, data, append?", "Guarda um pedaço de arquivo, em Base64, para enviar depois",
        "Keeps a piece of a file, in Base64, to send later", "`file`, `size`"),
    op("files_clear", "", "Apaga os arquivos baixados e enviados",
        "Erases the files brought and uploaded", ""),
    op("read", "chat", "Marca como lida",
        "Marks a chat as read", ""),
    op("unread", "chat", "Marca como não lida",
        "Marks a chat as unread", ""),
    op("played", "chat, id", "Diz que o áudio foi ouvido",
        "Tells that a voice message was heard", ""),
    op("typing", "chat, state", "state: composing, recording, paused",
        "Shows that you are typing. state: composing, recording, paused", ""),
    op("archive", "chat, on", "Arquiva",
        "Archives a chat", ""),
    op("pin", "chat, on", "Fixa no alto da lista",
        "Pins a chat at the top of the list", ""),
    op("mute", "chat, seconds", "Silencia: segundos, -1 para sempre, 0 volta",
        "Mutes a chat for some seconds; -1 is always, 0 unmutes", ""),
    op("clear", "chat", "Apaga as mensagens da conversa",
        "Erases the messages of a chat", ""),
    op("remove_chat", "chat", "Apaga a conversa",
        "Erases a chat", ""),
    op("disappearing", "chat?, seconds", "Mensagens temporárias; sem chat, vale para conversas novas",
        "Disappearing messages; without chat, for new chats. seconds: 0, 86400, 604800, 7776000", ""),
    op("contacts", "", "Sua lista de contatos",
        "Your contacts", "`people`: `chat`, `name`"),
    op("check", "phones", "Diz quais números têm WhatsApp",
        "Tells which numbers are on WhatsApp", "`people`: `chat`, `exists`, `business`"),
    op("person", "chat", "Recado, foto e números de uma pessoa ou grupo",
        "About, picture and numbers of a person or group", "`chat`, `name`, `picture` (address), `about`, `business`, `phone`"),
    op("watch", "chat, on", "Avisa quando a pessoa fica online",
        "Tells with the event presence when the person is online", ""),
    op("available", "on", "Aparecer online",
        "Appear online", ""),
    op("save_contact", "chat, name", "Guarda um contato",
        "Saves a contact", ""),
    op("remove_contact", "chat", "Tira um contato",
        "Removes a contact", ""),
    op("block", "chat, on", "Bloqueia",
        "Blocks a person", ""),
    op("blocked", "", "Bloqueados",
        "Blocked people", "`people`: `chat`, `name`"),
    op("groups", "", "Grupos de que participa",
        "Groups you are in", "`groups`: `chat`, `name`, `people` (how many)"),
    op("group", "chat", "Dados e participantes de um grupo",
        "Details and people of a group", "`chat`, `name`, `description`, `created`, `people`: `chat`, `name`, `phone`, `admin`"),
    op("group_create", "name, people", "Cria um grupo",
        "Creates a group", "`chat`"),
    op("group_set", "chat, name?, description?, picture?, locked?, announce?, approval?, everyone_adds?", "Muda um grupo",
        "Changes a group; an empty picture or description takes it out", ""),
    op("group_people", "chat, action, people", "action: add, remove, promote, demote, approve, reject",
        "Changes the people of a group. action: add, remove, promote, demote, approve, reject", "`people`: `chat`, `error`"),
    op("group_requests", "chat", "Quem pediu para entrar",
        "Who asked to join", "`people`: `chat`, `name`, `when`"),
    op("group_link", "chat, reset?", "Link de convite",
        "Invite link; reset makes a new one", "`link`"),
    op("group_join", "link", "Entra por um link",
        "Joins by a link", ""),
    op("group_leave", "chat", "Sai",
        "Leaves a group", ""),
    op("communities", "", "Comunidades de que participa",
        "Communities you are in", "`communities`: `chat`, `name`"),
    op("community", "chat", "Grupos de uma comunidade",
        "Groups of a community", "`groups`: `chat`, `name`, `people`, `announcements`"),
    op("community_create", "name, description?", "Cria uma comunidade",
        "Creates a community", "`chat`"),
    op("community_group", "chat, name, people", "Cria um grupo dentro dela",
        "Creates a group inside a community", "`chat`"),
    op("community_link", "chat, group, on", "Põe ou tira um grupo que já existe",
        "Puts an existing group in a community, or takes it out", ""),
    op("community_join", "chat, group", "Entra num grupo dela",
        "Joins a group of a community", ""),
    op("community_end", "chat", "Desfaz a comunidade; os grupos ficam",
        "Ends a community; its groups stay", ""),
    op("labels", "", "Listas e etiquetas, com as conversas de cada uma",
        "Lists and labels, with the chats of each", "`labels`: `id`, `name`, `color`, `chats`"),
    op("label_set", "name, id?, color?", "Cria ou muda uma etiqueta",
        "Creates or changes a label", "`id`"),
    op("label_remove", "id", "Apaga uma etiqueta",
        "Erases a label", ""),
    op("label", "chat, id, on", "Põe ou tira a etiqueta de uma conversa",
        "Puts a label on a chat, or takes it off", ""),
    op("catalog", "chat, after?", "Produtos de uma loja",
        "Products of a shop", "`products`: `id`, `name`, `description`, `link`, `price` (`value`, `currency`); `after` for the next page"),
    op("profile", "", "Seu nome e números",
        "Your name and numbers", "`name`, `phone`, `chat`"),
    op("profile_set", "name?, about?, picture?", "Muda seu perfil; picture vazio tira a foto",
        "Changes your profile; an empty picture takes it out", ""),
    op("privacy", "", "Ajustes de privacidade",
        "Privacy settings", "`privacy`: each setting and who sees it"),
    op("privacy_set", "what, who", "what: last, online, profile, status, groupadd, readreceipts, calladd, messages. who: all, contacts, none, match_last_seen, known",
        "Changes a privacy setting. what: last, online, profile, status, groupadd, readreceipts, calladd, messages. who: all, contacts, none, match_last_seen, known", ""),
    op("statuses", "", "Status dos contatos nas últimas 24 horas",
        "Status updates of your contacts in the last 24 hours", "`messages`: list of Message, with `chat`"),
    op("status_send", "text?, file?, caption?", "Publica um status para os seus contatos",
        "Posts a status update to your contacts", "`id`"),
    op("status_delete", "id", "Apaga um status seu",
        "Erases a status update of yours", ""),
    op("channels", "", "Canais que segue",
        "Channels you follow", "`channels`: list of Channel"),
    op("channel_find", "link", "Acha um canal pelo link",
        "Finds a channel by its link", "Channel"),
    op("channel_follow", "chat, on", "Segue ou deixa um canal",
        "Follows or leaves a channel", ""),
    op("channel_messages", "chat, limit?", "Mensagens de um canal",
        "Messages of a channel", "`messages`: list of Message, without `from`"),
    op("calls", "", "Ligações feitas, recebidas e perdidas",
        "Calls made, answered and missed", "`calls`: list of Message, with `kind` made, answered or missed, and `seconds`"),
    op("call", "chat?, people?, link?, video?, raw?", "Liga para uma pessoa, um grupo, várias pessoas ou um link",
        "Calls a person, a group, several people or a link", "The same as `status`"),
    op("answer", "video?, raw?", "Atende",
        "Answers the call", "The same as `status`"),
    op("hangup", "", "Desliga ou recusa",
        "Ends or refuses the call", ""),
    op("microphone", "on", "Liga ou cala o microfone",
        "Turns the microphone on or off", "The same as `status`"),
    op("video", "on, raw?", "Passa a ligação para vídeo, aceita o vídeo do outro lado, ou volta para voz. A imagem passa por `/call/video`; com ffmpeg, a câmera do PC; com ffplay, uma janela",
        "Turns video on, accepts the video of the other side, or goes back to voice. The picture goes by `/call/video`; with ffmpeg, the camera of the PC; with ffplay, a window", "The same as `status`"),
    op("camera", "on, device?", "Só com ffmpeg: mostra a câmera ou uma imagem escura. device: /dev/video0",
        "Only with ffmpeg: shows the camera, or a dark picture. device: /dev/video0", "The same as `status`"),
    op("invite", "chat", "Chama mais alguém para a ligação",
        "Calls one more person into the call", ""),
    op("hand", "on", "Levanta a mão numa ligação em grupo",
        "Raises your hand in a group call", ""),
    op("call_link", "video?", "Cria um link de ligação",
        "Creates a call link", "`link`"),
];

/// Those that change nothing: not here, not on WhatsApp, and that nobody else sees.
const READS: &[&str] = &["help", "status", "events", "changes", "chats", "messages", "search", "starred", "contacts", "check", "person", "blocked", "groups", "group", "group_requests", "communities", "community", "labels", "catalog", "profile", "privacy", "statuses", "channels", "channel_find", "channel_messages", "calls", "download"];

pub fn reads(op: &str) -> bool {
    READS.contains(&op)
}

pub fn known(op: &str) -> bool {
    OPS.iter().any(|o| o.name == op)
}

/// Each field: its type and what it is.
pub const FIELDS: &[(&str, &str, &str)] = &[
    ("chat", "string", "Id of a chat, as chats gives it, or a phone number with the country code"),
    ("id", "string", "Id of a message, or of a label"),
    ("text", "string", "The text"),
    ("limit", "integer", "How many at most"),
    ("before", "string", "Only messages older than this id"),
    ("since", "integer", "The last number seen; 0 to begin"),
    ("image", "boolean", "Also give the QR drawn, as svg"),
    ("phone", "string", "Phone number with the country code, as in 14155550123"),
    ("phones", "array", "Phone numbers with the country code"),
    ("people", "array", "Ids or phone numbers of people"),
    ("mentions", "array", "Ids or phone numbers of who the text names with @"),
    ("reply", "string", "Id of the message being answered"),
    ("file", "string", "Whole path of a file of this PC, or the name of one given to upload"),
    ("kind", "string", "image, video, gif, audio, voice, sticker or document"),
    ("caption", "string", "Text under the file"),
    ("view_once", "boolean", "It can be opened only once"),
    ("latitude", "number", "In degrees"),
    ("longitude", "number", "In degrees"),
    ("name", "string", "The name"),
    ("question", "string", "The question"),
    ("options", "array", "The options"),
    ("max", "integer", "How many options may be chosen"),
    ("start", "integer", "Time, in seconds since 1970"),
    ("end", "integer", "Time, in seconds since 1970"),
    ("when", "integer", "Time, in seconds since 1970"),
    ("description", "string", "The description"),
    ("place", "string", "Name of the place"),
    ("link", "string", "The link"),
    ("answer", "string", "going, maybe or not_going"),
    ("emoji", "string", "One emoji"),
    ("everyone", "boolean", "For everyone, and not only for you"),
    ("to", "string", "The chat it goes to"),
    ("on", "boolean", "true to do it, false to undo it"),
    ("days", "integer", "1, 7 or 30"),
    ("data", "string", "Up to 5 MB, in Base64"),
    ("append", "boolean", "Put after what was already given"),
    ("state", "string", "composing, recording or paused"),
    ("archived", "boolean", "The archived ones"),
    ("seconds", "integer", "How long"),
    ("picture", "string", "A file, as in file; empty takes the picture out"),
    ("locked", "boolean", "Only administrators change the group"),
    ("announce", "boolean", "Only administrators write"),
    ("approval", "boolean", "Administrators approve who joins"),
    ("everyone_adds", "boolean", "Anyone may add people"),
    ("action", "string", "add, remove, promote, demote, approve or reject"),
    ("reset", "boolean", "Make a new link; the old one stops working"),
    ("group", "string", "Id of the group"),
    ("color", "integer", "Number of the color"),
    ("after", "string", "The after of the last answer"),
    ("about", "string", "Your about text"),
    ("what", "string", "Which setting"),
    ("who", "string", "Who sees it"),
    ("video", "boolean", "With video"),
    ("device", "string", "The camera, on Linux: /dev/video0"),
    ("raw", "boolean", "Without the devices of this PC: the sound goes by /call/sound, and the picture by /call/video"),
];

/// The fields of an operation as a JSON Schema.
pub fn schema(op: &Op) -> Value {
    let (mut fields, mut needed) = (serde_json::Map::new(), Vec::new());
    for field in op.fields.split(", ").filter(|f| !f.is_empty()) {
        let name = field.trim_end_matches('?');
        let (_, kind, about) = FIELDS.iter().find(|(n, ..)| *n == name).unwrap_or(&("", "string", ""));
        let mut one = json!({"type": kind, "description": about});
        if *kind == "array" {
            one["items"] = json!({"type": "string"});
        }
        fields.insert(name.into(), one);
        if name == field {
            needed.push(name);
        }
    }
    json!({"type": "object", "properties": fields, "required": needed})
}

/// The HTTP address described for other tools (OpenAPI 3.1).
pub fn openapi(url: &str) -> Value {
    let paths: serde_json::Map<_, _> = OPS.iter().filter(|o| o.name != "events").map(|o| {
        let answers = if o.answers.is_empty() { "`ok`".to_string() } else { format!("`ok`, and: {}", o.answers) };
        (format!("/v1/{}", o.name), json!({"post": {
            "operationId": o.name,
            "summary": o.english,
            "requestBody": {"required": true, "content": {"application/json": {"schema": schema(o)}}},
            "responses": {
                "200": {"description": answers, "content": {"application/json": {"schema": {"type": "object"}}}},
                "default": {"description": "It was not done", "content": {"application/json": {"schema": {"$ref": "#/components/schemas/Error"}}}},
            },
        }}))
    }).collect();
    json!({
        "openapi": "3.1.0",
        "info": {"title": env!("CARGO_PKG_NAME"), "version": env!("CARGO_PKG_VERSION"), "description": env!("CARGO_PKG_DESCRIPTION")},
        "servers": [{"url": url}],
        "security": [{"token": []}],
        "paths": paths,
        "components": {
            "securitySchemes": {"token": {"type": "http", "scheme": "bearer"}},
            "schemas": {"Error": {"type": "object", "properties": {"ok": {"const": false}, "error": {"type": "string"}, "message": {"type": "string"}}, "required": ["ok", "error", "message"]}},
        },
    })
}

/// A message as it is given out: with the name of who sent it, and without what only this program needs.
pub fn shown(store: &crate::store::Store, mut message: Value) -> Value {
    let name = store.name(message["from"].as_str().unwrap_or_default());
    if let Some(fields) = message.as_object_mut() {
        fields.remove("raw");
        fields.insert("name".into(), name.into());
    }
    message
}

/// The change that empties a message, and leaves its place.
pub fn deleted() -> Value {
    json!({"deleted": true, "text": "", "raw": null, "media": null, "reactions": null, "options": null, "votes": null, "answers": null})
}

pub fn secret(message: &Value) -> Option<Vec<u8>> {
    let raw = unpack(message)?;
    let secret = raw.message_context_info.as_option()?.message_secret.as_ref()?.to_vec();
    Some(secret)
}

pub fn creator(message: &Value, client: &Client) -> Option<Jid> {
    match message["creator"].as_str().or(message["from"].as_str()).filter(|_| message["mine"] != true || message["creator"].is_string()) {
        Some(from) => from.parse().ok(),
        None => client.lid().or(client.pn()).map(|j| j.to_non_ad()),
    }
}

/// A chat by its id or by a phone number with the country.
fn jid(text: &str) -> Result<Jid, Problem> {
    let text = text.trim();
    if text.contains('@') {
        return text.parse().map_err(|_| bad("Conversa inválida"));
    }
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    let phone = text.chars().all(|c| c.is_ascii_digit() || "+-() ".contains(c)) && (8..=15).contains(&digits.len());
    if !phone {
        return Err(bad("Conversa inválida: use o id, ou o número com o código do país"));
    }
    format!("{digits}@s.whatsapp.net").parse().map_err(|_| bad("Conversa inválida"))
}

/// The end of a link such as https://chat.whatsapp.com/CODE.
fn code(link: &str) -> &str {
    link.trim().trim_end_matches('/').rsplit('/').next().unwrap_or_default().split('?').next().unwrap_or_default()
}

struct Ask<'a>(&'a Value);

impl<'a> Ask<'a> {
    fn maybe(&self, key: &str) -> Option<&'a str> {
        self.0[key].as_str().filter(|t| !t.is_empty())
    }
    fn text(&self, key: &str) -> Result<&'a str, Problem> {
        self.maybe(key).ok_or_else(|| bad(&format!("Falta \"{key}\"")))
    }
    fn on(&self, key: &str) -> Result<bool, Problem> {
        self.0[key].as_bool().ok_or_else(|| bad(&format!("Falta \"{key}\": true ou false")))
    }
    fn flag(&self, key: &str) -> bool {
        self.0[key] == true
    }
    fn chat(&self) -> Result<(Jid, String), Problem> {
        let chat = jid(self.text("chat")?)?;
        let id = chat.to_string();
        Ok((chat, id))
    }
    fn texts(&self, key: &str) -> Result<Vec<String>, Problem> {
        serde_json::from_value(self.0[key].clone()).map_err(|_| bad(&format!("Falta \"{key}\": uma lista de textos")))
    }
    fn people(&self, key: &str) -> Result<Vec<Jid>, Problem> {
        let people: Result<Vec<_>, _> = self.texts(key)?.iter().map(|p| jid(p)).collect();
        people.and_then(|p| if p.is_empty() { Err(bad(&format!("\"{key}\" está vazio"))) } else { Ok(p) })
    }
}

/// A kept message, with what is needed to point at it.
struct Kept {
    chat: Jid,
    id: MessageId,
    sender: Option<Jid>,
    mine: bool,
    value: Value,
}

impl Kept {
    fn find(app: &App, ask: &Ask) -> Result<Self, Problem> {
        let (chat, name) = ask.chat()?;
        let id = ask.text("id")?;
        let value = app.state().store.message(&name, id).ok_or(("not_found", "Esta mensagem não está guardada".to_string()))?;
        let sender = value["from"].as_str().and_then(|s| s.parse().ok());
        Ok(Self { chat, id: MessageId::new(id).map_err(failed)?, sender, mine: value["mine"] == true, value })
    }
    fn target(&self) -> Result<MessageRef<'_>, Problem> {
        MessageRef::new(&self.chat, self.id.clone(), self.sender.as_ref(), self.mine).map_err(failed)
    }
    fn raw(&self) -> Result<wa::Message, Problem> {
        unpack(&self.value).ok_or(("not_found", "O conteúdo desta mensagem não está mais aqui".into()))
    }
}

/// What makes a message answer another, or name people.
fn context(app: &App, ask: &Ask, chat: &str) -> Result<Option<wa::ContextInfo>, Problem> {
    let mentions = if ask.0["mentions"].is_array() { ask.people("mentions")?.iter().map(Jid::to_string).collect() } else { Vec::new() };
    let Some(id) = ask.maybe("reply") else {
        return Ok((!mentions.is_empty()).then(|| proto!(wa::ContextInfo { mentioned_jid: mentions, ..Default::default() })));
    };
    let old = app.state().store.message(chat, id).ok_or(("not_found", "A mensagem respondida não está guardada".to_string()))?;
    let mut context = proto!(wa::ContextInfo {
        stanza_id: Some(id.to_string()),
        participant: old["from"].as_str().map(String::from),
        mentioned_jid: mentions,
        ..Default::default()
    });
    context.quoted_message = unpack(&old).map(|m| *m.prepare_for_quote()).into();
    Ok(Some(context))
}

fn me(client: &Client) -> String {
    client.lid().or(client.pn()).map(|j| j.to_non_ad().to_string()).unwrap_or_default()
}

impl App {
    /// Sends, and keeps what was sent as the phone would.
    async fn deliver(&self, client: &Client, to: Jid, message: wa::Message) -> Answer {
        let chat = to.to_string();
        let sent = client.send_message(to, message).await.map_err(failed)?;
        self.sent(client, &chat, &sent, now())
    }

    fn sent(&self, client: &Client, chat: &str, sent: &SendResult, when: i64) -> Answer {
        let mut kept = media::describe(&sent.message).unwrap_or_else(|| json!({"kind": "text", "text": ""}));
        kept["id"] = sent.message_id.as_str().into();
        kept["from"] = me(client).into();
        kept["mine"] = true.into();
        kept["when"] = when.into();
        kept["raw"] = pack(&sent.message).into();
        self.keep(chat, kept, false);
        Ok(json!({"id": sent.message_id.as_str()}))
    }
}

/// The state, without a code that went with its connection: another one is coming.
fn status(app: &App, image: bool) -> Value {
    let mut status = app.status();
    if status["status"] == "pair" && !app.client().is_some_and(|c| c.is_socket_connected()) {
        status["status"] = "offline".into();
        status["code"] = Value::Null;
    }
    if image {
        status["svg"] = status["code"].as_str().and_then(login::svg).into();
    }
    status
}

fn overview(all: Vec<Value>, key: &str) -> Value {
    json!({key: all})
}

type Started = Result<CallHandle, Problem>;

type Ends = (whatsapp_rust::async_channel::Receiver<Vec<u8>>, whatsapp_rust::async_channel::Sender<wacore::voip_control::VideoFrame>);

/// Where the picture of a call comes from and goes to. Each side is the camera or the window of the PC, when this
/// program has what opens it, or else `/call/video`.
#[cfg_attr(not(any(feature = "ffmpeg", feature = "ffplay")), allow(unused_variables))]
fn picture(app: &App, raw: bool) -> Ends {
    #[allow(unused_mut)]
    let (mut camera, mut screen) = (None, None);
    #[cfg(feature = "ffmpeg")]
    if !raw {
        let _ = app.camera.send(video::camera());
        camera = video::pictures(app.camera.subscribe()).inspect_err(|e| eprintln!("no ffmpeg, and the picture is taken by /call/video: {e}")).ok();
    }
    #[cfg(feature = "ffplay")]
    if !raw {
        screen = video::window().inspect_err(|e| eprintln!("no ffplay, and the picture is given by /call/video: {e}")).ok();
    }
    let mut state = app.state();
    if camera.is_some() {
        state.given.picture = None;
    }
    (camera.unwrap_or_else(|| raw::camera(&mut state.given)), screen.unwrap_or_else(|| raw::screen(&app.seen)))
}

/// Starts any of the kinds of call with its sound and, when asked, its picture.
macro_rules! start {
    ($app:expr, $call:expr, $ask:expr, $video:expr) => {{
        let (microphone, speaker) = if $ask.flag("raw") { raw::sound(&mut $app.state().given, &$app.heard) } else { sound::open().await? };
        let call = $call.audio(microphone, speaker);
        let started: Started = if $video {
            let (camera, screen) = picture($app, $ask.flag("raw"));
            call.video(camera, screen).start().await.map_err(failed)
        } else {
            call.start().await.map_err(failed)
        };
        started
    }};
}

async fn dial(app: &App, client: &Arc<Client>, ask: &Ask<'_>) -> Started {
    let (video, voip) = (ask.flag("video"), client.voip());
    let kind = if video { CallLinkMedia::Video } else { CallLinkMedia::Audio };
    if let Some(link) = ask.maybe("link") {
        start!(app, voip.call_link(link, kind), ask, video)
    } else if ask.0["people"].is_array() {
        let people = ask.people("people")?;
        start!(app, voip.group_call(&people), ask, video)
    } else {
        let (to, id) = ask.chat()?;
        if is_group(&id) {
            let group = client.groups().fetch_metadata(&to).await.map_err(failed)?;
            let own = [client.lid(), client.pn()].map(|j| j.map(|j| j.to_non_ad()));
            let people: Vec<Jid> = group.participants.iter().map(|p| p.jid.clone()).filter(|p| !own.contains(&Some(p.clone()))).collect();
            start!(app, voip.group_call(&people).group(to), ask, video)
        } else {
            start!(app, voip.call(&to), ask, video)
        }
    }
}

async fn answer_call(app: &App, client: &Arc<Client>, call: &wacore::types::call::IncomingCall, ask: &Ask<'_>) -> Started {
    let voip = client.voip();
    start!(app, voip.accept(call), ask, ask.flag("video"))
}

/// Who sees a status: only who is in the address book.
fn audience(app: &App) -> Result<Vec<Jid>, Problem> {
    let people: Vec<Jid> = app.state().store.contacts.iter().filter(|id| id.ends_with("@s.whatsapp.net")).filter_map(|id| id.parse().ok()).collect();
    if people.is_empty() { Err(("not_found", "Nenhum contato para ver o status".into())) } else { Ok(people) }
}

pub async fn answer(app: &Arc<App>, ask: &Value) -> Answer {
    let op = ask["op"].as_str().unwrap_or_default();
    if !known(op) {
        return Err(bad("Pedido desconhecido. {\"op\":\"help\"} lista todos"));
    }
    // These work before there is an account.
    match op {
        "help" => {
            let portuguese = lang::wants_portuguese(ask);
            let ops: Vec<_> = OPS.iter().map(|o| json!({"op": o.name, "fields": o.fields, "does": if portuguese { o.portuguese } else { o.english }, "answers": o.answers})).collect();
            return Ok(json!({"version": env!("CARGO_PKG_VERSION"), "ffmpeg": cfg!(feature = "ffmpeg"), "ffplay": cfg!(feature = "ffplay"), "ops": ops}));
        }
        "status" => return Ok(status(app, ask["image"] == true)),
        "login" => {
            login::begin(app, ask["phone"].as_str().filter(|p| !p.trim().is_empty())).await?;
            let mut now = status(app, true);
            now["page"] = app.page().into();
            return Ok(now);
        }
        "pair" => {
            let now = login::begin(app, Some(Ask(ask).text("phone")?)).await?;
            return if now["pair_code"].is_string() { Ok(json!({"code": now["pair_code"]})) } else { Err(("busy", "O WhatsApp já está conectado".into())) };
        }
        "changes" => return Ok(app.changes(ask["since"].as_u64().unwrap_or(0))),
        _ => {}
    }
    let Some(client) = &app.client() else {
        return Err(("offline", "Ninguém entrou nesta conta: use login".into()));
    };
    let mut ask = ask.clone();
    // The two ids of a person lead to the same chat.
    if let Some(chat) = ask["chat"].as_str().and_then(|c| jid(c).ok()) {
        ask["chat"] = app.known(client, &chat).await.into();
    }
    let ask = &Ask(&ask);
    let op = ask.0["op"].as_str().unwrap_or_default();
    let local = matches!(op, "chats" | "messages" | "contacts" | "search" | "starred" | "statuses" | "calls" | "upload" | "files_clear" | "logout");
    if !local && app.state().status != "online" {
        return Err(("offline", "O WhatsApp não está conectado".into()));
    }
    match op {
        "logout" => {
            app.set("logged_out", None);
            let report = client.logout().await;
            app.forget_after_reply();
            // Not confirmed: the phone still lists this device, and the person removes it there.
            Ok(json!({"unlinked": matches!(report.deregistration, DeregistrationOutcome::Confirmed)}))
        }

        // Reading what is kept here
        "chats" => {
            let archived = ask.flag("archived");
            let state = app.state();
            let mut all: Vec<_> = state.store.chats.iter().filter(|(id, c)| c.archived == archived && *id != STATUS && *id != CALLS).collect();
            all.sort_by_key(|(_, c)| (std::cmp::Reverse(c.pinned), std::cmp::Reverse(c.when)));
            let list = all.iter().map(|(id, c)| {
                let mut one = c.to_json();
                one["id"] = id.as_str().into();
                one["name"] = state.store.name(id).into();
                one["group"] = is_group(id).into();
                one
            });
            Ok(overview(list.collect(), "chats"))
        }
        "messages" => {
            let (_, id) = ask.chat()?;
            let state = app.state();
            let mut all = state.store.messages(&id, usize::MAX);
            if let Some(before) = ask.maybe("before") {
                all.truncate(all.iter().position(|m| m["id"] == before).unwrap_or(0));
            }
            let from = all.len().saturating_sub(ask.0["limit"].as_u64().unwrap_or(50) as usize);
            Ok(overview(all.split_off(from).into_iter().map(|m| shown(&state.store, m)).collect(), "messages"))
        }
        "older" => {
            let (to, id) = ask.chat()?;
            let oldest = app.state().store.messages(&id, usize::MAX).into_iter().next().ok_or(("not_found", "Esta conversa não tem mensagens guardadas".to_string()))?;
            let when = oldest["when"].as_i64().unwrap_or(0) * 1000;
            client.fetch_message_history(&to, oldest["id"].as_str().unwrap_or_default(), oldest["mine"] == true, when, 50).await.map_err(failed)?;
            Ok(json!({}))
        }
        "contacts" => {
            let state = app.state();
            let mut all: Vec<_> = state.store.contacts.iter().map(|id| (state.store.name(id), id)).collect();
            all.sort_by_key(|(name, _)| name.to_lowercase());
            Ok(overview(all.into_iter().map(|(name, id)| json!({"chat": id, "name": name})).collect(), "people"))
        }
        "search" | "starred" | "statuses" | "calls" => {
            let state = app.state();
            let wanted = if op == "search" { ask.text("text")?.to_lowercase() } else { String::new() };
            let chats: Vec<String> = match op {
                "statuses" => vec![STATUS.into()],
                "calls" => vec![CALLS.into()],
                _ if ask.maybe("chat").is_some() => vec![ask.chat()?.1],
                _ => state.store.chats.keys().filter(|id| *id != STATUS && *id != CALLS).cloned().collect(),
            };
            let day = now() - 24 * 3600;
            let mut found = Vec::new();
            for chat in &chats {
                for one in state.store.messages(chat, usize::MAX) {
                    let fits = match op {
                        "search" => one["text"].as_str().is_some_and(|t| t.to_lowercase().contains(&wanted)),
                        "starred" => one["starred"] == true,
                        "statuses" => one["when"].as_i64().unwrap_or(0) > day && one["deleted"] != true,
                        _ => true,
                    };
                    if fits {
                        let mut one = shown(&state.store, one);
                        one["chat"] = chat.as_str().into();
                        found.push(one);
                    }
                }
            }
            found.sort_by_key(|m| std::cmp::Reverse(m["when"].as_i64()));
            found.truncate(200);
            Ok(overview(found, if op == "calls" { "calls" } else { "messages" }))
        }

        // Files
        "upload" => {
            let name = media::plain(ask.text("name")?).ok_or_else(|| bad("Nome de arquivo inválido"))?;
            let bytes = base64::engine::general_purpose::STANDARD.decode(ask.text("data")?).map_err(|_| bad("\"data\" não é Base64"))?;
            std::fs::create_dir_all(app.files()).map_err(failed)?;
            let path = app.files().join(name);
            let had = if ask.flag("append") { std::fs::metadata(&path).map_or(0, |m| m.len()) } else { 0 };
            if had + bytes.len() as u64 > 100 << 20 {
                return Err(bad("O arquivo passa de 100 MB"));
            }
            let mut file = std::fs::OpenOptions::new().create(true).write(true).append(ask.flag("append")).truncate(!ask.flag("append")).open(path).map_err(failed)?;
            std::io::Write::write_all(&mut file, &bytes).map_err(failed)?;
            Ok(json!({"file": name, "size": had + bytes.len() as u64}))
        }
        "files_clear" => {
            match std::fs::remove_dir_all(app.files()) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(failed(e)),
                _ => Ok(json!({})),
            }
        }
        "download" => {
            let kept = Kept::find(app, ask)?;
            media::download(client, &app.files(), &kept.target()?, kept.raw()?).await
        }

        // Sending
        "send" => {
            let (to, id) = ask.chat()?;
            let text = ask.text("text")?;
            let message = match context(app, ask, &id)? {
                Some(context) => wa::Message::text_with_context(text, context),
                None => wa::Message::text(text),
            };
            app.deliver(client, to, message).await
        }
        "send_file" => {
            let (to, id) = ask.chat()?;
            let path = media::find(&app.files(), ask.text("file")?)?;
            let mut message = media::build(client, &path, ask.maybe("kind").unwrap_or_default(), ask.maybe("caption").unwrap_or_default(), ask.flag("view_once")).await?;
            if let Some(context) = context(app, ask, &id)? {
                message.set_context_info(context);
            }
            app.deliver(client, to, message).await
        }
        "send_location" => {
            let (Some(latitude), Some(longitude)) = (ask.0["latitude"].as_f64(), ask.0["longitude"].as_f64()) else {
                return Err(bad("Faltam \"latitude\" e \"longitude\""));
            };
            let mut message = wa::Message::default();
            message.location_message = Some(proto!(wa::message::LocationMessage {
                degrees_latitude: Some(latitude),
                degrees_longitude: Some(longitude),
                name: ask.maybe("name").map(String::from),
                ..Default::default()
            })).into();
            app.deliver(client, ask.chat()?.0, message).await
        }
        "send_contact" => {
            // A line break in the name would add fields of its own to the card.
            let name: String = ask.text("name")?.chars().filter(|c| !c.is_control()).collect();
            let phone = jid(ask.text("phone")?)?.to_string();
            let digits = phone.split('@').next().unwrap_or_default();
            let mut message = wa::Message::default();
            message.contact_message = Some(proto!(wa::message::ContactMessage {
                display_name: Some(name.clone()),
                vcard: Some(format!("BEGIN:VCARD\nVERSION:3.0\nFN:{name}\nTEL;type=CELL;waid={digits}:+{digits}\nEND:VCARD")),
                ..Default::default()
            })).into();
            app.deliver(client, ask.chat()?.0, message).await
        }
        "send_poll" => {
            let (to, id) = ask.chat()?;
            let options = ask.texts("options")?;
            let made = client.polls().create(to, ask.text("question")?, &options, ask.0["max"].as_u64().unwrap_or(1) as u32).await.map_err(failed)?;
            let reply = app.sent(client, &id, made.send_result(), now())?;
            app.change(&id, made.send_result().message_id.as_str(), json!({"creator": made.creator().to_string()}));
            Ok(reply)
        }
        "vote" => {
            let kept = Kept::find(app, ask)?;
            let options = ask.texts("options")?;
            let (Some(secret), Some(creator)) = (secret(&kept.value), creator(&kept.value, client)) else {
                return Err(("not_found", "Esta enquete não pode mais ser votada daqui".into()));
            };
            client.polls().vote_raw(kept.chat.clone(), kept.id.as_str(), &creator, &secret, &options).await.map_err(failed)?;
            app.change(&kept.chat.to_string(), kept.id.as_str(), json!({"votes": {"me": options}}));
            Ok(json!({}))
        }
        "send_event" => {
            let (to, id) = ask.chat()?;
            let place = ask.maybe("place").map(|name| proto!(wa::message::LocationMessage { name: Some(name.to_string()), ..Default::default() }));
            let params = whatsapp_rust::EventCreationParams::builder()
                .name(ask.text("name")?.to_string())
                .maybe_description(ask.maybe("description").map(String::from))
                .start_time(ask.0["start"].as_i64().ok_or_else(|| bad("Falta \"start\": a hora, em segundos"))?)
                .maybe_end_time(ask.0["end"].as_i64())
                .maybe_join_link(ask.maybe("link").map(String::from))
                .maybe_location(place)
                .build();
            let made = client.events().create(to, params).await.map_err(failed)?;
            let reply = app.sent(client, &id, made.send_result(), now())?;
            app.change(&id, made.send_result().message_id.as_str(), json!({"creator": made.creator().to_string()}));
            Ok(reply)
        }
        "event_reply" => {
            use wa::message::event_response_message::EventResponseType;
            let kept = Kept::find(app, ask)?;
            let word = ask.text("answer")?;
            let answer = match word {
                "going" => EventResponseType::GOING,
                "maybe" => EventResponseType::MAYBE,
                "not_going" => EventResponseType::NOT_GOING,
                _ => return Err(bad("answer: going, maybe ou not_going")),
            };
            let (Some(secret), Some(creator)) = (secret(&kept.value), creator(&kept.value, client)) else {
                return Err(("not_found", "Este evento não pode mais ser respondido daqui".into()));
            };
            client.events().respond_raw(kept.chat.clone(), kept.id.as_str(), &creator, &secret, answer, None).await.map_err(failed)?;
            app.change(&kept.chat.to_string(), kept.id.as_str(), json!({"answers": {"me": word}}));
            Ok(json!({}))
        }
        "schedule" => {
            let (to, id) = ask.chat()?;
            let when = ask.0["when"].as_u64().filter(|w| *w as i64 > now()).ok_or_else(|| bad("Falta \"when\": uma hora futura, em segundos"))?;
            let mut prepared = client.scheduled().prepare(to, wa::Message::text(ask.text("text")?), when).map_err(failed)?;
            let sent = prepared.publish().await.map_err(failed)?;
            app.tell(json!({"event": "scheduled", "chat": id, "when": when}));
            Ok(json!({"id": sent.send.message_id.as_str(), "when": when}))
        }
        "react" => {
            let kept = Kept::find(app, ask)?;
            let emoji = ask.maybe("emoji");
            client.send_reaction(&kept.target()?, emoji.unwrap_or_default()).await.map_err(failed)?;
            app.change(&kept.chat.to_string(), kept.id.as_str(), json!({"reactions": {"me": emoji}}));
            Ok(json!({}))
        }
        "edit" => {
            let kept = Kept::find(app, ask)?;
            if kept.value["kind"] != "text" || !kept.mine {
                return Err(bad("Só se corrige um texto seu"));
            }
            let text = ask.text("text")?;
            let new = wa::Message::text(text);
            let raw = pack(&new);
            client.edit_message(EditRequest::new(kept.target()?, new)).await.map_err(failed)?;
            app.change(&kept.chat.to_string(), kept.id.as_str(), json!({"text": text, "edited": true, "raw": raw}));
            Ok(json!({}))
        }
        "delete" => {
            let kept = Kept::find(app, ask)?;
            if !ask.flag("everyone") {
                client.chat_actions().delete_message_for_me(&kept.target()?, true, kept.value["when"].as_i64()).await.map_err(failed)?;
            } else if kept.mine {
                client.revoke_message(&kept.target()?).await.map_err(failed)?;
            } else {
                // Only an administrator of the group can: the server refuses the others.
                let original_sender = kept.sender.clone().ok_or_else(|| bad("Não se sabe quem mandou"))?;
                client.revoke_message_raw(kept.chat.clone(), kept.id.as_str(), RevokeType::Admin { original_sender }).await.map_err(failed)?;
            }
            app.change(&kept.chat.to_string(), kept.id.as_str(), deleted());
            Ok(json!({}))
        }
        "forward" => {
            let kept = Kept::find(app, ask)?;
            let to = jid(ask.text("to")?)?;
            app.deliver(client, to, kept.raw()?.prepare_for_forward()).await
        }
        "star" => {
            let (kept, on) = (Kept::find(app, ask)?, ask.on("on")?);
            let actions = client.chat_actions();
            if on { actions.star_message(&kept.target()?).await } else { actions.unstar_message(&kept.target()?).await }.map_err(failed)?;
            app.change(&kept.chat.to_string(), kept.id.as_str(), json!({"starred": on}));
            Ok(json!({}))
        }
        "pin_message" => {
            let (kept, on) = (Kept::find(app, ask)?, ask.on("on")?);
            let days = match ask.0["days"].as_u64() {
                Some(1) => PinDuration::Hours24,
                Some(30) => PinDuration::Days30,
                _ => PinDuration::Days7,
            };
            if on { client.pin_message(&kept.target()?, days).await } else { client.unpin_message(&kept.target()?).await }.map_err(failed)?;
            app.change(&kept.chat.to_string(), kept.id.as_str(), json!({"pinned": on}));
            Ok(json!({}))
        }

        // Chats
        "read" => {
            let (to, id) = ask.chat()?;
            let unread = app.state().store.chats.get(&id).map_or(0, |c| c.unread) as usize;
            let waiting: Vec<_> = app.state().store.messages(&id, usize::MAX).into_iter().filter(|m| m["mine"] == false).collect();
            for one in &waiting[waiting.len().saturating_sub(unread)..] {
                let sender = one["from"].as_str().and_then(|s| s.parse::<Jid>().ok());
                // To the id it came from: a person may have written with the other one.
                let (to, sender) = if is_group(&id) { (&to, sender.as_ref()) } else { (sender.as_ref().unwrap_or(&to), None) };
                client.mark_as_read(to, sender, &[one["id"].as_str().unwrap_or_default()]).await.map_err(failed)?;
            }
            app.chat(&id, |c| c.unread = 0);
            Ok(json!({}))
        }
        "unread" => {
            let (to, id) = ask.chat()?;
            client.chat_actions().mark_chat_as_read(&to, false, None).await.map_err(failed)?;
            app.chat(&id, |c| c.unread = c.unread.max(1));
            Ok(json!({}))
        }
        "played" => {
            let kept = Kept::find(app, ask)?;
            let to = kept.sender.as_ref().filter(|_| !is_group(&kept.chat.to_string())).unwrap_or(&kept.chat);
            client.mark_as_played(to, kept.sender.as_ref().filter(|_| is_group(&kept.chat.to_string())), &[kept.id.as_str()]).await.map_err(failed)?;
            Ok(json!({}))
        }
        "typing" => {
            let to = ask.chat()?.0;
            match ask.text("state")? {
                "composing" => client.chatstate().send_composing(&to).await,
                "recording" => client.chatstate().send_recording(&to).await,
                "paused" => client.chatstate().send_paused(&to).await,
                _ => return Err(bad("state: composing, recording ou paused")),
            }.map_err(failed)?;
            Ok(json!({}))
        }
        "archive" => {
            let ((to, id), on) = (ask.chat()?, ask.on("on")?);
            let actions = client.chat_actions();
            if on { actions.archive_chat(&to, None).await } else { actions.unarchive_chat(&to, None).await }.map_err(failed)?;
            app.chat(&id, |c| c.archived = on);
            Ok(json!({}))
        }
        "pin" => {
            let ((to, id), on) = (ask.chat()?, ask.on("on")?);
            let actions = client.chat_actions();
            if on { actions.pin_chat(&to).await } else { actions.unpin_chat(&to).await }.map_err(failed)?;
            app.chat(&id, |c| c.pinned = on);
            Ok(json!({}))
        }
        "mute" => {
            let (to, id) = ask.chat()?;
            let seconds = ask.0["seconds"].as_i64().ok_or_else(|| bad("Falta \"seconds\""))?;
            let actions = client.chat_actions();
            let until = if seconds > 0 { now() + seconds.min(10 * 365 * 86400) } else { seconds.max(-1) };
            match until {
                0 => actions.unmute_chat(&to).await,
                -1 => actions.mute_chat(&to).await,
                _ => actions.mute_chat_until(&to, until * 1000).await,
            }.map_err(failed)?;
            app.chat(&id, |c| c.muted = until);
            Ok(json!({}))
        }
        "clear" | "remove_chat" => {
            let (to, id) = ask.chat()?;
            let actions = client.chat_actions();
            if op == "clear" { actions.clear_chat_with_options(&to, Default::default(), None).await } else { actions.delete_chat(&to, true, None).await }.map_err(failed)?;
            app.emptied(&id, op == "remove_chat");
            Ok(json!({}))
        }
        "disappearing" => {
            let seconds = ask.0["seconds"].as_u64().filter(|s| [0, 86400, 604800, 7776000].contains(s)).ok_or_else(|| bad("seconds: 0, 86400, 604800 ou 7776000"))? as u32;
            if ask.maybe("chat").is_none() {
                client.set_default_disappearing_mode(seconds).await.map_err(failed)?;
                return Ok(json!({}));
            }
            let (to, id) = ask.chat()?;
            if is_group(&id) {
                client.groups().set_ephemeral(to, seconds).await.map_err(failed)?;
            } else {
                let mut message = wa::Message::default();
                message.protocol_message = Some(proto!(wa::message::ProtocolMessage {
                    r#type: Some(wa::message::protocol_message::Type::EPHEMERAL_SETTING),
                    ephemeral_expiration: Some(seconds),
                    ..Default::default()
                })).into();
                client.send_message(to, message).await.map_err(failed)?;
            }
            Ok(json!({}))
        }

        // People
        "check" => {
            let phones = ask.people("phones")?;
            let found = client.contacts().is_on_whatsapp(&phones).await.map_err(failed)?;
            Ok(overview(found.iter().map(|p| json!({"chat": p.jid.to_string(), "exists": p.is_registered, "business": p.is_business})).collect(), "people"))
        }
        "person" => {
            use whatsapp_rust::{ProfilePictureLookup, ProfilePictureRequest, ProfilePictureTarget, ProfilePictureType};
            let (to, id) = ask.chat()?;
            let target = if is_group(&id) { ProfilePictureTarget::Group(&to) } else { ProfilePictureTarget::Contact(&to) };
            let picture = match client.pictures().lookup(ProfilePictureRequest::new(target, ProfilePictureType::Full)).await {
                Ok(ProfilePictureLookup::Found(picture)) => json!(picture.url),
                _ => Value::Null,
            };
            let about = if is_group(&id) { None } else { client.contacts().get_user_info(std::slice::from_ref(&to)).await.map_err(failed)?.into_values().next() };
            let name = app.state().store.name(&id);
            Ok(json!({"chat": id, "name": name, "picture": picture, "about": about.as_ref().and_then(|a| a.status.clone()), "business": about.as_ref().is_some_and(|a| a.is_business), "phone": about.and_then(|a| a.pn_jid).map(|p| p.to_string())}))
        }
        "watch" => {
            let (to, on) = (ask.chat()?.0, ask.on("on")?);
            if on { client.presence().subscribe(to).await } else { client.presence().unsubscribe(&to).await }.map_err(failed)?;
            Ok(json!({}))
        }
        "available" => {
            if ask.on("on")? { client.presence().set_available().await } else { client.presence().set_unavailable().await }.map_err(failed)?;
            Ok(json!({}))
        }
        "save_contact" => {
            let ((to, id), name) = (ask.chat()?, ask.text("name")?);
            client.chat_actions().save_contact(&to, Some(name.into()), None, true).await.map_err(failed)?;
            {
                let mut state = app.state();
                state.store.contacts.insert(id.clone());
                state.store.names.insert(id, name.into());
            }
            app.save();
            Ok(json!({}))
        }
        "remove_contact" => {
            let (to, id) = ask.chat()?;
            client.chat_actions().remove_contact(&to).await.map_err(failed)?;
            {
                let mut state = app.state();
                state.store.contacts.remove(&id);
                state.store.names.remove(&id);
            }
            app.save();
            Ok(json!({}))
        }
        "block" => {
            let to = ask.chat()?.0;
            if ask.on("on")? { client.blocking().block(&to).await } else { client.blocking().unblock(&to).await }.map_err(failed)?;
            Ok(json!({}))
        }
        "blocked" => {
            let all = client.blocking().get_blocklist().await.map_err(failed)?;
            let state = app.state();
            Ok(overview(all.iter().map(|b| json!({"chat": b.jid.to_string(), "name": state.store.name(&b.jid.to_string())})).collect(), "people"))
        }

        // Groups
        "groups" => {
            let all = client.groups().list_participating().await.map_err(failed)?;
            Ok(overview(all.iter().map(|g| json!({"chat": g.id.to_string(), "name": g.subject, "people": g.participant_count})).collect(), "groups"))
        }
        "group" => {
            let (to, id) = ask.chat()?;
            let group = client.groups().fetch_metadata(&to).await.map_err(failed)?;
            let state = app.state();
            let people: Vec<_> = group.participants.iter().map(|p| {
                let who = p.jid.to_string();
                json!({"chat": who, "name": state.store.name(&who), "phone": p.phone_number.as_ref().map(|n| n.to_string()), "admin": p.is_admin()})
            }).collect();
            Ok(json!({"chat": id, "name": group.subject, "description": group.description, "created": group.creation_time, "people": people}))
        }
        "group_create" => {
            let people = ask.people("people")?.into_iter().map(GroupParticipantOptions::new).collect();
            let made = client.groups().create_group(GroupCreateOptions::builder().subject(ask.text("name")?).participants(people).build()).await.map_err(failed)?;
            let id = made.metadata.id.to_string();
            app.state().store.names.insert(id.clone(), ask.text("name")?.into());
            app.save();
            Ok(json!({"chat": id}))
        }
        "group_set" => {
            let (to, id) = ask.chat()?;
            let groups = client.groups();
            if let Some(name) = ask.maybe("name") {
                groups.set_subject(to.clone(), GroupSubject::new(name).map_err(failed)?).await.map_err(failed)?;
                app.state().store.names.insert(id, name.into());
                app.save();
            }
            if let Some(text) = ask.0["description"].as_str() {
                let new = if text.is_empty() { None } else { Some(GroupDescription::new(text).map_err(failed)?) };
                groups.set_description(to.clone(), new, PreviousDescription::Resolve).await.map_err(failed)?;
            }
            if let Some(picture) = ask.0["picture"].as_str() {
                if picture.is_empty() {
                    groups.remove_profile_picture(to.clone()).await.map_err(failed)?;
                } else {
                    let image = media::portrait(&media::find(&app.files(), picture)?).await?;
                    groups.set_profile_picture(to.clone(), image).await.map_err(failed)?;
                }
            }
            if let Some(on) = ask.0["locked"].as_bool() {
                groups.set_locked(to.clone(), on).await.map_err(failed)?;
            }
            if let Some(on) = ask.0["announce"].as_bool() {
                groups.set_announce(to.clone(), on).await.map_err(failed)?;
            }
            if let Some(on) = ask.0["approval"].as_bool() {
                groups.set_membership_approval(to.clone(), if on { MembershipApprovalMode::On } else { MembershipApprovalMode::Off }).await.map_err(failed)?;
            }
            if let Some(on) = ask.0["everyone_adds"].as_bool() {
                groups.set_member_add_mode(to, if on { MemberAddMode::AllMemberAdd } else { MemberAddMode::AdminAdd }).await.map_err(failed)?;
            }
            Ok(json!({}))
        }
        "group_people" => {
            let (to, people, groups) = (ask.chat()?.0, ask.people("people")?, client.groups());
            let result = match ask.text("action")? {
                "add" => groups.add_participants(to, &people).await,
                "remove" => groups.remove_participants(to, &people).await,
                "promote" => groups.promote_participants(to, &people).await,
                "demote" => groups.demote_participants(to, &people).await,
                "approve" => groups.approve_membership_requests(to, &people).await,
                "reject" => groups.reject_membership_requests(to, &people).await,
                _ => return Err(bad("action: add, remove, promote, demote, approve ou reject")),
            }.map_err(failed)?;
            Ok(overview(result.iter().map(|p| json!({"chat": p.jid.to_string(), "error": p.error})).collect(), "people"))
        }
        "group_requests" => {
            let all = client.groups().get_membership_requests(ask.chat()?.0).await.map_err(failed)?;
            let state = app.state();
            Ok(overview(all.iter().map(|p| json!({"chat": p.jid.to_string(), "name": state.store.name(&p.jid.to_string()), "when": p.request_time})).collect(), "people"))
        }
        "group_link" => Ok(json!({"link": client.groups().get_invite_link(ask.chat()?.0, ask.flag("reset")).await.map_err(failed)?})),
        "group_join" => {
            client.groups().join_with_invite_code(code(ask.text("link")?)).await.map_err(failed)?;
            Ok(json!({}))
        }
        "group_leave" => {
            client.groups().leave(ask.chat()?.0).await.map_err(failed)?;
            Ok(json!({}))
        }

        // Communities, labels and shops
        "communities" => {
            let all = client.community().list_participating().await.map_err(failed)?;
            Ok(overview(all.iter().map(|g| json!({"chat": g.id.to_string(), "name": g.subject})).collect(), "communities"))
        }
        "community" => {
            let all = client.community().get_subgroups(&ask.chat()?.0).await.map_err(failed)?;
            Ok(overview(all.iter().map(|g| json!({"chat": g.id.to_string(), "name": g.subject, "people": g.participant_count, "announcements": g.is_default_sub_group})).collect(), "groups"))
        }
        "community_create" => {
            let mut options = whatsapp_rust::CreateCommunityOptions::new(ask.text("name")?).map_err(failed)?;
            options.description = ask.maybe("description").map(GroupDescription::new).transpose().map_err(failed)?;
            let made = client.community().create(options).await.map_err(failed)?;
            Ok(json!({"chat": made.metadata.id.to_string()}))
        }
        "community_group" => {
            let made = client.community().create_subgroup(ask.text("name")?, &ask.people("people")?, ask.chat()?.0).await.map_err(failed)?;
            Ok(json!({"chat": made.metadata.id.to_string()}))
        }
        "community_link" => {
            let (to, group) = (ask.chat()?.0, [jid(ask.text("group")?)?]);
            if ask.on("on")? {
                client.community().link_subgroups(to, &group).await.map_err(failed)?;
            } else {
                client.community().unlink_subgroups(to, &group, false).await.map_err(failed)?;
            }
            Ok(json!({}))
        }
        "community_join" => {
            client.community().join_subgroup(ask.chat()?.0, jid(ask.text("group")?)?).await.map_err(failed)?;
            Ok(json!({}))
        }
        "community_end" => {
            client.community().deactivate(ask.chat()?.0).await.map_err(failed)?;
            Ok(json!({}))
        }
        "labels" => {
            client.labels().guard().map_err(failed)?.rebuild_if_uninitialized().await.map_err(failed)?;
            let view = client.labels().view().await.map_err(failed)?;
            let list = view.labels.iter().map(|l| {
                let chats: Vec<_> = view.memberships.iter().filter(|m| m.label_id == l.id).map(|m| m.chat_jid.to_string()).collect();
                json!({"id": l.id, "name": l.name, "color": l.color, "chats": chats})
            });
            Ok(overview(list.collect(), "labels"))
        }
        "label_set" => {
            let id = match ask.maybe("id") {
                Some(id) => id.to_string(),
                None => {
                    client.labels().guard().map_err(failed)?.rebuild_if_uninitialized().await.map_err(failed)?;
                    let view = client.labels().view_all().await.map_err(failed)?;
                    (view.labels.iter().filter_map(|l| l.id.parse::<u32>().ok()).max().unwrap_or(0) + 1).to_string()
                }
            };
            let _ = client.labels().create_label(&id, ask.text("name")?, ask.0["color"].as_i64().unwrap_or(0) as i32).await.map_err(failed)?;
            Ok(json!({"id": id}))
        }
        "label_remove" => {
            let _ = client.labels().delete_label(ask.text("id")?).await.map_err(failed)?;
            Ok(json!({}))
        }
        "label" => {
            let (to, id) = (ask.chat()?.0, ask.text("id")?);
            let _ = if ask.on("on")? { client.labels().add_chat_label(id, &to).await } else { client.labels().remove_chat_label(id, &to).await }.map_err(failed)?;
            Ok(json!({}))
        }
        "catalog" => {
            let mut options = whatsapp_rust::CatalogOptions::default().with_limit(20);
            options.after = ask.maybe("after").map(String::from);
            let shop = client.business().get_catalog(&ask.chat()?.0, &options).await.map_err(failed)?;
            let products: Vec<_> = shop.products.iter().map(|p| {
                let price = p.price.as_ref().map(|p| json!({"value": p.amount_1000 as f64 / 1000.0, "currency": p.currency}));
                json!({"id": p.id, "name": p.name, "description": p.description, "link": p.url, "price": price})
            }).collect();
            Ok(json!({"products": products, "after": shop.after_cursor}))
        }

        // The person
        "profile" => Ok(json!({"name": client.push_name(), "phone": client.pn().map(|j| j.to_non_ad().to_string()), "chat": me(client)})),
        "profile_set" => {
            let profile = client.profile();
            if let Some(name) = ask.maybe("name") {
                let _ = profile.set_push_name(name).await.map_err(failed)?;
            }
            if let Some(about) = ask.0["about"].as_str() {
                profile.set_status_text(about).await.map_err(failed)?;
            }
            if let Some(picture) = ask.0["picture"].as_str() {
                if picture.is_empty() {
                    profile.remove_profile_picture().await.map_err(failed)?;
                } else {
                    profile.set_profile_picture(media::portrait(&media::find(&app.files(), picture)?).await?).await.map_err(failed)?;
                }
            }
            Ok(json!({}))
        }
        "privacy" => {
            let all = client.fetch_privacy_settings().await.map_err(failed)?;
            let list: serde_json::Map<_, _> = all.settings.iter().map(|s| (s.category.as_str().to_string(), json!(s.value.as_str()))).collect();
            Ok(json!({"privacy": list}))
        }
        "privacy_set" => {
            // An unknown word would reach the server as it is.
            let what = PrivacyCategory::from(ask.text("what")?);
            let who = PrivacyValue::from(ask.text("who")?);
            if matches!(what, PrivacyCategory::Other(_)) || matches!(who, PrivacyValue::Other(_)) {
                return Err(bad("Ajuste de privacidade desconhecido"));
            }
            client.set_privacy_setting(what, who).await.map_err(failed)?;
            Ok(json!({}))
        }

        // Status
        "status_send" => {
            let people = audience(app)?;
            let message = match ask.maybe("file") {
                Some(file) => media::build(client, &media::find(&app.files(), file)?, "", ask.maybe("caption").unwrap_or_default(), false).await?,
                None => {
                    let mut message = wa::Message::default();
                    message.extended_text_message = Some(proto!(wa::message::ExtendedTextMessage {
                        text: Some(ask.text("text")?.to_string()),
                        background_argb: Some(0xff1f_6feb),
                        ..Default::default()
                    })).into();
                    message
                }
            };
            let sent = client.status().send_raw(message, &people, Default::default()).await.map_err(failed)?;
            app.sent(client, STATUS, &sent, now())
        }
        "status_delete" => {
            let people = audience(app)?;
            let id = ask.text("id")?;
            client.status().revoke(MessageId::new(id).map_err(failed)?, &people, Default::default()).await.map_err(failed)?;
            app.change(STATUS, id, deleted());
            Ok(json!({}))
        }

        // Channels
        "channels" => {
            let all = client.newsletter().list_subscribed().await.map_err(failed)?;
            Ok(overview(all.iter().map(channel).collect(), "channels"))
        }
        "channel_find" => Ok(channel(&client.newsletter().get_metadata_by_invite(code(ask.text("link")?)).await.map_err(failed)?)),
        "channel_follow" => {
            let to = ask.chat()?.0;
            if ask.on("on")? {
                client.newsletter().join(&to).await.map_err(failed)?;
            } else {
                client.newsletter().leave(&to).await.map_err(failed)?;
            }
            Ok(json!({}))
        }
        "channel_messages" => {
            let all = client.newsletter().get_messages(ask.chat()?.0, ask.0["limit"].as_u64().unwrap_or(20).min(100) as u32, None).await.map_err(failed)?;
            let list = all.iter().filter_map(|m| {
                let mut one = media::describe(m.message.as_ref()?)?;
                one["id"] = m.server_id.into();
                one["when"] = m.timestamp.into();
                Some(one)
            });
            Ok(overview(list.collect(), "messages"))
        }

        // Calls
        "call" => {
            let who = ask.maybe("chat").map(|c| jid(c).map(|j| j.to_string())).transpose()?.or_else(|| ask.maybe("link").map(String::from)).unwrap_or_else(|| "group".into());
            {
                let mut state = app.state();
                if state.call.is_some() {
                    return Err(("busy", "Já há uma ligação".into()));
                }
                state.call = Some((who.clone(), Call::Starting));
            }
            match dial(app, client, ask).await {
                Ok(handle) => app.talk(who, handle, true),
                Err(e) => {
                    app.set_call(None);
                    return Err(e);
                }
            }
            Ok(app.status())
        }
        "answer" => {
            let (who, call) = {
                let mut state = app.state();
                match state.call.take() {
                    Some((who, Call::Ringing(call))) => {
                        state.call = Some((who.clone(), Call::Starting));
                        (who, call)
                    }
                    other => {
                        state.call = other;
                        return Err(("not_found", "Ninguém está ligando".into()));
                    }
                }
            };
            match answer_call(app, client, &call, ask).await {
                Ok(handle) => app.talk(who, handle, false),
                Err(e) => {
                    app.set_call(None);
                    return Err(e);
                }
            }
            Ok(app.status())
        }
        "hangup" => {
            let ringing = match &app.state().call {
                Some((_, Call::Ringing(call))) => Some(call.clone()),
                _ => None,
            };
            if let Some(call) = ringing {
                app.set_call(None);
                client.voip().reject(&call).await.map_err(failed)?;
            } else {
                // The end may wait for the other side: the reply does not.
                let call = app.open_call()?;
                let _ = tokio::time::timeout(Duration::from_secs(5), call.terminate()).await;
            }
            Ok(json!({}))
        }
        "microphone" => {
            app.open_call()?.set_muted(!ask.on("on")?).await.map_err(failed)?;
            Ok(app.status())
        }
        "video" => {
            let call = app.open_call()?;
            if !ask.on("on")? {
                call.stop_video().await.map_err(failed)?;
                return Ok(app.status());
            }
            if call.video_states().is_some() && app.state().video_asked.is_none() {
                return Err(("busy", "A ligação já é de vídeo".into()));
            }
            let (camera, screen) = picture(app, ask.flag("raw"));
            let asked = app.state().video_asked.take();
            match asked {
                Some(token) => call.accept_video(token, camera, screen).await,
                None => call.start_video(camera, screen).await,
            }.map_err(failed)?;
            Ok(app.status())
        }
        #[cfg(not(feature = "ffmpeg"))]
        "camera" => Err(("not_found", "Este programa foi montado sem ffmpeg: mande a imagem por /call/video".into())),
        #[cfg(feature = "ffmpeg")]
        "camera" => {
            app.open_call()?;
            let device = match ask.maybe("device") {
                Some(device) if device.strip_prefix("/dev/video").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) => Some(device.to_string()),
                Some(_) => return Err(bad("device: /dev/video0, /dev/video1...")),
                None => video::camera(),
            };
            let on = ask.on("on")?;
            if on && device.is_none() {
                return Err(("not_found", "Nenhuma câmera".into()));
            }
            let _ = app.camera.send(if on { device } else { None });
            Ok(app.status())
        }
        "invite" => {
            app.open_call()?.invite_participant(&ask.chat()?.0).await.map_err(failed)?;
            Ok(json!({}))
        }
        "hand" => {
            app.open_call()?.set_hand_raised(ask.on("on")?).await.map_err(failed)?;
            Ok(json!({}))
        }
        "call_link" => {
            let (media, path) = if ask.flag("video") { (CallLinkMedia::Video, "video") } else { (CallLinkMedia::Audio, "voice") };
            let link = client.voip().create_call_link(media).await.map_err(failed)?;
            Ok(json!({"link": format!("https://call.whatsapp.com/{path}/{}", link.token)}))
        }
        _ => Err(bad("Pedido desconhecido. {\"op\":\"help\"} lista todos")),
    }
}

fn channel(one: &whatsapp_rust::NewsletterMetadata) -> Value {
    json!({"chat": one.jid.to_string(), "name": one.name, "description": one.description, "followers": one.subscriber_count, "picture": one.picture_url, "muted": one.muted})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_request_is_in_the_help() {
        let text = include_str!("ops.rs");
        let body = &text[text.find("pub async fn answer(").unwrap()..text.find("fn channel(").unwrap()];
        for o in OPS {
            assert!(o.name == "events" || body.contains(&format!("\"{}\"", o.name)), "{} is not answered", o.name);
            for field in o.fields.split(", ").filter(|f| !f.is_empty()) {
                assert!(FIELDS.iter().any(|(name, ..)| *name == field.trim_end_matches('?')), "{field} is not described");
            }
        }
        for line in body.lines().filter(|l| l.starts_with("        \"") && l.contains("=>")) {
            for op in line.split("=>").next().unwrap().split('|').map(|o| o.trim().trim_matches('"')) {
                assert!(known(op), "{op} is not in the help");
            }
        }
        assert!(READS.iter().all(|op| known(op)));
        let api = openapi("http://127.0.0.1:1");
        assert_eq!(api["paths"]["/v1/send"]["post"]["requestBody"]["content"]["application/json"]["schema"]["required"], json!(["chat", "text"]));
    }

    /// The tables of the two references are made from the ones above. `UPDATE_DOCS=1 cargo test` writes them.
    #[test]
    fn the_reference_is_up_to_date() {
        const MARKS: (&str, &str) = ("<!-- operations -->\n", "<!-- end of operations -->");
        const PARTS: &[(&str, &str, &str)] = &[
            ("help", "Connection", "Conexão"), ("chats", "Chats and messages", "Conversas e mensagens"), ("send", "Sending", "Enviar"),
            ("react", "Acting on a message", "Agir numa mensagem"), ("download", "Files", "Arquivos"), ("read", "Chat settings", "Conversa"),
            ("contacts", "People", "Pessoas"), ("groups", "Groups", "Grupos"), ("communities", "Communities, labels and shops", "Comunidades, etiquetas e lojas"),
            ("profile", "Profile and privacy", "Perfil e privacidade"), ("statuses", "Status and channels", "Status e canais"), ("calls", "Calls", "Ligações"),
        ];
        for (path, portuguese) in [("docs/api.md", false), ("docs/api.pt-BR.md", true)] {
            let mut made = String::new();
            for o in OPS {
                if let Some((_, english, own)) = PARTS.iter().find(|(first, ..)| *first == o.name) {
                    let head = if portuguese { "| Pedido | Campos | O que faz | Resposta |" } else { "| Operation | Fields | What it does | Answer |" };
                    made += &format!("\n### {}\n\n{head}\n| --- | --- | --- | --- |\n", if portuguese { own } else { english });
                }
                let fields: Vec<_> = o.fields.split(", ").filter(|f| !f.is_empty()).map(|f| format!("`{f}`")).collect();
                made += &format!("| `{}` | {} | {} | {} |\n", o.name, fields.join(", "), if portuguese { o.portuguese } else { o.english }, o.answers);
            }
            if !portuguese {
                made += "\n### Every field\n\n| Field | Type | What it is |\n| --- | --- | --- |\n";
                FIELDS.iter().for_each(|(name, kind, about)| made += &format!("| `{name}` | {kind} | {about} |\n"));
            }
            made += "\n";
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
            let text = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
            let (start, end) = (text.find(MARKS.0).unwrap() + MARKS.0.len(), text.find(MARKS.1).unwrap());
            if std::env::var_os("UPDATE_DOCS").is_some() {
                std::fs::write(&path, format!("{}{made}{}", &text[..start], &text[end..])).unwrap();
            } else {
                assert!(text[start..end] == made, "{} is old: UPDATE_DOCS=1 cargo test", path.display());
            }
        }
    }

    #[test]
    fn reads_chats_links_and_names() {
        assert_eq!(jid("+55 (11) 99999-0000").unwrap().to_string(), "5511999990000@s.whatsapp.net");
        assert_eq!(jid("123-456@g.us").unwrap().to_string(), "123-456@g.us");
        assert!(jid("ana").is_err() && jid("12").is_err() && jid("11999990000; rm").is_err());
        assert_eq!(code("https://chat.whatsapp.com/AbC123?x=1"), "AbC123");
        assert_eq!(code("AbC123"), "AbC123");
        assert!(media::plain("../x").is_none() && media::plain(".x").is_none() && media::plain("foto.jpg").is_some());
    }
}
