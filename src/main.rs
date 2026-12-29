//! WhatsApp without a browser: one small process commanded over local HTTP, a socket, or by an AI (MCP). One JSON asks,
//! one JSON answers; `events` keeps the line open.

mod http;
mod lang;
mod login;
mod mcp;
mod media;
mod ops;
mod raw;
mod sound;
mod store;
mod tools;
#[cfg(any(feature = "ffmpeg", feature = "ffplay"))]
mod video;

use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::{Notify, broadcast};
use wacore::types::presence::ReceiptType;
use wacore::types::call::{CallAction, IncomingCall, VideoState};
use wacore::voip_control::{CallEvent, MediaVideoUpgradeToken};
use waproto::whatsapp as wa;
use whatsapp_rust::prelude::*;
use whatsapp_rust::voip::CallHandle;
use whatsapp_rust::{Jid, PresencePolicy, PresenceStatus, wacore, waproto};

/// The largest request taken: a piece of a file in Base64.
pub const LARGEST: u64 = 8 << 20;
/// Events kept for `changes`.
const EVENTS: usize = 500;
/// Chats that are not of the list: the status of the contacts, and the calls.
pub const STATUS: &str = "status@broadcast";
pub const CALLS: &str = "calls";
/// Marks a folder whose account left, until everything of it is gone.
const LEFT: &str = "left";

pub enum Call {
    Ringing(Box<IncomingCall>),
    Starting,
    Open(Arc<CallHandle>),
}

/// A code being typed on the phone.
pub struct Pairing {
    pub phone: String,
    pub code: String,
    pub until: i64,
}

pub struct State {
    pub store: store::Store,
    pub status: &'static str,
    /// What the QR shows, and until when.
    pub code: Option<String>,
    pub code_until: i64,
    pub pairing: Option<Pairing>,
    /// The phone took the code, and the account is being opened.
    pub entering: bool,
    /// The connection is to be made anew, for a new code.
    pub again: bool,
    /// Keys of the login page: each serves once.
    tickets: VecDeque<String>,
    pub call: Option<(String, Call)>,
    /// The other side asked to turn the call into video.
    pub video_asked: Option<MediaVideoUpgradeToken>,
    /// Where the sound and the picture given to a call go.
    pub given: raw::In,
    recent: VecDeque<(u64, Value)>,
    last_event: u64,
    saving: bool,
}

impl State {
    fn new(store: store::Store, status: &'static str) -> Self {
        Self { store, status, code: None, code_until: 0, pairing: None, entering: false, again: false, tickets: VecDeque::new(), call: None, video_asked: None, given: raw::In::default(), recent: VecDeque::new(), last_event: 0, saving: false }
    }
}

pub struct App {
    state: Mutex<State>,
    client: Mutex<Option<Arc<Client>>>,
    /// Ends the present connection, or the wait for somebody to log in.
    pub turn: Notify,
    /// The HTTP address, when there is one.
    pub door: Option<http::Door>,
    pub events: broadcast::Sender<String>,
    /// What the other side of a call says and shows, for who reads it as it is.
    pub heard: raw::Out,
    pub seen: raw::Out,
    /// The camera shown in a call, or none.
    #[cfg(feature = "ffmpeg")]
    pub camera: tokio::sync::watch::Sender<Option<String>>,
    folder: PathBuf,
}

