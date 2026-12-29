//! Files of a message: what is received is kept in a folder, and what is sent is made ready for a phone.
//! All of it is done here, with no other program; built with `ffmpeg`, videos are made better.

use crate::{Answer, Problem, bad, failed};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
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
    let good = !name.is_empty() && !name.starts_with('.') && name.len() < 200 && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) && !name.contains(char::is_control);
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

/// Changes the rate of a sound, one sample at a time: going down, each is the mean of those it stands for; going up, it lies between two.
pub struct Rate {
    step: f64,
    at: f64,
    last: f32,
    sum: f32,
    count: f32,
}

impl Rate {
    pub fn new(from: u32, to: u32) -> Self {
        Self { step: f64::from(to) / f64::from(from.max(1)), at: 0.0, last: 0.0, sum: 0.0, count: 0.0 }
    }
    pub fn feed(&mut self, sample: f32, mut give: impl FnMut(f32)) {
        if self.step <= 1.0 {
            self.sum += sample;
            self.count += 1.0;
            self.at += self.step;
            if self.at >= 1.0 {
                self.at -= 1.0;
                give(self.sum / self.count);
                (self.sum, self.count) = (0.0, 0.0);
            }
        } else {
            while self.at < 1.0 {
                give(self.last + (sample - self.last) * self.at as f32);
                self.at += 1.0 / self.step;
            }
            self.at -= 1.0;
            self.last = sample;
        }
    }
}

/// Reads any known sound, as one channel, and gives each sample with its rate.
fn listen(path: &Path, mut give: impl FnMut(f32, u32)) -> Option<()> {
    use symphonia::core::{codecs::audio::AudioDecoderOptions, errors::Error, formats::{FormatOptions, TrackType, probe::Hint}, io::MediaSourceStream, meta::MetadataOptions};
    let stream = MediaSourceStream::new(Box::new(std::fs::File::open(path).ok()?), Default::default());
    let mut hint = Hint::new();
    if let Some(end) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(end);
    }
    let mut format = symphonia::default::get_probe().probe(&hint, stream, FormatOptions::default(), MetadataOptions::default()).ok()?;
    let track = format.default_track(TrackType::Audio)?;
    let id = track.id;
    let mut decoder = symphonia::default::get_codecs().make_audio_decoder(track.codec_params.as_ref()?.audio()?, &AudioDecoderOptions::default()).ok()?;
    let (mut samples, mut any) = (Vec::<f32>::new(), false);
    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id != id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(sound) => {
                let (channels, rate) = (sound.spec().channels().count().max(1), sound.spec().rate());
                samples.resize(sound.samples_interleaved(), 0.0);
                sound.copy_to_slice_interleaved(&mut samples);
                for one in samples.chunks(channels) {
                    give(one.iter().sum::<f32>() / channels as f32, rate);
                }
                any = true;
            }
            Err(Error::DecodeError(_)) => {}
            Err(_) => break,
        }
    }
    any.then_some(())
}

/// To the nearest, and never zero.
fn seconds(samples: u64) -> u32 {
    ((samples + 24000) / 48000).max(1) as u32
}

