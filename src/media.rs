//! Files of a message: what is received is kept in a folder, and what is sent is made ready with ffmpeg.

use crate::{Answer, Problem, bad, failed};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use tokio::process::Command;
use whatsapp_rust::download::{ClientDownloadError, DownloadLimits, MediaType};
use whatsapp_rust::prelude::*;
use whatsapp_rust::{MediaReuploadRequest, MessageRef};
use whatsapp_rust::wacore::media_retry::MediaRetryResult;
use whatsapp_rust::wacore::proto_helpers::MessageExt;
use whatsapp_rust::waproto::{proto, whatsapp as wa};

/// The largest file taken or sent. It passes through memory once, only while it moves.
const LARGEST: u64 = 100 << 20;

/// What a program can know of a message without opening its file. None when it is not for reading.
pub fn describe(message: &wa::Message) -> Option<Value> {
    let base = message.get_base_message();
    let caption = message.get_caption().unwrap_or_default();
    let file = |kind: &str, mime: &Option<String>, size: Option<u64>| json!({"kind": kind, "text": caption, "media": {"mime": mime, "size": size}});
    let mut one = if let Some(text) = message.text_content() {
        json!({"kind": "text", "text": text})
    } else if let Some(m) = base.image_message.as_option() {
        file("image", &m.mimetype, m.file_length)
    } else if let Some(m) = base.video_message.as_option() {
        let mut one = file("video", &m.mimetype, m.file_length);
        one["media"]["seconds"] = m.seconds.into();
        one
    } else if let Some(m) = base.audio_message.as_option() {
        let mut one = file(if m.ptt == Some(true) { "voice" } else { "audio" }, &m.mimetype, m.file_length);
        one["media"]["seconds"] = m.seconds.into();
        one
    } else if let Some(m) = base.sticker_message.as_option() {
        file("sticker", &m.mimetype, m.file_length)
    } else if let Some(m) = base.document_message.as_option() {
        let mut one = file("document", &m.mimetype, m.file_length);
        one["media"]["name"] = m.file_name.clone().into();
        one
    } else if let Some(m) = base.location_message.as_option() {
        json!({"kind": "location", "text": m.name, "latitude": m.degrees_latitude, "longitude": m.degrees_longitude})
    } else if let Some(m) = base.contact_message.as_option() {
        json!({"kind": "contact", "text": m.display_name, "vcard": m.vcard})
    } else if let Some(m) = [&base.poll_creation_message, &base.poll_creation_message_v2, &base.poll_creation_message_v3].iter().find_map(|m| m.as_option()) {
        let options: Vec<_> = m.options.iter().filter_map(|o| o.option_name.clone()).collect();
        json!({"kind": "poll", "text": m.name, "options": options, "max": m.selectable_options_count, "votes": {}})
    } else if let Some(m) = base.event_message.as_option() {
        let place = m.location.as_option().and_then(|l| l.name.clone());
        json!({"kind": "event", "text": m.name, "description": m.description, "start": m.start_time, "end": m.end_time, "place": place, "link": m.join_link, "canceled": m.is_canceled == Some(true)})
    } else {
        return None;
    };
    if let Some(quoted) = message.context_info().filter(|c| c.stanza_id.is_some()) {
        let text = quoted.quoted_message.as_option().and_then(describe).map(|q| q["text"].clone());
        one["reply"] = json!({"id": quoted.stanza_id, "from": quoted.participant, "text": text});
    }
    Some(one)
}

/// A name that stays in the folder of files.
pub fn plain(name: &str) -> Option<&str> {
    let good = !name.is_empty() && !name.starts_with('.') && name.len() < 200 && !name.contains(['/', '\0']);
    good.then_some(name)
}

fn extension(mime: &str) -> &str {
    match mime.split(';').next().unwrap_or_default() {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "video/mp4" => "mp4",
        "audio/ogg" => "ogg",
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "application/pdf" => "pdf",
        _ => "bin",
    }
}