pub type Problem = (&'static str, String);
pub type Answer = Result<Value, Problem>;

pub fn failed(e: impl std::fmt::Display) -> Problem {
    ("failed", e.to_string())
}

pub fn bad(message: &str) -> Problem {
    ("bad_request", message.into())
}

pub fn is_group(chat: &str) -> bool {
    chat.ends_with("@g.us")
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// The message as WhatsApp sent it, needed to quote, forward, vote and bring its file.
pub fn pack(message: &wa::Message) -> String {
    waproto::codec::message_to_vec(message).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unpack(message: &Value) -> Option<wa::Message> {
    let text = message["raw"].as_str()?;
    let bytes: Option<Vec<u8>> = (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect();
    waproto::codec::message_decode(&bytes?).ok()
}

/// Writes a file that only the person reads.
pub fn private(path: &Path, text: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(text)
}

/// Only what this program wrote: the folder is chosen by the person, and may have other things in it.
/// False when something stayed, as on Windows while it is still open: the mark makes the next start take it out.
fn forget_in(folder: &Path) -> bool {
    let _ = std::fs::write(folder.join(LEFT), "");
    let mut all = true;
    for path in ["chats", "files", "list.json", "new", "session.db-shm", "session.db-wal", "session.db"].map(|name| folder.join(name)) {
        let gone = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
        if let Err(e) = gone.or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }) {
            eprintln!("could not erase {}: {e}", path.display());
            all = false;
        }
    }
    if all {
        let _ = std::fs::remove_file(folder.join(LEFT));
    }
    all
}

impl App {
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn client(&self) -> Option<Arc<Client>> {
        self.client.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set_client(&self, client: Option<Arc<Client>>) {
        *self.client.lock().unwrap_or_else(|e| e.into_inner()) = client;
    }

    /// The address of the login page, with a key that serves once.
    pub fn page(&self) -> Option<String> {
        let (url, key) = (self.door.as_ref()?.url(), http::secret());
        let mut state = self.state();
        state.tickets.push_back(key.clone());
        if state.tickets.len() > 8 {
            state.tickets.pop_front();
        }
        Some(format!("{url}/login#{key}"))
    }

    pub fn use_ticket(&self, key: &str) -> bool {
        let mut state = self.state();
        let had = state.tickets.len();
        state.tickets.retain(|t| t != key);
        state.tickets.len() < had
    }

    pub fn files(&self) -> PathBuf {
        self.folder.join("files")
    }

    pub fn tell(&self, event: Value) {
        let _ = self.events.send(event.to_string());
        let mut state = self.state();
        state.last_event += 1;
        let number = state.last_event;
        state.recent.push_back((number, event));
        if state.recent.len() > EVENTS {
            state.recent.pop_front();
        }
    }

    /// Events after a number, for who cannot keep a line open.
    pub fn changes(&self, since: u64) -> Value {
        let state = self.state();
        let first = state.recent.front().map_or(state.last_event + 1, |(n, _)| *n);
        let events: Vec<_> = state.recent.iter().filter(|(n, _)| *n > since).map(|(_, e)| e).collect();
        // `lost`: some are gone, or the program started again. The lists have to be read anew.
        json!({"last": state.last_event, "lost": since + 1 < first || since > state.last_event, "events": events})
    }

    pub fn status(&self) -> Value {
        let state = self.state();
        let call = state.call.as_ref().map(|(who, call)| {
            let phase = match call {
                Call::Ringing(_) => "ringing",
                Call::Open(handle) if handle.media_connected() => "talking",
                _ => "calling",
            };
            let video = match call {
                Call::Ringing(call) => matches!(call.action, CallAction::Offer { is_video: true, .. }),
                Call::Open(handle) => handle.video_states().is_some(),
                Call::Starting => false,
            };
            let muted = matches!(call, Call::Open(handle) if handle.is_muted());
            json!({"chat": who, "name": state.store.name(who), "phase": phase, "muted": muted, "video": video, "video_asked": state.video_asked.is_some()})
        });
        #[cfg(feature = "ffmpeg")]
        let call = call.map(|mut call| {
            call["camera"] = (call["video"] == true && self.camera.borrow().is_some()).into();
            call
        });
        let unread: u32 = state.store.chats.values().filter(|c| c.muted == 0 && !c.archived).map(|c| c.unread).sum();
        let mut status = json!({"status": state.status, "code": state.code, "unread": unread, "call": call});
        if state.entering {
            status["entering"] = true.into();
        }
        if state.code.is_some() {
            status["expires"] = (state.code_until - now()).max(0).into();
        }
        if let Some(pairing) = state.pairing.as_ref().filter(|p| p.until > now() && state.status != "online") {
            status["pair_code"] = pairing.code.as_str().into();
            status["pair_expires"] = (pairing.until - now()).into();
        }
        status
    }

    fn set(&self, status: &'static str, code: Option<String>) {
        {
            let mut state = self.state();
            state.status = status;
            state.code = code;
            if status != "pair" && status != "offline" {
                (state.entering, state.pairing) = (false, None);
            }
        }
        self.tell(json!({"event": "status", "status": status}));
    }

    pub fn set_call(&self, call: Option<(String, Call)>) {
        {
            let mut state = self.state();
            if call.is_none() {
                state.given = raw::In::default();
            }
            state.call = call;
            state.video_asked = None;
        }
        self.tell(json!({"event": "call", "call": self.status()["call"]}));
    }

    /// The list on the disk also tells other programs that there is an account here.
    fn save_if_known(&self) {
        if self.folder.join("list.json").exists() && self.state().status != "logged_out" {
            self.save();
        }
    }

    pub fn save(&self) {
        if let Err(e) = self.state().store.save() {
            eprintln!("could not save the list of chats: {e}");
        }
    }

    /// For what comes by the hundreds, as the address book.
    fn save_soon(self: &Arc<Self>) {
        if std::mem::replace(&mut self.state().saving, true) {
            return;
        }
        let app = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(2)).await;
            app.state().saving = false;
            app.save();
        });
    }

    fn join(&self, hidden: &str, phone: &str) {
        if hidden.ends_with("@lid") && phone.ends_with("@s.whatsapp.net") {
            if let Err(e) = self.state().store.join(hidden, phone) {
                eprintln!("could not join two chats: {e}");
            }
        }
    }

    /// The id a chat is kept under. A hidden id not seen before is looked up.
    pub async fn known(&self, client: &Client, id: &Jid) -> String {
        let id = id.to_non_ad();
        let text = id.to_string();
        if text.ends_with("@lid") && self.state().store.key(&text) == text {
            if let Ok(Some(found)) = client.get_lid_pn_entry(&id).await {
                self.join(&text, &format!("{}@s.whatsapp.net", found.phone_number));
            }
        }
        self.state().store.key(&text)
    }

    /// The account left: once the answer is out, the connection ends, and its keys and chats go with it.
    pub fn forget_after_reply(self: &Arc<Self>) {
        let app = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            app.turn.notify_one();
        });
    }

    pub fn keep(&self, chat: &str, message: Value, unread: bool) {
        let chat = &self.state().store.key(chat);
        let added = self.state().store.add(chat, &message, unread);
        match added {
            Ok(true) => {
                self.save();
                let (name, message) = {
                    let state = self.state();
                    (state.store.name(chat), ops::shown(&state.store, message))
                };
                self.tell(json!({"event": "message", "chat": chat, "name": name, "unread": unread, "message": message}));
            }
            Ok(false) => {}
            Err(e) => eprintln!("could not save a message: {e}"),
        }
    }

    pub fn change(&self, chat: &str, id: &str, set: Value) {
        let chat = &self.state().store.key(chat);
        if let Err(e) = self.state().store.change(chat, id, set.clone()) {
            eprintln!("could not save a change: {e}");
        }
        let mut shown = set;
        if let Some(fields) = shown.as_object_mut() {
            fields.remove("raw");
        }
        self.tell(json!({"event": "changed", "chat": chat, "id": id, "set": shown}));
    }

    /// Changes a chat of the list.
    pub fn chat(&self, id: &str, change: impl FnOnce(&mut store::Chat)) {
        {
            let mut state = self.state();
            let id = state.store.key(id);
            if let Some(entry) = state.store.chats.get_mut(&id) {
                change(entry);
            }
        }
        self.save();
        self.tell(json!({"event": "chats"}));
    }

    /// One chat at a time: the whole history would take hundreds of megabytes.
    fn history(&self, history: &wacore::types::events::LazyHistorySync) {
        let mut stream = history.stream();
        loop {
            let chat = match stream.next_conversation() {
                Ok(Some(chat)) => chat,
                Ok(None) => break,
                Err(e) => return eprintln!("incomplete history: {e}"),
            };
            for (hidden, phone) in [(chat.lid_jid.as_ref(), Some(&chat.id)), (Some(&chat.id), chat.pn_jid.as_ref())] {
                if let (Some(hidden), Some(phone)) = (hidden, phone) {
                    self.join(hidden, phone);
                }
            }
            let mut state = self.state();
            if let Some(name) = chat.name.as_ref().or(chat.display_name.as_ref()) {
                state.store.names.insert(chat.id.clone(), name.clone());
            }
            // The newest come first, and the file keeps the oldest first.
            for one in chat.messages.iter().take(50).rev() {
                let Some(info) = one.message.as_option() else { continue };
                let (Some(body), Some(key)) = (info.message.as_option(), info.key.as_option()) else { continue };
                let Some(mut message) = media::describe(body) else { continue };
                let sender = info.participant.clone().or(key.participant.clone()).unwrap_or_else(|| chat.id.clone());
                message["id"] = key.id.clone().into();
                message["from"] = sender.into();
                message["mine"] = key.from_me.unwrap_or(false).into();
                message["when"] = info.message_timestamp.unwrap_or(0).into();
                message["raw"] = pack(body).into();
                if info.starred == Some(true) {
                    message["starred"] = true.into();
                }
                if message["mine"] == true {
                    let state = info.status.and_then(|s| ["delivered", "read", "played"].get((s as i32 - 3).try_into().unwrap_or(usize::MAX)).copied());
                    if let Some(state) = state {
                        message["state"] = state.into();
                    }
                }
                for one in &info.reactions {
                    let (Some(key), Some(emoji)) = (one.key.as_option(), one.text.as_ref().filter(|t| !t.is_empty())) else { continue };
                    let who = if key.from_me == Some(true) { "me" } else { key.participant.as_ref().unwrap_or(&chat.id).as_str() };
                    message["reactions"][who] = emoji.as_str().into();
                }
                let _ = state.store.add(&chat.id, &message, false);
            }
            // Older messages, asked for later, come without these.
            let id = state.store.key(&chat.id);
            if let Some(entry) = state.store.chats.get_mut(&id) {
                entry.unread = chat.unread_count.unwrap_or(entry.unread);
                entry.archived = chat.archived.unwrap_or(entry.archived);
                entry.pinned = chat.pinned.map_or(entry.pinned, |p| p > 0);
                entry.muted = chat.mute_end_time.map_or(entry.muted, |until| store::muted_until(until as i64));
            }
        }
        if let Ok(rest) = stream.remainder() {
            let mut state = self.state();
            for one in rest.pushnames {
                if let (Some(id), Some(name)) = (one.id, one.pushname) {
                    state.store.names.entry(id).or_insert(name);
                }
            }
        }
        self.save();
        self.tell(json!({"event": "chats"}));
    }

    async fn received(&self, one: &wacore::types::events::InboundMessage, client: &Client) {
        let source = &one.info.source;
        let sender = source.sender.to_non_ad().to_string();
        if let Some(other) = &source.sender_alt {
            let other = other.to_non_ad().to_string();
            self.join(&sender, &other);
            self.join(&other, &sender);
        }
        if let (Some(other), false) = (&source.recipient_alt, source.is_group) {
            self.join(&source.chat.to_string(), &other.to_non_ad().to_string());
        }
        let chat = self.known(client, &source.chat).await;
        let base = wacore::proto_helpers::MessageExt::get_base_message(&*one.message);
        if let Some(reaction) = base.reaction_message.as_option() {
            if let Some(id) = reaction.key.as_option().and_then(|k| k.id.clone()) {
                let who = if source.is_from_me { "me" } else { sender.as_str() };
                self.change(&chat, &id, json!({"reactions": {who: reaction.text.clone().filter(|t| !t.is_empty())}}));
            }
            return;
        }
        if let Some(protocol) = base.protocol_message.as_option() {
            let removes = protocol.r#type == Some(wa::message::protocol_message::Type::REVOKE);
            let admin = removes && source.is_group && self.administers(client, &source.chat, &sender).await;
            self.corrected(&chat, &sender, source.is_from_me, admin, protocol);
            return;
        }
        if let Some(vote) = base.poll_update_message.as_option() {
            self.voted(&chat, &sender, source.is_from_me, vote, client).await;
            return;
        }
        if let Some(reply) = base.enc_event_response_message.as_option() {
            self.replied(&chat, &sender, source.is_from_me, reply, client);
            return;
        }
        let Some(mut message) = media::describe(&one.message) else { return };
        if !source.is_from_me && !one.info.push_name.is_empty() {
            self.state().store.names.entry(sender.clone()).or_insert_with(|| one.info.push_name.to_string());
        }
        if source.is_group && !self.state().store.names.contains_key(&chat) {
            if let Ok(Some(group)) = client.groups().fetch_metadata(&source.chat).await.map(|g| g.subject) {
                self.state().store.names.insert(chat.clone(), group);
            }
        }
        message["id"] = one.info.id.as_str().into();
        message["from"] = sender.into();
        message["mine"] = source.is_from_me.into();
        message["when"] = one.info.timestamp.as_secs().into();
        message["raw"] = pack(&one.message).into();
        self.keep(&chat, message, !source.is_from_me && chat != STATUS);
    }

    /// Asked only when somebody deletes a message in a group.
    async fn administers(&self, client: &Client, group: &Jid, who: &str) -> bool {
        let Ok(group) = client.groups().fetch_metadata(group).await else { return false };
        let state = self.state();
        let who = state.store.key(who);
        group.participants.iter().any(|p| {
            let ids = [Some(&p.jid), p.lid.as_ref(), p.phone_number.as_ref()];
            p.is_admin() && ids.into_iter().flatten().any(|id| state.store.key(&id.to_string()) == who)
        })
    }

    /// Someone answered an event.
    fn replied(&self, chat: &str, sender: &str, mine: bool, reply: &wa::message::EncEventResponseMessage, client: &Client) {
        use wa::message::event_response_message::EventResponseType;
        let Some(id) = reply.event_creation_message_key.as_option().and_then(|k| k.id.clone()) else { return };
        let Some(event) = self.state().store.message(chat, &id) else { return };
        let (Some(payload), Some(iv), Some(secret), Some(creator)) = (&reply.enc_payload, &reply.enc_iv, ops::secret(&event), ops::creator(&event, client)) else { return };
        match wacore::event::decrypt_event_response_with_secret(payload, iv, &secret, &id, &creator.to_string(), sender) {
            Ok(answer) => {
                let word = match answer.response {
                    Some(EventResponseType::GOING) => "going",
                    Some(EventResponseType::MAYBE) => "maybe",
                    Some(EventResponseType::NOT_GOING) => "not_going",
                    _ => return,
                };
                self.change(chat, &id, json!({"answers": {if mine { "me" } else { sender }: word}}));
            }
            Err(e) => eprintln!("could not read the answer to an event: {e}"),
        }
    }

    /// Deleted or edited by who wrote it. In a group an administrator may delete too.
    fn corrected(&self, chat: &str, sender: &str, mine: bool, admin: bool, protocol: &wa::message::ProtocolMessage) {
        let Some(id) = protocol.key.as_option().and_then(|k| k.id.clone()) else { return };
        let Some(old) = self.state().store.message(chat, &id) else { return };
        let author = if mine {
            old["mine"] == true
        } else {
            let state = self.state();
            old["from"].as_str().is_some_and(|from| state.store.key(from) == state.store.key(sender))
        };
        if let Some(edited) = protocol.edited_message.as_option() {
            if let (true, Some(new)) = (author, media::describe(edited)) {
                self.change(chat, &id, json!({"text": new["text"], "edited": true, "raw": pack(edited)}));
            }
        } else if protocol.r#type == Some(wa::message::protocol_message::Type::REVOKE) && (author || admin) {
            self.change(chat, &id, ops::deleted());
        }
    }

    async fn voted(&self, chat: &str, sender: &str, mine: bool, update: &wa::message::PollUpdateMessage, client: &Client) {
        let (Some(id), Some(vote)) = (update.poll_creation_message_key.as_option().and_then(|k| k.id.clone()), update.vote.as_option()) else { return };
        let Some(poll) = self.state().store.message(chat, &id) else { return };
        let (Some(payload), Some(iv), Some(secret)) = (&vote.enc_payload, &vote.enc_iv, ops::secret(&poll)) else { return };
        let (Ok(voter), Some(creator)) = (sender.parse::<Jid>(), ops::creator(&poll, client)) else { return };
        let options: Vec<String> = serde_json::from_value(poll["options"].clone()).unwrap_or_default();
        let vote = whatsapp_rust::PollVoteCiphertext { enc_payload: payload, enc_iv: iv };
        match client.polls().aggregate_votes(&options, &[(&voter, vote)], &secret, &id, &creator).await {
            Ok(result) => {
                let chosen: Vec<_> = result.into_iter().filter(|o| !o.voters.is_empty()).map(|o| o.name).collect();
                self.change(chat, &id, json!({"votes": {if mine { "me" } else { sender }: chosen}}));
            }
            Err(e) => eprintln!("could not read a vote: {e}"),
        }
    }

    async fn event(self: Arc<Self>, event: Arc<Event>, client: Arc<Client>) {
        match &*event {
            Event::PairingQrCode(qr) => {
                self.state().code_until = now() + qr.timeout.as_secs() as i64;
                self.set("pair", Some(qr.code.clone()));
            }
            Event::PairSuccess(_) => {
                self.state().entering = true;
                self.set("offline", None);
            }
            Event::PairError(e) => {
                eprintln!("the phone did not link: {}", e.error);
                self.state().entering = false;
            }
            // No more QR codes. Who is typing a code on the phone still may.
            Event::PairingQrCodesExhausted(_) => {
                self.set("pair", None);
                if self.state().pairing.is_none() {
                    self.turn.notify_one();
                }
            }
            Event::PairingCodeRefresh(_) => {
                self.state().pairing = None;
                self.tell(json!({"event": "status", "status": "pair"}));
                if self.state().code.is_none() {
                    self.turn.notify_one();
                }
            }
            Event::Connected(_) => {
                let (hidden, unknown): (Vec<Jid>, bool) = {
                    let state = self.state();
                    let hidden = state.store.chats.keys().filter(|id| id.ends_with("@lid")).filter_map(|id| id.parse().ok()).collect();
                    (hidden, state.store.contacts.is_empty() && !state.store.chats.is_empty())
                };
                for id in &hidden {
                    self.known(&client, id).await;
                }
                // The list on the disk also tells other programs that there is an account here.
                self.save();
                if unknown {
                    let client = client.clone();
                    tokio::spawn(async move {
                        if let Err(e) = client.resync_app_state([wacore::appstate::patch_decode::WAPatchName::CriticalUnblockLow], whatsapp_rust::AppStateResyncMode::Snapshot).await {
                            eprintln!("could not read the contacts: {e}");
                        }
                    });
                }
                self.set("online", None);
            }
            Event::Disconnected(_) => self.set("offline", None),
            Event::LoggedOut(_) => {
                self.set("logged_out", None);
                self.forget_after_reply();
            }
            Event::TemporaryBan(_) => self.set("banned", None),
            Event::ClientOutdated(_) => self.set("outdated", None),
            Event::HistorySync(history) => self.history(history),
            Event::ContactUpdate(contact) => {
                if let Some(name) = contact.action.full_name.as_ref().or(contact.action.first_name.as_ref()) {
                    let id = contact.jid.to_string();
                    if let Some(hidden) = &contact.action.lid_jid {
                        self.join(hidden, contact.action.pn_jid.as_ref().unwrap_or(&id));
                    } else if let Some(phone) = &contact.action.pn_jid {
                        self.join(&id, phone);
                    }
                    {
                        let mut state = self.state();
                        let key = state.store.key(&id);
                        state.store.contacts.insert(key.clone());
                        for id in [Some(&id), Some(&key), contact.action.lid_jid.as_ref()].into_iter().flatten() {
                            state.store.names.insert(id.clone(), name.clone());
                        }
                    }
                    self.save_soon();
                }
            }
            Event::Messages(batch) => {
                for one in batch.messages.iter() {
                    self.received(one, &client).await;
                }
            }
            Event::Receipt(receipt) => {
                let chat = self.known(&client, &receipt.source.chat).await;
                let (state, rank) = match receipt.r#type {
                    ReceiptType::Delivered => ("delivered", 1),
                    ReceiptType::Read => ("read", 2),
                    ReceiptType::Played => ("played", 3),
                    // Read on another device of this person.
                    ReceiptType::ReadSelf => return self.chat(&chat, |c| c.unread = 0),
                    _ => return,
                };
                for id in &receipt.message_ids {
                    let old = self.state().store.message(&chat, id.as_str());
                    let ranked = |m: &Value| ["delivered", "read", "played"].iter().position(|s| m["state"] == *s).map_or(0, |i| i + 1);
                    if old.is_some_and(|m| m["mine"] == true && ranked(&m) < rank) {
                        self.change(&chat, id.as_str(), json!({"state": state}));
                    }
                }
            }
            Event::ChatPresence(one) => {
                let from = one.source.sender.to_non_ad().to_string();
                let chat = self.known(&client, &one.source.chat).await;
                let name = self.state().store.name(&from);
                self.tell(json!({"event": "typing", "chat": chat, "from": from, "name": name, "state": format!("{:?}", one.state).to_lowercase()}));
            }
            Event::Presence(one) => self.tell(json!({"event": "presence", "chat": self.known(&client, &one.from).await, "online": matches!(one.status, PresenceStatus::Available), "last_seen": one.last_seen.as_ref().map(|t| t.as_secs())})),
            Event::ArchiveUpdate(one) => self.chat(&one.jid.to_string(), |c| c.archived = one.action.archived == Some(true)),
            Event::PinUpdate(one) => self.chat(&one.jid.to_string(), |c| c.pinned = one.action.pinned == Some(true)),
            Event::MuteUpdate(one) => self.chat(&one.jid.to_string(), |c| {
                let until = one.action.mute_end_timestamp.unwrap_or(-1);
                c.muted = if one.action.muted != Some(true) { 0 } else if until == 0 { -1 } else { store::muted_until(until) };
            }),
            Event::MarkChatAsReadUpdate(one) => self.chat(&one.jid.to_string(), |c| c.unread = u32::from(one.action.read != Some(true))),
            Event::StarUpdate(one) => self.change(&one.chat_jid.to_string(), &one.message_id, json!({"starred": one.action.starred == Some(true)})),
            Event::DeleteMessageForMeUpdate(one) => self.change(&one.chat_jid.to_string(), &one.message_id, ops::deleted()),
            Event::DeleteChatUpdate(one) => self.emptied(&one.jid.to_string(), true),
            Event::ClearChatUpdate(one) => self.emptied(&one.jid.to_string(), false),
            Event::GroupUpdate(one) => self.tell(json!({"event": "group", "chat": one.group_jid.to_string()})),
            Event::IncomingCall(call) => {
                let who = self.known(&client, &call.from).await;
                self.incoming(call, who);
            }
            Event::MissedCall(call) => {
                self.over(&call.call_id);
                let from = call.from.to_non_ad().to_string();
                self.keep(CALLS, json!({"id": call.call_id, "from": from, "mine": false, "when": call.timestamp.as_secs(), "kind": "missed", "text": ""}), false);
            }
            Event::CallEndedElsewhere(call) => self.over(&call.call_id),
            _ => {}
        }
    }

    pub fn emptied(&self, chat: &str, gone: bool) {
        if let Err(e) = self.state().store.empty(chat, gone) {
            eprintln!("could not erase a chat: {e}");
        }
        self.save();
        self.tell(json!({"event": "chats"}));
    }

    fn incoming(&self, call: &IncomingCall, who: String) {
        match &call.action {
            CallAction::Offer { .. } if !call.offline => {
                // In a call already: the phone goes on ringing, and the person decides there.
                if self.state().call.is_none() {
                    if let Some(name) = &call.notify {
                        self.state().store.names.entry(who.clone()).or_insert_with(|| name.clone());
                    }
                    self.set_call(Some((who, Call::Ringing(Box::new(call.clone())))));
                }
            }
            CallAction::Terminate { call_id, .. } | CallAction::Reject { call_id, .. } => self.over(call_id),
            _ => {}
        }
    }

    /// The caller gave up, or it was answered on another device. An open call ends by its own handle.
    fn over(&self, id: &str) {
        let ringing = matches!(&self.state().call, Some((_, Call::Ringing(call)))
            if matches!(&call.action, CallAction::Offer { call_id, .. } if call_id == id));
        if ringing {
            self.set_call(None);
        }
    }

    /// Keeps the open call until either side ends it.
    pub fn talk(self: &Arc<Self>, who: String, handle: CallHandle, mine: bool) {
        let (app, handle, began) = (self.clone(), Arc::new(handle), now());
        self.set_call(Some((who.clone(), Call::Open(handle.clone()))));
        if let Some(mut events) = handle.take_events() {
            let app = self.clone();
            tokio::spawn(async move {
                while let Ok(event) = events.recv().await {
                    if let CallEvent::PeerVideoStateChanged { state, upgrade_token, .. } = event {
                        app.state().video_asked = if matches!(state, VideoState::UpgradeRequest | VideoState::UpgradeRequestV2) { upgrade_token } else { None };
                        app.tell(json!({"event": "call", "call": app.status()["call"]}));
                    }
                }
            });
        }
        tokio::spawn(async move {
            handle.wait_ended().await;
            let ours = matches!(&app.state().call, Some((_, Call::Open(open))) if Arc::ptr_eq(open, &handle));
            if ours {
                app.set_call(None);
            }
            let kind = if mine { "made" } else { "answered" };
            app.keep(CALLS, json!({"id": handle.call_id(), "from": who, "mine": mine, "when": began, "kind": kind, "seconds": now() - began, "text": ""}), false);
        });
    }

    pub fn open_call(&self) -> Result<Arc<CallHandle>, Problem> {
        match &self.state().call {
            Some((_, Call::Open(handle))) => Ok(handle.clone()),
            _ => Err(("not_found", "Nenhuma ligação aberta".into())),
        }
    }

    /// Answers any request but `events`, which keeps its line open.
    pub async fn reply(self: &Arc<Self>, ask: &Value) -> Value {
        match ops::answer(self, ask).await {
            Ok(mut reply) => {
                reply["ok"] = true.into();
                reply
            }
            Err((error, message)) => json!({"ok": false, "error": error, "message": lang::say(&message, lang::wants_portuguese(ask))}),
        }
    }
}