/// Ogg with Opus in one channel, as WhatsApp records a voice message, and how many seconds it has.
fn voice(path: &Path) -> Option<(Vec<u8>, u32)> {
    use ogg::writing::{PacketWriteEndInfo, PacketWriter};
    /// 20 ms at the rate Opus works in.
    const PIECE: usize = 960;
    let mut encoder = opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Audio).ok()?;
    encoder.set_bitrate(opus::Bitrate::Bits(32000)).ok()?;
    let skip = encoder.get_lookahead().ok()? as u64;
    let mut head = b"OpusHead\x01\x01".to_vec();
    head.extend((skip as u16).to_le_bytes());
    head.extend(48000u32.to_le_bytes());
    head.extend([0, 0, 0]);
    let name = env!("CARGO_PKG_NAME").as_bytes();
    let mut tags = b"OpusTags".to_vec();
    tags.extend((name.len() as u32).to_le_bytes());
    tags.extend(name);
    tags.extend([0; 4]);
    let mut writer = PacketWriter::new(Vec::new());
    writer.write_packet(head, 1, PacketWriteEndInfo::EndPage, 0).ok()?;
    writer.write_packet(tags, 1, PacketWriteEndInfo::EndPage, 0).ok()?;
    let (mut waiting, mut rate, mut total) = (Vec::with_capacity(PIECE), None, 0u64);
    // One is kept back: the last has to be marked as such.
    let mut held: Option<(Vec<u8>, u64)> = None;
    let mut good = true;
    let mut piece = |waiting: &mut Vec<f32>, total: u64| {
        match encoder.encode_vec_float(waiting, 4000) {
            Ok(packet) => {
                if let Some((packet, at)) = held.replace((packet, total + skip)) {
                    good &= writer.write_packet(packet, 1, PacketWriteEndInfo::NormalPacket, at).is_ok();
                }
            }
            Err(_) => good = false,
        }
        waiting.clear();
    };
    listen(path, |sample, from| {
        rate.get_or_insert_with(|| Rate::new(from, 48000)).feed(sample, |s| {
            waiting.push(s);
            total += 1;
            if waiting.len() == PIECE {
                piece(&mut waiting, total);
            }
        });
    })?;
    // The end, and what the encoder still holds.
    for _ in 0..2 {
        waiting.resize(PIECE, 0.0);
        piece(&mut waiting, total);
    }
    let (packet, at) = held?;
    writer.write_packet(packet, 1, PacketWriteEndInfo::EndStream, at).ok()?;
    good.then(|| (writer.into_inner(), seconds(total)))
}

/// The seconds of an Ogg with Opus, told by its last page. None when it is something else.
fn opus_seconds(bytes: &[u8]) -> Option<u32> {
    if !bytes.starts_with(b"OggS") || !bytes[..bytes.len().min(200)].windows(8).any(|w| w == b"OpusHead") {
        return None;
    }
    let last = bytes.windows(4).rposition(|w| w == b"OggS")?;
    let samples = u64::from_le_bytes(bytes.get(last + 6..last + 14)?.try_into().ok()?);
    Some(seconds(samples))
}

/// What an MP4 says of itself: width, height and seconds. None when a phone would not play it.
fn mp4(bytes: &[u8]) -> Option<(u32, u32, u32)> {
    fn find<'a>(mut bytes: &'a [u8], name: &[u8; 4]) -> Vec<&'a [u8]> {
        let mut found = Vec::new();
        while bytes.len() >= 8 {
            let short = u32::from_be_bytes(bytes[..4].try_into().expect("four")) as usize;
            let (start, size) = match short {
                0 => (8, bytes.len()),
                1 if bytes.len() >= 16 => (16, u64::from_be_bytes(bytes[8..16].try_into().expect("eight")).try_into().unwrap_or(usize::MAX)),
                _ => (8, short),
            };
            if size < start || size > bytes.len() {
                break;
            }
            if &bytes[4..8] == name {
                found.push(&bytes[start..size]);
            }
            bytes = &bytes[size..];
        }
        found
    }
    let number = |b: &[u8], at: usize| Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?));
    let movie = *find(bytes, b"moov").first()?;
    let head = *find(movie, b"mvhd").first()?;
    let (scale, length) = if *head.first()? == 1 { (number(head, 20)?, (u64::from(number(head, 24)?) << 32) | u64::from(number(head, 28)?)) } else { (number(head, 12)?, u64::from(number(head, 16)?)) };
    for track in find(movie, b"trak") {
        let inside = [b"mdia", b"minf", b"stbl", b"stsd"].iter().try_fold(track, |b, name| find(b, name).first().copied());
        let codec = inside.and_then(|b| b.get(12..16));
        if matches!(codec, Some(b"avc1" | b"avc3")) {
            let size = *find(track, b"tkhd").first()?;
            let side = |back: usize| size.len().checked_sub(back).and_then(|at| number(size, at)).map(|v| v >> 16);
            return Some((side(8)?, side(4)?, length.div_ceil(u64::from(scale.max(1))) as u32));
        }
    }
    None
}