/// Brings the file of a message, once. After some weeks WhatsApp lets go of it, and the phone is asked to send it again.
pub async fn download(client: &Client, folder: &Path, target: &MessageRef<'_>, message: wa::Message) -> Answer {
    let mut base = message.get_base_message().clone();
    macro_rules! bring {
        ($($kind:ident),*) => {
            $(if let Some(m) = base.$kind.as_option_mut() {
                let safe: String = target.id().as_str().chars().filter(char::is_ascii_alphanumeric).collect();
                let name = format!("{safe}.{}", extension(m.mimetype.as_deref().unwrap_or_default()));
                let path = folder.join(&name);
                if !path.exists() {
                    let limits = || DownloadLimits::new(LARGEST, LARGEST);
                    let bytes = match client.download(m, limits()).await {
                        Err(ClientDownloadError::ReferenceRejected(_)) => {
                            let key = m.media_key.as_deref().and_then(|k| k.try_into().ok()).ok_or_else(|| bad("Esta mensagem não tem arquivo"))?;
                            let again = client.media_reupload().request(&MediaReuploadRequest { target: target.clone(), media_key: key }).await.map_err(failed)?;
                            let MediaRetryResult::Success { direct_path, .. } = again else {
                                return Err(("not_found", "O celular não tem mais este arquivo".into()));
                            };
                            m.direct_path = Some(direct_path);
                            m.url = None;
                            client.download(m, limits()).await
                        }
                        other => other,
                    }.map_err(failed)?;
                    std::fs::create_dir_all(folder).map_err(failed)?;
                    let part = folder.join(format!(".{name}"));
                    std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, &path)).map_err(failed)?;
                }
                return Ok(json!({"file": name, "path": path}));
            })*
        };
    }
    bring!(image_message, video_message, audio_message, sticker_message, document_message);
    Err(bad("Esta mensagem não tem arquivo"))
}

async fn ffmpeg(from: &Path, args: &[&str]) -> Option<Vec<u8>> {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    // A file, and not a pipe: MP4 has its index written at the end and then moved to the beginning.
    let made = std::env::temp_dir().join(format!("unofficial-whatsapp-api-{}-{}", std::process::id(), NUMBER.fetch_add(1, Ordering::Relaxed)));
    let run = Command::new("ffmpeg").args(["-nostdin", "-y", "-v", "error", "-i"]).arg(from).args(args).arg(&made).kill_on_drop(true).status();
    let ended = tokio::time::timeout(std::time::Duration::from_secs(120), run).await;
    let bytes = std::fs::read(&made).ok().filter(|b| !b.is_empty());
    let _ = std::fs::remove_file(&made);
    if matches!(ended, Ok(Ok(status)) if status.success()) { bytes } else { None }
}

/// Width, height and seconds.
async fn measures(path: &Path) -> (u32, u32, u32) {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-of", "json", "-show_entries", "stream=width,height:format=duration"]).arg(path).output().await;
    let found: Value = output.ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default();
    let streams = found["streams"].as_array().cloned().unwrap_or_default();
    let side = |key: &str| streams.iter().find_map(|s| s[key].as_u64()).unwrap_or(0) as u32;
    let seconds = found["format"]["duration"].as_str().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    (side("width"), side("height"), seconds.ceil() as u32)
}