/// The socket of Linux and macOS: one JSON line asks, one answers.
#[cfg(unix)]
mod socket {
    use super::*;
    use std::os::unix::fs::{FileTypeExt, PermissionsExt};
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::{UnixListener, UnixStream};

    /// Who asks is not inside a sandbox: from there a game, for example, could read the conversations or open the camera.
    #[cfg(target_os = "linux")]
    fn same_side(stream: &UnixStream) -> bool {
        let space = |pid: &str| std::fs::read_link(format!("/proc/{pid}/ns/pid")).ok();
        let pid = stream.peer_cred().ok().and_then(|c| c.pid());
        pid.is_some_and(|pid| space(&pid.to_string()).is_some_and(|theirs| Some(theirs) == space("self")))
    }

    #[cfg(not(target_os = "linux"))]
    fn same_side(_: &UnixStream) -> bool {
        true
    }

    pub async fn open(path: &Path) -> std::io::Result<UnixListener> {
        // Left by a power cut. Any other file, or a program that answers, stays.
        if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_socket()) && UnixStream::connect(path).await.is_err() {
            std::fs::remove_file(path)?;
        }
        let listener = UnixListener::bind(path)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        Ok(listener)
    }

    pub async fn listen(app: Arc<App>, listener: UnixListener) {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                // Too many open files: the ones waiting are served as others end.
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            };
            let app = app.clone();
            tokio::spawn(async move { let _ = serve(app, stream).await; });
        }
    }

    async fn serve(app: Arc<App>, stream: UnixStream) -> std::io::Result<()> {
        let allowed = same_side(&stream);
        let (read, mut write) = stream.into_split();
        let mut line = Vec::new();
        BufReader::new(read.take(LARGEST)).read_until(b'\n', &mut line).await?;
        if !allowed {
            let refused = json!({"ok": false, "error": "forbidden", "message": lang::say("Um programa isolado não manda no WhatsApp", lang::portuguese())});
            return write.write_all(format!("{refused}\n").as_bytes()).await;
        }
        let ask: Value = serde_json::from_slice(&line).unwrap_or_default();
        drop(line);
        if ask["op"] == "events" {
            let mut events = app.events.subscribe();
            write.write_all(b"{\"ok\":true}\n").await?;
            loop {
                match events.recv().await {
                    Ok(event) => write.write_all(format!("{event}\n").as_bytes()).await?,
                    // Too slow to follow: it asks for the list again.
                    Err(broadcast::error::RecvError::Lagged(_)) => write.write_all(b"{\"event\":\"chats\"}\n").await?,
                    Err(broadcast::error::RecvError::Closed) => return Ok(()),
                }
            }
        }
        write.write_all(format!("{}\n", app.reply(&ask).await).as_bytes()).await
    }

    /// Asks a program opened with `FOLDER SOCKET`. False when it refused.
    pub fn ask(line: &str, socket: &Path) -> std::io::Result<bool> {
        use std::io::{BufRead, Write};
        let mut stream = std::os::unix::net::UnixStream::connect(socket)?;
        stream.write_all(format!("{}\n", line.replace('\n', " ")).as_bytes())?;
        let mut good = true;
        for (i, answer) in std::io::BufReader::new(stream).lines().enumerate() {
            let answer = answer?;
            if i == 0 {
                good = serde_json::from_str::<Value>(&answer).is_ok_and(|a| a["ok"] == true);
            }
            println!("{answer}");
        }
        Ok(good)
    }
}