fn jpeg(picture: &image::DynamicImage, quality: u8) -> Option<Vec<u8>> {
    // JPEG has no transparency: white takes its place.
    let mut flat = picture.to_rgba8();
    for p in flat.pixels_mut() {
        let a = u32::from(p[3]);
        for c in 0..3 {
            p[c] = ((u32::from(p[c]) * a + 255 * (255 - a)) / 255) as u8;
        }
    }
    let mut made = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut made, quality);
    image::DynamicImage::from(flat).to_rgb8().write_with_encoder(encoder).ok()?;
    Some(made)
}

fn picture(path: &Path) -> Result<image::DynamicImage, Problem> {
    let opened = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).ok().and_then(|r| r.decode().ok());
    opened.ok_or_else(|| bad("Esta imagem não abre"))
}

/// Seen at once in the chat, before the file is brought.
fn small(picture: &image::DynamicImage) -> Option<Vec<u8>> {
    jpeg(&picture.thumbnail(72, 720), 60)
}

/// 512 by 512 with a transparent edge. WhatsApp wants up to 100 KB: shades are taken out until it fits.
fn sticker(picture: &image::DynamicImage) -> Option<Vec<u8>> {
    let small = picture.resize(512, 512, image::imageops::FilterType::Lanczos3).to_rgba8();
    let mut whole = image::RgbaImage::new(512, 512);
    image::imageops::overlay(&mut whole, &small, i64::from(512 - small.width()) / 2, i64::from(512 - small.height()) / 2);
    let mut made = Vec::new();
    for bits in 0..8 {
        whole.pixels_mut().for_each(|p| p.0.iter_mut().take(3).for_each(|c| *c = *c >> bits << bits));
        made.clear();
        image::codecs::webp::WebPEncoder::new_lossless(&mut made).encode(&whole, 512, 512, image::ExtendedColorType::Rgba8).ok()?;
        if made.len() <= 100 << 10 {
            break;
        }
    }
    Some(made)
}

/// A file as a phone takes it.
struct Ready {
    kind: &'static str,
    bytes: Vec<u8>,
    media: MediaType,
    mime: &'static str,
    width: u32,
    height: u32,
    seconds: u32,
    thumbnail: Option<Vec<u8>>,
}

/// Makes a file ready. `kind` is `image`, `video`, `gif`, `audio`, `voice`, `sticker` or `document`; empty goes by the name.
async fn ready(path: &Path, kind: &str) -> Result<Ready, Problem> {
    let size = std::fs::metadata(path).map_err(failed)?.len();
    if size == 0 || size > LARGEST {
        return Err(bad("O arquivo está vazio ou passa de 100 MB"));
    }
    let end = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let kind = match (kind, end.as_str()) {
        ("", "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp") | ("image", _) => "image",
        ("", "mp4" | "mkv" | "webm" | "mov") | ("video", _) => "video",
        ("", "mp3" | "ogg" | "opus" | "m4a" | "wav" | "flac") | ("audio", _) => "audio",
        ("" | "document", _) => "document",
        ("gif", _) => "gif",
        ("voice", _) => "voice",
        ("sticker", _) => "sticker",
        _ => return Err(bad("Tipo de arquivo desconhecido")),
    };
    // Opening a large picture or sound takes a moment: the other requests do not wait for it.
    let (owned, name) = (path.to_path_buf(), end.clone());
    let made = tokio::task::spawn_blocking(move || prepare(&owned, kind, &name)).await.map_err(failed)??;
    #[cfg(feature = "ffmpeg")]
    let made = if matches!(kind, "video" | "gif") { better(path, kind, made).await } else { made };
    Ok(made)
}