/// Makes a file ready for a phone. `kind` is `image`, `video`, `gif`, `audio`, `voice`, `sticker` or `document`; empty goes by the name.
async fn ready<'a>(path: &Path, kind: &'a str) -> Result<(&'a str, Vec<u8>, MediaType, &'static str), Problem> {
    let size = std::fs::metadata(path).map_err(failed)?.len();
    if size == 0 || size > LARGEST {
        return Err(bad("O arquivo está vazio ou passa de 100 MB"));
    }
    let end = path.to_string_lossy().rsplit('.').next().unwrap_or_default().to_lowercase();
    let kind = match (kind, end.as_str()) {
        ("", "jpg" | "jpeg" | "png") => "image",
        ("", "mp4" | "mkv" | "webm" | "mov") => "video",
        ("", "mp3" | "ogg" | "opus" | "m4a" | "wav" | "flac") => "audio",
        ("", _) => "document",
        (kind, _) => kind,
    };
    let need = || ("failed", "O ffmpeg não conseguiu preparar este arquivo".to_string());
    let whole = || std::fs::read(path).map_err(failed);
    let (bytes, media, mime) = match kind {
        "image" if end == "jpg" || end == "jpeg" => (whole()?, MediaType::Image, "image/jpeg"),
        "image" => (ffmpeg(path, &["-frames:v", "1", "-c:v", "mjpeg", "-q:v", "3", "-f", "image2pipe"]).await.ok_or_else(need)?, MediaType::Image, "image/jpeg"),
        "video" | "gif" => {
            // Phones only play H.264 with AAC, and the index comes first.
            let made = ffmpeg(path, &["-c:v", "libx264", "-preset", "veryfast", "-crf", "26", "-pix_fmt", "yuv420p", "-vf", "scale='min(1280,iw)':-2", "-c:a", "aac", "-movflags", "+faststart", "-f", "mp4"]).await;
            (made.ok_or_else(need)?, MediaType::Video, "video/mp4")
        }
        "voice" => (ffmpeg(path, &["-vn", "-ac", "1", "-ar", "48000", "-c:a", "libopus", "-b:a", "32k", "-f", "ogg"]).await.ok_or_else(need)?, MediaType::Audio, "audio/ogg; codecs=opus"),
        "audio" if end == "mp3" => (whole()?, MediaType::Audio, "audio/mpeg"),
        "audio" => (ffmpeg(path, &["-vn", "-c:a", "libmp3lame", "-q:a", "4", "-f", "mp3"]).await.ok_or_else(need)?, MediaType::Audio, "audio/mpeg"),
        "sticker" => (ffmpeg(path, &["-frames:v", "1", "-vf", "scale=512:512:force_original_aspect_ratio=decrease,format=rgba,pad=512:512:-1:-1:color=0x00000000", "-c:v", "libwebp", "-f", "webp"]).await.ok_or_else(need)?, MediaType::Sticker, "image/webp"),
        "document" => (whole()?, MediaType::Document, if end == "pdf" { "application/pdf" } else { "application/octet-stream" }),
        _ => return Err(bad("Tipo de arquivo desconhecido")),
    };
    Ok((kind, bytes, media, mime))
}

/// Builds the message of a file, after sending it.
pub async fn build(client: &Client, path: &Path, kind: &str, caption: &str, view_once: bool) -> Result<wa::Message, Problem> {
    let (kind, bytes, media, mime) = ready(path, kind).await?;
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let (width, height, seconds) = if kind == "document" { (0, 0, 0) } else { measures(path).await };
    let thumbnail = match kind {
        "image" | "video" | "gif" => ffmpeg(path, &["-frames:v", "1", "-vf", "scale=72:-2", "-c:v", "mjpeg", "-q:v", "8", "-f", "image2pipe"]).await,
        _ => None,
    };
    let up = client.upload(bytes, media, Default::default()).await.map_err(failed)?;
    let caption = (!caption.is_empty()).then(|| caption.to_string());
    macro_rules! file {
        ($message:path { $($field:ident : $value:expr),* $(,)? }) => {
            proto!($message {
                url: Some(up.url.clone()),
                direct_path: Some(up.direct_path.clone()),
                media_key: Some(up.media_key.to_vec().into()),
                media_key_timestamp: Some(up.media_key_timestamp),
                file_enc_sha256: Some(up.file_enc_sha256.to_vec().into()),
                file_sha256: Some(up.file_sha256.to_vec().into()),
                file_length: Some(up.file_length),
                mimetype: Some(mime.to_string()),
                $($field: $value,)*
                ..Default::default()
            })
        };
    }
    let mut message = wa::Message::default();
    match kind {
        "image" => message.image_message = Some(file!(wa::message::ImageMessage { caption: caption, width: Some(width), height: Some(height), jpeg_thumbnail: thumbnail.map(Into::into), view_once: Some(view_once) })).into(),
        "video" | "gif" => message.video_message = Some(file!(wa::message::VideoMessage { caption: caption, width: Some(width), height: Some(height), seconds: Some(seconds), gif_playback: Some(kind == "gif"), jpeg_thumbnail: thumbnail.map(Into::into), view_once: Some(view_once) })).into(),
        "voice" | "audio" => message.audio_message = Some(file!(wa::message::AudioMessage { seconds: Some(seconds), ptt: Some(kind == "voice"), view_once: Some(view_once) })).into(),
        "sticker" => message.sticker_message = Some(file!(wa::message::StickerMessage { width: Some(512), height: Some(512) })).into(),
        _ => message.document_message = Some(file!(wa::message::DocumentMessage { caption: caption, title: Some(name.clone()), file_name: Some(name.clone()) })).into(),
    }
    Ok(message)
}