const USAGE: &str = "\
unofficial-whatsapp-api                      open the program, and leave it open
unofficial-whatsapp-api login [PHONE]        log in, by the QR code or by a code typed on the phone
unofficial-whatsapp-api page                 open the login page in the browser
unofficial-whatsapp-api ask '{\"op\":\"help\"}'  ask something; - reads it from the standard input
unofficial-whatsapp-api mcp [--read-only]    serve an AI (Model Context Protocol)
unofficial-whatsapp-api info                 the address, the token and the folder, for your programs

--folder FOLDER   another account     --port PORT   another port     --version";

type Failed = Box<dyn std::error::Error>;

fn own_folder() -> Result<PathBuf, String> {
    let set = |name| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let data = if cfg!(windows) {
        set("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        set("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        set("XDG_DATA_HOME").or_else(|| set("HOME").map(|h| h.join(".local/share")))
    };
    Ok(data.ok_or("no home folder here: say which with --folder")?.join(env!("CARGO_PKG_NAME")))
}

fn make_folder(folder: &Path) -> std::io::Result<()> {
    let mut maker = std::fs::DirBuilder::new();
    maker.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut maker, 0o700);
    maker.create(folder)?;
    // The keys of the account live here: only the person may read them. On Windows the folder of the person already is so.
    #[cfg(unix)]
    std::fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
}

