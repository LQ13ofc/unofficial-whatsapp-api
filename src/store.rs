//! Chats and messages on disk. Only the list of chats stays in memory; messages are read when a chat is opened.

use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Messages kept for each chat. The phone keeps the rest.
const KEPT: usize = 300;

#[derive(Default, Clone)]
pub struct Chat {
    pub last: String,
    pub when: i64,
    pub unread: u32,
    pub archived: bool,
    pub pinned: bool,
    /// Until when, in seconds; -1 is always.
    pub muted: i64,
}

impl Chat {
    pub fn to_json(&self) -> Value {
        json!({"last": self.last, "when": self.when, "unread": self.unread, "archived": self.archived, "pinned": self.pinned, "muted": self.muted})
    }
}

/// The phone gives milliseconds or seconds, and a negative for always.
pub fn muted_until(until: i64) -> i64 {
    match until {
        ..0 => -1,
        // Past the year 5000 in seconds: milliseconds.
        100_000_000_000.. => until / 1000,
        _ => until,
    }
}

/// Puts the fields of `change` over `value`; null takes one out.
fn merge(value: &mut Value, change: &Value) {
    let (Some(into), Some(fields)) = (value.as_object_mut(), change.as_object()) else {
        *value = change.clone();
        return;
    };
    for (key, field) in fields {
        match field {
            Value::Null => {
                into.remove(key);
            }
            Value::Object(_) => merge(into.entry(key).or_insert_with(|| json!({})), field),
            _ => {
                into.insert(key.clone(), field.clone());
            }
        }
    }
}

pub struct Store {
    folder: PathBuf,
    pub chats: BTreeMap<String, Chat>,
    pub names: BTreeMap<String, String>,
    /// Who is in the address book. `names` also has strangers of the groups.
    pub contacts: BTreeSet<String>,
    /// A person has two ids, the hidden one (`@lid`) and the phone: hidden to phone, so that they are one chat.
    same: BTreeMap<String, String>,
}