/// A video as a phone plays it, and its first picture. What `ffmpeg` cannot do stays as it was.
#[cfg(feature = "ffmpeg")]
async fn better(path: &Path, kind: &'static str, mut made: Ready) -> Ready {
    if made.kind == "document" {
        let bytes = ffmpeg(path, &["-c:v", "libx264", "-preset", "veryfast", "-crf", "26", "-pix_fmt", "yuv420p", "-vf", "scale='trunc(min(1280,iw)/2)*2':-2", "-c:a", "aac", "-movflags", "+faststart", "-f", "mp4"]).await;
        let Some((bytes, (width, height, seconds))) = bytes.and_then(|b| mp4(&b).map(|measures| (b, measures))) else { return made };
        made = Ready { kind, bytes, media: MediaType::Video, mime: "video/mp4", width, height, seconds, thumbnail: None };
    }
    made.thumbnail = ffmpeg(path, &["-frames:v", "1", "-vf", "scale=72:-2", "-c:v", "mjpeg", "-q:v", "8", "-f", "image2pipe"]).await;
    made
}

#[cfg(feature = "ffmpeg")]
async fn ffmpeg(from: &Path, args: &[&str]) -> Option<Vec<u8>> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    // A file, and not a pipe: MP4 has its index written at the end and then moved to the beginning.
    let made = std::env::temp_dir().join(format!("unofficial-whatsapp-api-{}-{}", std::process::id(), NUMBER.fetch_add(1, Ordering::Relaxed)));
    let run = tokio::process::Command::new(crate::tools::ffmpeg()).args(["-nostdin", "-y", "-v", "error", "-i"]).arg(from).args(args).arg(&made).kill_on_drop(true).status();
    let ended = tokio::time::timeout(std::time::Duration::from_secs(600), run).await;
    let bytes = std::fs::read(&made).ok().filter(|b| !b.is_empty());
    let _ = std::fs::remove_file(&made);
    if matches!(ended, Ok(Ok(status)) if status.success()) { bytes } else { None }
}

fn prepare(path: &Path, kind: &'static str, end: &str) -> Result<Ready, Problem> {
    let whole = || std::fs::read(path).map_err(failed);
    let base = |bytes, media, mime| Ready { kind, bytes, media, mime, width: 0, height: 0, seconds: 0, thumbnail: None };
    let need = || bad("Este áudio não abre");
    Ok(match kind {
        "image" => {
            let open = picture(path)?;
            let bytes = whole()?;
            let bytes = if bytes.starts_with(b"\xff\xd8") { bytes } else { jpeg(&open, 90).ok_or_else(|| bad("Esta imagem não abre"))? };
            Ready { width: open.width(), height: open.height(), thumbnail: small(&open), ..base(bytes, MediaType::Image, "image/jpeg") }
        }
        "sticker" => Ready { width: 512, height: 512, ..base(sticker(&picture(path)?).ok_or_else(|| bad("Esta imagem não abre"))?, MediaType::Sticker, "image/webp") },
        "video" | "gif" => {
            let bytes = whole()?;
            let Some((width, height, seconds)) = mp4(&bytes) else {
                // No phone plays it in the chat: it goes whole, to be opened by a player.
                return Ok(Ready { kind: "document", ..base(bytes, MediaType::Document, "application/octet-stream") });
            };
            Ready { width, height, seconds, ..base(bytes, MediaType::Video, "video/mp4") }
        }
        "voice" | "audio" => {
            let bytes = whole()?;
            if let Some(seconds) = opus_seconds(&bytes) {
                return Ok(Ready { seconds, ..base(bytes, MediaType::Audio, "audio/ogg; codecs=opus") });
            }
            let own = match end {
                "mp3" => Some("audio/mpeg"),
                "m4a" => Some("audio/mp4"),
                _ => None,
            };
            if let (Some(mime), "audio") = (own, kind) {
                let mut seconds = 0.0;
                listen(path, |_, rate| seconds += 1.0 / f64::from(rate)).ok_or_else(need)?;
                return Ok(Ready { seconds: seconds.ceil() as u32, ..base(bytes, MediaType::Audio, mime) });
            }
            let (bytes, seconds) = voice(path).ok_or_else(need)?;
            Ready { seconds, ..base(bytes, MediaType::Audio, "audio/ogg; codecs=opus") }
        }
        _ => base(whole()?, MediaType::Document, if end == "pdf" { "application/pdf" } else { "application/octet-stream" }),
    })
}