/// The program of this account, opened now if it is not.
fn running(folder: &Path) -> Result<http::Door, String> {
    let find = || {
        let lock = std::fs::File::open(folder.join("lock")).ok()?;
        // Held by nobody: the address in the folder is of a program that ended.
        if lock.try_lock().is_ok() {
            return None;
        }
        http::Door::read(folder).filter(|d| d.answer(&json!({"op": "help"})).is_ok_and(|a| a["ok"] == true))
    };
    if let Some(door) = find() {
        return Ok(door);
    }
    let own = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut command = std::process::Command::new(own);
    command.arg("--folder").arg(folder).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    // On its own: it goes on after this one ends.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    {
        // No window, and not ended by the Ctrl+C of this one.
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000 | 0x0000_0200);
        keep_own_output();
    }
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(100));
        if let Some(door) = find() {
            return Ok(door);
        }
        if child.try_wait().is_ok_and(|ended| ended.is_some_and(|s| !s.success())) {
            break;
        }
    }
    Err(format!("the program did not open: run {} by itself to see why", env!("CARGO_PKG_NAME")))
}

/// On Windows a new program also gets the output of this one, and who reads it would wait for both to end.
#[cfg(windows)]
fn keep_own_output() {
    use std::os::windows::io::{AsRawHandle, RawHandle};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetHandleInformation(handle: RawHandle, mask: u32, flags: u32) -> i32;
    }
    const INHERIT: u32 = 1;
    for handle in [std::io::stdin().as_raw_handle(), std::io::stdout().as_raw_handle(), std::io::stderr().as_raw_handle()] {
        // SAFETY: only takes a mark off a handle of this program; one that is not valid is refused.
        unsafe { SetHandleInformation(handle, INHERIT, 0) };
    }
}