impl Store {
    pub fn open(folder: &Path) -> io::Result<Self> {
        fs::create_dir_all(folder.join("chats"))?;
        let saved: Value = match fs::read(folder.join("list.json")) {
            Ok(text) => serde_json::from_slice(&text).unwrap_or_default(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Value::Null,
            Err(e) => return Err(e),
        };
        let mut store = Self { folder: folder.into(), chats: BTreeMap::new(), names: BTreeMap::new(), contacts: BTreeSet::new(), same: BTreeMap::new() };
        for (id, chat) in saved["chats"].as_object().into_iter().flatten() {
            let last = chat["last"].as_str().unwrap_or_default().into();
            let unread = chat["unread"].as_u64().unwrap_or_default() as u32;
            let (archived, pinned) = (chat["archived"] == true, chat["pinned"] == true);
            let (when, muted) = (chat["when"].as_i64().unwrap_or_default(), chat["muted"].as_i64().unwrap_or_default());
            store.chats.insert(id.clone(), Chat { last, when, unread, archived, pinned, muted });
        }
        for (id, name) in saved["names"].as_object().into_iter().flatten() {
            store.names.insert(id.clone(), name.as_str().unwrap_or_default().into());
        }
        store.contacts = saved["contacts"].as_array().into_iter().flatten().filter_map(|c| c.as_str().map(String::from)).collect();
        for (hidden, phone) in saved["same"].as_object().into_iter().flatten() {
            store.same.insert(hidden.clone(), phone.as_str().unwrap_or_default().into());
        }
        Ok(store)
    }

    /// Written aside and renamed, so a power cut leaves the old list or the new one.
    pub fn save(&self) -> io::Result<()> {
        let chats: BTreeMap<_, _> =
            self.chats.iter().map(|(id, c)| (id, c.to_json())).collect();
        self.write("list.json".as_ref(), json!({"chats": chats, "names": self.names, "contacts": self.contacts, "same": self.same}).to_string().as_bytes())
    }

    fn write(&self, name: &Path, text: &[u8]) -> io::Result<()> {
        let new = self.folder.join("new");
        fs::write(&new, text)?;
        fs::rename(new, self.folder.join(name))
    }

    /// The one id a chat is kept under.
    pub fn key(&self, id: &str) -> String {
        self.same.get(id).cloned().unwrap_or_else(|| id.into())
    }

    /// Learns that two ids are the same person, and joins their chats.
    pub fn join(&mut self, hidden: &str, phone: &str) -> io::Result<()> {
        if self.same.get(hidden).is_some_and(|p| p == phone) {
            return Ok(());
        }
        let moved = self.messages(hidden, usize::MAX);
        let old = self.chats.remove(hidden);
        let file = self.folder.join(Self::file(&self.key(hidden)));
        self.same.insert(hidden.into(), phone.into());
        if let Some(name) = self.names.get(hidden).cloned() {
            self.names.entry(phone.into()).or_insert(name);
        }
        let Some(old) = old else { return Ok(()) };
        for message in &moved {
            self.add(phone, message, false)?;
        }
        let entry = self.chats.entry(phone.into()).or_default();
        entry.unread += old.unread;
        entry.archived |= old.archived;
        entry.pinned |= old.pinned;
        if old.when > entry.when {
            (entry.when, entry.last) = (old.when, old.last);
        }
        match fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    fn file(id: &str) -> PathBuf {
        // The id comes from the network: nothing in it may leave the folder.
        let safe: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || "@.-_".contains(c) { c } else { '_' }).collect();
        Path::new("chats").join(safe + ".jsonl")
    }

    /// Adds one message; false when it was already there.
    pub fn add(&mut self, chat: &str, message: &Value, unread: bool) -> io::Result<bool> {
        let chat = &self.key(chat);
        let mut all = self.messages(chat, usize::MAX);
        if all.iter().any(|m| m["id"] == message["id"]) {
            return Ok(false);
        }
        if all.len() >= 2 * KEPT {
            all.drain(..all.len() - KEPT);
            let text: String = all.iter().map(|m| format!("{m}\n")).collect();
            self.write(&Self::file(chat), text.as_bytes())?;
        }
        self.append(chat, message)?;
        let when = message["when"].as_i64().unwrap_or_default();
        let entry = self.chats.entry(chat.clone()).or_default();
        if when >= entry.when {
            entry.when = when;
            entry.last = message["text"].as_str().unwrap_or_default().chars().take(80).collect();
        }
        entry.unread += u32::from(unread);
        Ok(true)
    }

    fn append(&self, chat: &str, line: &Value) -> io::Result<()> {
        let mut file = fs::OpenOptions::new().append(true).create(true).open(self.folder.join(Self::file(chat)))?;
        file.write_all(format!("{line}\n").as_bytes())
    }

    /// Changes fields of a message: a line at the end of the file, joined to it when read.
    pub fn change(&self, chat: &str, id: &str, set: Value) -> io::Result<()> {
        self.append(&self.key(chat), &json!({"id": id, "set": set}))
    }

    pub fn message(&self, chat: &str, id: &str) -> Option<Value> {
        self.messages(chat, usize::MAX).into_iter().find(|m| m["id"] == id)
    }

    /// Takes the messages of a chat out; `chat` too leaves the list.
    pub fn empty(&mut self, id: &str, chat: bool) -> io::Result<()> {
        let id = &self.key(id);
        if chat {
            self.chats.remove(id);
        } else if let Some(entry) = self.chats.get_mut(id) {
            entry.last.clear();
            entry.unread = 0;
        }
        match fs::remove_file(self.folder.join(Self::file(id))) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// The last messages of a chat, oldest first. A line cut by a power failure is skipped.
    pub fn messages(&self, chat: &str, limit: usize) -> Vec<Value> {
        // Bytes: one broken letter must not hide the whole chat.
        let text = fs::read(self.folder.join(Self::file(&self.key(chat)))).unwrap_or_default();
        let text = String::from_utf8_lossy(&text);
        let mut all: Vec<Value> = Vec::new();
        for line in text.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()) {
            if line["set"].is_null() {
                all.push(line);
            } else if let Some(message) = all.iter_mut().find(|m| m["id"] == line["id"]) {
                merge(message, &line["set"]);
            }
        }
        all.sort_by_key(|m| m["when"].as_i64());
        all.split_off(all.len().saturating_sub(limit))
    }

    pub fn name(&self, id: &str) -> String {
        let key = self.key(id);
        self.names.get(id).or_else(|| self.names.get(&key)).cloned().unwrap_or_else(|| match key.split_once('@') {
            Some((number, "s.whatsapp.net")) => format!("+{number}"),
            _ => key.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_messages_and_trims() {
        let folder = std::env::temp_dir().join(format!("unofficial-whatsapp-api-{}", std::process::id()));
        let mut store = Store::open(&folder).unwrap();
        for i in 0..(2 * KEPT + 5) {
            assert!(store.add("../5511@s.whatsapp.net", &json!({"id": i.to_string(), "when": i, "text": "oi"}), true).unwrap());
        }
        let last = (2 * KEPT + 4).to_string();
        assert!(!store.add("../5511@s.whatsapp.net", &json!({"id": last, "when": 1}), true).unwrap(), "no repeats");
        assert_eq!(store.messages("../5511@s.whatsapp.net", usize::MAX).len(), KEPT + 5);
        assert_eq!(store.messages("../5511@s.whatsapp.net", 1)[0]["id"], json!(last));
        assert_eq!(fs::read_dir(folder.join("chats")).unwrap().count(), 1, "stays in the folder");
        store.save().unwrap();
        let again = Store::open(&folder).unwrap();
        assert_eq!(again.chats["../5511@s.whatsapp.net"].unread as usize, 2 * KEPT + 5);
        assert_eq!(again.name("5511@s.whatsapp.net"), "+5511");
        store.change("a", "1", json!({"text": "cedo"})).unwrap();
        store.add("a", &json!({"id": "1", "when": 1, "text": "oi", "reactions": {}}), false).unwrap();
        store.change("a", "1", json!({"text": "olá", "reactions": {"eu": "👍", "ela": "❤"}})).unwrap();
        store.change("a", "1", json!({"reactions": {"eu": null}})).unwrap();
        let changed = store.message("a", "1").unwrap();
        assert_eq!((&changed["text"], &changed["reactions"]), (&json!("olá"), &json!({"ela": "❤"})));
        store.empty("a", true).unwrap();
        assert!(store.message("a", "1").is_none() && !store.chats.contains_key("a"));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn two_ids_of_a_person_are_one_chat() {
        let folder = std::env::temp_dir().join(format!("unofficial-whatsapp-api-join-{}", std::process::id()));
        let (hidden, phone) = ("7@lid", "55@s.whatsapp.net");
        let mut store = Store::open(&folder).unwrap();
        store.add(hidden, &json!({"id": "A", "when": 1, "text": "a"}), true).unwrap();
        store.add(phone, &json!({"id": "B", "when": 2, "text": "b"}), false).unwrap();
        store.names.insert(hidden.into(), "Ana".into());
        store.contacts.insert(phone.into());
        store.join(hidden, phone).unwrap();
        store.add(hidden, &json!({"id": "C", "when": 3, "text": "c"}), true).unwrap();
        store.change(hidden, "A", json!({"state": "read"})).unwrap();
        store.save().unwrap();
        let store = Store::open(&folder).unwrap();
        let ids: Vec<_> = store.messages(hidden, 9).iter().map(|m| m["id"].clone()).collect();
        assert_eq!(ids, ["A", "B", "C"]);
        assert_eq!(store.message(phone, "A").unwrap()["state"], "read");
        assert_eq!((store.chats.len(), store.chats[phone].unread, store.chats[phone].last.as_str()), (1, 2, "c"));
        assert_eq!((store.name(phone), store.contacts.len()), ("Ana".into(), 1));
        fs::remove_dir_all(folder).unwrap();
    }
}