/// Builds the message of a file, after sending it.
pub async fn build(client: &Client, path: &Path, kind: &str, caption: &str, view_once: bool) -> Result<wa::Message, Problem> {
    let Ready { kind, bytes, media, mime, width, height, seconds, thumbnail } = ready(path, kind).await?;
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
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
    let path = path.to_path_buf();
    let made = tokio::task::spawn_blocking(move || Ok(jpeg(&picture(&path)?.resize_to_fill(640, 640, image::imageops::FilterType::Lanczos3), 85)));
    made.await.map_err(failed)??.ok_or_else(|| bad("Esta imagem não abre"))
}

/// A picture small enough to be given to an AI, in PNG or JPEG.
pub fn preview(path: &Path) -> Option<Vec<u8>> {
    let open = picture(path).ok()?;
    jpeg(&if open.width().max(open.height()) > 1024 { open.resize(1024, 1024, image::imageops::FilterType::Triangle) } else { open }, 80)
}

/// Where a file of a request is: a name of the folder, or a whole path of this PC.
pub fn find(folder: &Path, name: &str) -> Result<PathBuf, Problem> {
    let path = if Path::new(name).is_absolute() { PathBuf::from(name) } else { folder.join(plain(name).ok_or_else(|| bad("Nome de arquivo inválido"))?) };
    path.is_file().then_some(path).ok_or(("not_found", "Este arquivo não existe".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One second of a tone, in a WAV of two channels.
    fn wav() -> Vec<u8> {
        let samples: Vec<u8> = (0..44100).flat_map(|i| { let s = ((f64::from(i) * 0.0627).sin() * 9000.0) as i16; [s, s] }).flat_map(i16::to_le_bytes).collect();
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + samples.len() as u32).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        wav.extend(44100u32.to_le_bytes());
        wav.extend((44100u32 * 4).to_le_bytes());
        wav.extend(b"\x04\0\x10\0data");
        wav.extend((samples.len() as u32).to_le_bytes());
        wav.extend(samples);
        wav
    }

    fn boxed(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&(8 + body.len() as u32).to_be_bytes()[..], name, body].concat()
    }

    /// The parts of an MP4 that are read here, with nothing to play in it.
    fn film(codec: &[u8; 4]) -> Vec<u8> {
        let mut mvhd = vec![0; 100];
        mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
        mvhd[16..20].copy_from_slice(&1500u32.to_be_bytes());
        let mut tkhd = vec![0; 84];
        tkhd[76..80].copy_from_slice(&(640u32 << 16).to_be_bytes());
        tkhd[80..84].copy_from_slice(&(360u32 << 16).to_be_bytes());
        let stsd = boxed(b"stsd", &[&[0, 0, 0, 0, 0, 0, 0, 1][..], &boxed(codec, &[0; 8])].concat());
        let media = boxed(b"mdia", &boxed(b"minf", &boxed(b"stbl", &stsd)));
        let track = boxed(b"trak", &[boxed(b"tkhd", &tkhd), media].concat());
        [boxed(b"ftyp", b"isom"), boxed(b"moov", &[boxed(b"mvhd", &mvhd), track].concat())].concat()
    }

    #[test]
    fn makes_files_ready_for_a_phone() {
        let folder = std::env::temp_dir().join(format!("unofficial-whatsapp-api-media-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        image::RgbaImage::from_fn(640, 480, |x, y| image::Rgba([x as u8, y as u8, (x * y) as u8, 255])).save(folder.join("a.png")).unwrap();
        std::fs::write(folder.join("a.wav"), wav()).unwrap();
        std::fs::write(folder.join("a.mp4"), film(b"avc1")).unwrap();
        std::fs::write(folder.join("b.mp4"), film(b"hvc1")).unwrap();
        std::fs::write(folder.join("a.txt"), "oi").unwrap();
        for (name, asked, kind, mime, at, mark, measures) in [
            ("a.png", "", "image", "image/jpeg", 0, &b"\xff\xd8"[..], (640, 480, 0)),
            ("a.png", "sticker", "sticker", "image/webp", 8, b"WEBP", (512, 512, 0)),
            ("a.mp4", "", "video", "video/mp4", 4, b"ftyp", (640, 360, 2)),
            ("a.wav", "voice", "voice", "audio/ogg; codecs=opus", 0, b"OggS", (0, 0, 1)),
            ("a.wav", "", "audio", "audio/ogg; codecs=opus", 0, b"OggS", (0, 0, 1)),
            ("b.mp4", "", "document", "application/octet-stream", 4, b"ftyp", (0, 0, 0)),
            ("a.txt", "", "document", "application/octet-stream", 0, b"oi", (0, 0, 0)),
        ] {
            let made = runtime.block_on(ready(&folder.join(name), asked)).unwrap_or_else(|e| panic!("{name} {kind}: {e:?}"));
            assert_eq!((made.kind, made.mime), (kind, mime));
            assert_eq!((made.width, made.height, made.seconds), measures, "{name} {kind}");
            assert!(made.bytes[at..].starts_with(mark), "{name} {kind}");
            assert!(kind != "sticker" || made.bytes.len() <= 100 << 10, "a sticker of {} bytes", made.bytes.len());
            assert_eq!(made.thumbnail.is_some(), kind == "image");
        }
        // What is made is taken as it is the next time.
        let (made, _) = voice(&folder.join("a.wav")).unwrap();
        assert_eq!(opus_seconds(&made), Some(1));
        assert!(made.len() > 2000, "there is sound in it: {}", made.len());
        assert!(mp4(&film(b"hvc1")).is_none() && mp4(b"\0\0\0\x01moov").is_none() && mp4(b"").is_none());
        assert_eq!(&runtime.block_on(portrait(&folder.join("a.png"))).unwrap()[..2], b"\xff\xd8");
        for (name, kind) in [("a.txt", "image"), ("a.txt", "voice"), ("a.txt", "other")] {
            assert!(runtime.block_on(ready(&folder.join(name), kind)).is_err());
        }
        assert!(find(&folder, "a.png").is_ok() && find(&folder, "../a.png").is_err() && find(&folder, "b.png").is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(feature = "ffmpeg")]
    #[test]
    fn ffmpeg_makes_a_video_better() {
        let path = std::env::temp_dir().join(format!("unofficial-whatsapp-api-better-{}.gif", std::process::id()));
        let made = std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=s=64x48:r=5:d=2"]).arg(&path).status();
        if made.is_err() {
            return eprintln!("no ffmpeg here");
        }
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let made = runtime.block_on(ready(&path, "gif")).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!((made.kind, made.mime, made.width, made.height, made.seconds), ("gif", "video/mp4", 64, 48, 2));
        assert!(made.thumbnail.unwrap().starts_with(b"\xff\xd8"));
    }

    #[test]
    fn changes_the_rate_of_a_sound() {
        for (from, to) in [(44100, 48000), (48000, 16000), (16000, 44100), (48000, 48000)] {
            let (mut rate, mut made) = (Rate::new(from, to), Vec::new());
            (0..from).for_each(|_| rate.feed(0.5, |s| made.push(s)));
            assert!(made.len().abs_diff(to as usize) <= 2, "{from} to {to}: {}", made.len());
            assert!(made[4..].iter().all(|s| (s - 0.5).abs() < 0.001));
        }
    }
}