fn browse(url: &str) -> bool {
    let (program, first) = if cfg!(windows) { ("rundll32", Some("url.dll,FileProtocolHandler")) } else if cfg!(target_os = "macos") { ("open", None) } else { ("xdg-open", None) };
    std::process::Command::new(program).args(first).arg(url).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().is_ok()
}

/// Logs in from the terminal, and returns when the account is open.
fn enter(folder: &Path, phone: Option<&str>) -> Result<(), Failed> {
    let door = running(folder)?;
    let mut now = door.answer(&match phone {
        Some(phone) => json!({"op": "login", "phone": phone}),
        None => json!({"op": "login"}),
    })?;
    let mut shown = String::new();
    loop {
        if now["ok"] != true {
            return Err(now["message"].as_str().unwrap_or("it did not work").into());
        }
        if now["status"] == "online" {
            return Ok(println!("Connected."));
        }
        if matches!(now["status"].as_str(), Some("expired" | "logged_out" | "banned" | "outdated")) {
            return Err(format!("{}: nobody logged in. Run login again", now["status"].as_str().unwrap_or_default()).into());
        }
        let code = if phone.is_some() { &now["pair_code"] } else { &now["code"] }.as_str().unwrap_or_default();
        if !code.is_empty() && code != shown {
            shown = code.into();
            if phone.is_some() {
                println!("On your phone, in WhatsApp: Linked devices > Link a device > Link with phone number instead\n\n    {code}\n");
            } else {
                println!("{}\nOn your phone, in WhatsApp: Linked devices > Link a device. The code changes by itself.", login::blocks(code).unwrap_or_default());
                if let Some(page) = now["page"].as_str() {
                    println!("Or in the browser: {page}");
                }
            }
        }
        std::thread::sleep(Duration::from_secs(1));
        now = door.answer(&json!({"op": "status"}))?;
    }
}