/// A square JPEG of a picture, as a profile asks.
pub async fn portrait(path: &Path) -> Result<Vec<u8>, Problem> {
    let made = ffmpeg(path, &["-frames:v", "1", "-vf", "crop='min(iw,ih)':'min(iw,ih)',scale=640:640", "-c:v", "mjpeg", "-q:v", "4", "-f", "image2pipe"]).await;
    made.ok_or_else(|| failed("Esta imagem não abre"))
}

/// Where a file of a request is: a name of the folder, or a whole path of this PC.
pub fn find(folder: &Path, name: &str) -> Result<PathBuf, Problem> {
    let path = if name.starts_with('/') { PathBuf::from(name) } else { folder.join(plain(name).ok_or_else(|| bad("Nome de arquivo inválido"))?) };
    path.is_file().then_some(path).ok_or(("not_found", "Este arquivo não existe".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_files_ready_for_a_phone() {
        let folder = std::env::temp_dir().join(format!("unofficial-whatsapp-api-media-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let make = |name: &str, args: &[&str]| {
            let done = std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i"]).args(args).arg(folder.join(name)).status();
            matches!(done, Ok(status) if status.success())
        };
        if !make("a.png", &["testsrc=s=64x48", "-frames:v", "1"]) {
            return eprintln!("no ffmpeg here");
        }
        assert!(make("a.mkv", &["testsrc=s=64x48:d=1"]) && make("a.wav", &["sine=d=1"]));
        std::fs::write(folder.join("a.txt"), "oi").unwrap();
        for (name, asked, kind, mime, at, mark) in [
            ("a.png", "", "image", "image/jpeg", 0, &b"\xff\xd8"[..]),
            ("a.png", "sticker", "sticker", "image/webp", 8, b"WEBP"),
            ("a.mkv", "", "video", "video/mp4", 4, b"ftyp"),
            ("a.wav", "voice", "voice", "audio/ogg; codecs=opus", 0, b"OggS"),
            ("a.wav", "", "audio", "audio/mpeg", 0, b"ID3"),
            ("a.txt", "", "document", "application/octet-stream", 0, b"oi"),
        ] {
            let (found, bytes, _, found_mime) = runtime.block_on(ready(&folder.join(name), asked)).unwrap();
            assert_eq!((found, found_mime), (kind, mime));
            assert!(bytes[at..].starts_with(mark), "{name} {kind}");
        }
        let (width, height, seconds) = runtime.block_on(measures(&folder.join("a.mkv")));
        assert_eq!((width, height, seconds), (64, 48, 1));
        assert!(runtime.block_on(ready(&folder.join("a.txt"), "image")).is_err());
        assert!(find(&folder, "a.png").is_ok() && find(&folder, "../a.png").is_err() && find(&folder, "b.png").is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
