//! The sound and the picture of a call as they are, for the program of the person: this one opens no camera and no window.
//! Sound is PCM of 16 bits, little-endian, 16000 Hz, one channel. The picture is H.264 as a stream (Annex B).

use crate::{Problem, failed};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;
use whatsapp_rust::async_channel::{Receiver, Sender, bounded};
use whatsapp_rust::voip::audio::WA_FRAME_SAMPLES;
use whatsapp_rust::wacore::voip_control::VideoFrame;

/// What may wait: more would be noticed as delay.
const WAITING: usize = 8;

/// What the other side gives, to all who read it.
pub type Out = broadcast::Sender<Arc<Vec<u8>>>;

/// Where what is given goes, while there is a call that takes it.
#[derive(Default)]
pub struct In {
    pub sound: Option<Sender<Vec<i16>>>,
    pub picture: Option<Sender<Vec<u8>>>,
}

fn hand_on<T: Send + 'static>(from: Receiver<T>, to: Out, bytes: impl Fn(T) -> Vec<u8> + Send + 'static) {
    tokio::spawn(async move {
        // It is taken even when nobody reads: the call does not wait for this.
        while let Ok(one) = from.recv().await {
            let _ = to.send(Arc::new(bytes(one)));
        }
    });
}

/// The ends of a call without a microphone and a speaker. While nothing is given, the other side hears silence.
pub fn sound(given: &mut In, out: &Out) -> (Receiver<Vec<i16>>, Sender<Vec<i16>>) {
    let (give, waiting) = bounded::<Vec<i16>>(WAITING);
    let (to, microphone) = bounded(1);
    let (speaker, heard) = bounded::<Vec<i16>>(WAITING);
    given.sound = Some(give);
    tokio::spawn(async move {
        // At the pace of speech: a whole file may be given at once.
        let mut pace = tokio::time::interval(Duration::from_millis(WA_FRAME_SAMPLES as u64 / 16));
        loop {
            pace.tick().await;
            if to.send(waiting.try_recv().unwrap_or_else(|_| vec![0; WA_FRAME_SAMPLES])).await.is_err() {
                return;
            }
        }
    });
    hand_on(heard, out.clone(), |frame| frame.into_iter().flat_map(i16::to_le_bytes).collect());
    (microphone, speaker)
}

/// What this side shows, given by `/call/video`.
pub fn camera(given: &mut In) -> Receiver<Vec<u8>> {
    let (give, camera) = bounded(WAITING);
    given.picture = Some(give);
    camera
}

/// What the other side shows, read by `/call/video`.
pub fn screen(out: &Out) -> Sender<VideoFrame> {
    let (screen, seen) = bounded::<VideoFrame>(WAITING);
    hand_on(seen, out.clone(), |frame| frame.data);
    screen
}

/// Takes the first whole picture out of a stream of H.264: up to where the next one begins.
fn next_picture(stream: &mut Vec<u8>) -> Option<Vec<u8>> {
    let mut drawn = false;
    let end = (0..stream.len().saturating_sub(4)).find(|&at| {
        if stream[at..at + 3] != [0, 0, 1] {
            return false;
        }
        let kind = stream[at + 3] & 0x1f;
        let slice = matches!(kind, 1 | 5);
        // A slice whose first bit is set begins at the first block of a picture.
        let begins = matches!(kind, 6..=9) || (slice && stream[at + 4] & 0x80 != 0);
        let next = drawn && begins;
        drawn |= slice;
        next
    })?;
    let rest = stream.split_off(end - usize::from(stream[end - 1] == 0));
    Some(std::mem::replace(stream, rest))
}

/// Joins the pieces that arrive into what a call takes.
pub enum Pour {
    Sound(Sender<Vec<i16>>, Vec<u8>),
    Picture(Sender<Vec<u8>>, Vec<u8>),
}

impl Pour {
    pub fn new(given: &In, sound: bool) -> Option<Self> {
        if sound { given.sound.clone().map(|s| Self::Sound(s, Vec::new())) } else { given.picture.clone().map(|p| Self::Picture(p, Vec::new())) }
    }

    /// Waits while the call has enough. An error when the call ended.
    pub async fn give(&mut self, bytes: &[u8]) -> Result<(), Problem> {
        match self {
            Self::Sound(to, kept) => {
                kept.extend_from_slice(bytes);
                let whole = kept.len() - kept.len() % (WA_FRAME_SAMPLES * 2);
                for frame in kept.drain(..whole).collect::<Vec<_>>().chunks(WA_FRAME_SAMPLES * 2) {
                    to.send(frame.chunks(2).map(|s| i16::from_le_bytes([s[0], s[1]])).collect()).await.map_err(failed)?;
                }
            }
            Self::Picture(to, kept) => {
                kept.extend_from_slice(bytes);
                while let Some(one) = next_picture(kept) {
                    to.send(one).await.map_err(failed)?;
                }
                if kept.len() as u64 > crate::LARGEST {
                    return Err(crate::bad("Isto não é H.264"));
                }
            }
        }
        Ok(())
    }

    /// What was left at the end.
    pub async fn end(self) -> Result<(), Problem> {
        match self {
            Self::Sound(to, mut kept) if !kept.is_empty() => {
                kept.resize(WA_FRAME_SAMPLES * 2, 0);
                to.send(kept.chunks(2).map(|s| i16::from_le_bytes([s[0], s[1]])).collect()).await.map_err(failed)
            }
            Self::Picture(to, kept) if !kept.is_empty() => to.send(kept).await.map_err(failed),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_at_each_picture() {
        // With what a decoder needs before, in two slices; and then a plain one.
        let first = [0, 0, 0, 1, 0x67, 1, 0, 0, 0, 1, 0x68, 1, 0, 0, 1, 0x65, 0x88, 1, 0, 0, 1, 0x65, 0x40, 2];
        let second = [0, 0, 0, 1, 0x41, 0x9a, 3];
        let mut stream = [&first[..], &second, &second].concat();
        assert_eq!(next_picture(&mut stream).as_deref(), Some(&first[..]));
        assert_eq!(next_picture(&mut stream).as_deref(), Some(&second[..]));
        assert_eq!(next_picture(&mut stream), None);
        assert_eq!(stream, second);
        assert_eq!(next_picture(&mut Vec::new()), None);
    }

    #[test]
    fn the_sound_and_the_picture_pass() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let (mut given, out) = (In::default(), broadcast::channel(8).0);
            assert!(Pour::new(&given, true).is_none());
            let (microphone, speaker) = sound(&mut given, &out);
            assert!(microphone.recv().await.unwrap().iter().all(|s| *s == 0), "silence at first");
            let mut pour = Pour::new(&given, true).unwrap();
            pour.give(&[1]).await.unwrap();
            pour.give(&[2, 3]).await.unwrap();
            pour.end().await.unwrap();
            let heard = loop {
                let frame = microphone.recv().await.unwrap();
                if frame[0] != 0 { break frame }
            };
            assert_eq!((heard.len(), &heard[..3]), (WA_FRAME_SAMPLES, &[0x0201, 3, 0][..]));
            let mut listener = out.subscribe();
            speaker.send(vec![1, -2]).await.unwrap();
            assert_eq!(*listener.recv().await.unwrap(), [1, 0, 254, 255]);

            let camera = camera(&mut given);
            let mut pour = Pour::new(&given, false).unwrap();
            pour.give(&[0, 0, 0, 1, 0x65, 0x88]).await.unwrap();
            pour.end().await.unwrap();
            assert_eq!(camera.recv().await.unwrap(), [0, 0, 0, 1, 0x65, 0x88]);
        });
    }
}