fn main() {
    if let Err(e) = command() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn command() -> Result<(), Failed> {
    let (mut words, mut folder, mut port, mut read_only) = (Vec::new(), None, None, false);
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--folder") => folder = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            Some("--port") => port = Some(args.next().and_then(|p| p.to_str()?.parse::<u16>().ok()).ok_or(USAGE)?),
            Some("--read-only") => read_only = true,
            Some("--help" | "-h") => return Ok(println!("{USAGE}")),
            Some("--version") => return Ok(println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))),
            _ => words.push(arg),
        }
    }
    let texts: Vec<_> = words.iter().map(|w| w.to_str().unwrap_or_default()).collect();
    let folder = || folder.clone().map_or_else(own_folder, |f| std::path::absolute(f).map_err(|e| e.to_string()));
    let serve = |folder: &Path, open| {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let ended = runtime.block_on(run(folder, open));
        // What is still being read or made is let go.
        runtime.shutdown_background();
        ended
    };
    match &texts[..] {
        [] => serve(&folder()?, Open::Http(port)),
        ["login"] => enter(&folder()?, None),
        ["login", phone] => enter(&folder()?, Some(phone)),
        ["page"] => {
            let answer = running(&folder()?)?.answer(&json!({"op": "login"}))?;
            let page = answer["page"].as_str().ok_or_else(|| answer["message"].as_str().unwrap_or("it did not work").to_string())?;
            println!("{page}");
            browse(page);
            Ok(())
        }
        ["info"] => {
            let folder = folder()?;
            let door = running(&folder)?;
            Ok(println!("{}", json!({"url": door.url(), "token": door.token, "folder": folder})))
        }
        ["mcp"] => Ok(mcp::run(&folder()?, read_only)?),
        ["ask", line] => {
            let line = if *line == "-" { std::io::read_to_string(std::io::stdin())? } else { line.to_string() };
            let ask: Value = serde_json::from_str(&line).map_err(|e| format!("not JSON: {e}"))?;
            let mut first = None;
            running(&folder()?)?.ask(&ask, |line| {
                first.get_or_insert_with(|| serde_json::from_str::<Value>(line).is_ok_and(|a| a["ok"] == true));
                println!("{line}");
            })?;
            std::process::exit(i32::from(first != Some(true)))
        }
        #[cfg(unix)]
        ["ask", line, socket] => std::process::exit(i32::from(!socket::ask(line, Path::new(socket))?)),
        // The first form, which other programs use: only the socket, and it ends when nobody logs in.
        #[cfg(unix)]
        [_, _] => serve(Path::new(&words[0]), Open::Socket(PathBuf::from(&words[1]))),
        _ => Err(USAGE.into()),
    }
}

enum Open {
    Http(Option<u16>),
    #[cfg(unix)]
    Socket(PathBuf),
}

/// Waits for the system to ask this program to end.
async fn stopped() {
    #[cfg(unix)]
    {
        let mut stop = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signals");
        tokio::select! {
            _ = stop.recv() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

async fn run(folder: &Path, open: Open) -> Result<(), Failed> {
    make_folder(folder)?;
    tools::set_folder(folder);
    // Two at once would throw each other out of the account.
    let lock = std::fs::File::create(folder.join("lock"))?;
    if lock.try_lock().is_err() {
        return Err("a program is already open for this account".into());
    }
    if folder.join(LEFT).exists() {
        forget_in(folder);
    }
    let (door, listener) = match &open {
        Open::Http(port) => http::Door::open(folder, *port).await.map(|(d, l)| (Some(d), Some(l)))?,
        #[cfg(unix)]
        Open::Socket(_) => (None, None),
    };
    let forever = door.is_some();
    let state = State::new(store::Store::open(folder)?, "offline");
    let app = Arc::new(App { state: Mutex::new(state), client: Mutex::new(None), turn: Notify::new(), door, events: broadcast::channel(64).0, heard: broadcast::channel(64).0, seen: broadcast::channel(64).0, #[cfg(feature = "ffmpeg")] camera: tokio::sync::watch::channel(None).0, folder: folder.into() });
    #[cfg(unix)]
    let socket = match open {
        Open::Socket(path) => Some(path),
        // Beside the HTTP address, for who already uses it. Another account has it only there.
        Open::Http(_) => std::env::var_os("XDG_RUNTIME_DIR").filter(|_| own_folder().is_ok_and(|own| own == folder)).map(|run| PathBuf::from(run).join(concat!(env!("CARGO_PKG_NAME"), ".sock"))),
    };
    #[cfg(unix)]
    if let Some(path) = &socket {
        match socket::open(path).await {
            Ok(listener) => drop(tokio::spawn(socket::listen(app.clone(), listener))),
            Err(e) if forever => eprintln!("no socket at {}: {e}", path.display()),
            Err(e) => return Err(e.into()),
        }
    }
    if let Some(listener) = listener {
        let app = app.clone();
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                let app = app.clone();
                tokio::spawn(async move { let _ = http::serve(app, stream).await; });
            }
        });
    }
    if let Some(door) = &app.door {
        use std::io::IsTerminal;
        if std::io::stdout().is_terminal() {
            println!("WhatsApp API at {}\nLeave this open. Ctrl+C ends it.", door.url());
            if !folder.join("list.json").exists() {
                if let Some(page) = app.page() {
                    println!("Log in: {page}\nOr, in another terminal: {} login", env!("CARGO_PKG_NAME"));
                    browse(&page);
                }
            }
        }
    }
    let ended = connect(&app, forever).await;
    #[cfg(unix)]
    if let Some(path) = &socket {
        let _ = std::fs::remove_file(path);
    }
    ended
}

/// Keeps the account connected. With `forever`, a login that nobody made waits for the next one; without, the program ends.
async fn connect(app: &Arc<App>, forever: bool) -> Result<(), Failed> {
    let stop = stopped();
    tokio::pin!(stop);
    loop {
        let database = app.folder.join("session.db");
        let handler = app.clone();
        let bot = Bot::builder()
            .with_backend(SqliteStore::open(database.to_str().ok_or("the folder has an invalid name")?).await?)
            // In order, or a message could come before the name of who sent it.
            .with_event_delivery(EventDelivery::BoundedConcurrent { capacity: 256, max_concurrency: 1 })
            // Someone playing is not "online": the phone goes on ringing and notifying.
            .with_presence_policy(PresencePolicy::Manual)
            .on_event(move |event, client| handler.clone().event(event, client))
            .build()
            .await?;
        let client = bot.client();
        app.state().again = false;
        app.set_client(Some(client.clone()));
        let mut running = bot.spawn();
        let (quit, ended) = tokio::select! {
            () = &mut stop => (true, false),
            () = app.turn.notified() => (false, false),
            // It gave up, as when nobody reads the code.
            _ = &mut running => (false, true),
        };
        if quit {
            if let Ok(call) = app.open_call() {
                call.terminate().await;
            }
        }
        if !ended {
            let _ = running.shutdown().await;
        }
        app.save_if_known();
        if quit {
            return Ok(());
        }
        // The answer to `logout` is still on its way.
        tokio::time::sleep(Duration::from_millis(300)).await;
        let known = client.pn().is_some();
        drop(client);
        if app.state().status == "logged_out" {
            app.set_client(None);
            tokio::time::sleep(Duration::from_millis(500)).await;
            if !forget_in(&app.folder) || !forever {
                return Ok(());
            }
            let store = store::Store::open(&app.folder)?;
            app.state().store = store;
        } else if app.state().again {
            continue;
        } else if !forever {
            return Ok(());
        } else if known {
            app.set("offline", None);
            tokio::select! {
                () = &mut stop => return Ok(()),
                () = tokio::time::sleep(Duration::from_secs(5)) => continue,
            }
        } else {
            app.set("expired", None);
        }
        while !app.state().again {
            tokio::select! {
                () = &mut stop => return Ok(()),
                () = app.turn.notified() => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_who_wrote_it_corrects_a_message() {
        let folder = std::env::temp_dir().join(format!("unofficial-whatsapp-api-app-{}", std::process::id()));
        let state = State::new(store::Store::open(&folder).unwrap(), "online");
        let door = Some(http::Door { port: 1, token: "x".into() });
        let app = App { state: Mutex::new(state), client: Mutex::new(None), turn: Notify::new(), door, events: broadcast::channel(4).0, heard: broadcast::channel(64).0, seen: broadcast::channel(64).0, #[cfg(feature = "ffmpeg")] camera: tokio::sync::watch::channel(None).0, folder: folder.clone() };
        let page = app.page().unwrap();
        let key = page.split('#').nth(1).unwrap();
        assert!(!app.use_ticket("other") && app.use_ticket(key) && !app.use_ticket(key), "a key serves once");
        let (chat, ana, bia) = ("1@s.whatsapp.net", "1@s.whatsapp.net", "2@s.whatsapp.net");
        app.keep(chat, json!({"id": "A", "from": ana, "mine": false, "when": 1, "text": "oi", "raw": ""}), true);
        app.join("7@lid", ana);
        let text = || app.state().store.message(chat, "A").unwrap();
        let mut key = wa::MessageKey::default();
        key.id = Some("A".into());
        let mut edit = wa::message::ProtocolMessage::default();
        edit.key = Some(key.clone()).into();
        let mut new = wa::Message::default();
        new.conversation = Some("olá".into());
        edit.edited_message = Some(new).into();
        app.corrected(chat, bia, false, false, &edit);
        app.corrected(chat, "", true, false, &edit);
        assert_eq!(text()["text"], "oi");
        app.corrected(chat, "7@lid", false, false, &edit);
        assert_eq!((&text()["text"], &text()["edited"]), (&json!("olá"), &json!(true)));
        let mut revoke = wa::message::ProtocolMessage::default();
        revoke.key = Some(key).into();
        revoke.r#type = Some(wa::message::protocol_message::Type::REVOKE);
        app.corrected(chat, bia, false, false, &revoke);
        assert_ne!(text()["deleted"], true);
        app.corrected(chat, bia, false, true, &revoke);
        assert!(text()["deleted"] == true && text()["raw"].is_null());

        let seen = app.changes(0);
        assert_eq!((seen["last"].as_u64(), seen["lost"].as_bool(), seen["events"].as_array().unwrap().len()), (Some(3), Some(false), 3));
        assert!(!seen.to_string().contains("raw"), "what is told has no protocol in it");
        assert_eq!(app.changes(99)["lost"], true, "the program started again");
        std::fs::write(folder.join("mine.txt"), "of the person").unwrap();
        assert!(forget_in(&folder) && !folder.join(LEFT).exists());
        assert!(!folder.join("chats").exists() && folder.join("mine.txt").exists(), "leaving takes only what is ours");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn describes_and_keeps_messages() {
        let mut message = wa::Message::default();
        assert_eq!(media::describe(&message), None);
        message.conversation = Some("oi".into());
        assert_eq!(media::describe(&message), Some(json!({"kind": "text", "text": "oi"})));
        assert_eq!(unpack(&json!({"raw": pack(&message)})).unwrap().conversation.as_deref(), Some("oi"));
        assert!(unpack(&json!({"raw": "zz"})).is_none() && unpack(&json!({})).is_none());
        let mut photo = wa::message::ImageMessage::default();
        photo.caption = Some("praia".into());
        let mut message = wa::Message::default();
        message.image_message = Some(photo).into();
        let shown = media::describe(&message).unwrap();
        assert_eq!((&shown["kind"], &shown["text"]), (&json!("image"), &json!("praia")));
    }
}
