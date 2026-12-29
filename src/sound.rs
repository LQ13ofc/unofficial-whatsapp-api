//! The microphone and the speaker of a call. Nothing here runs outside a call.
//! Linux talks to PulseAudio or PipeWire directly; Windows and macOS use their own sound system.

use std::collections::VecDeque;
use whatsapp_rust::async_channel::{Receiver, Sender, bounded};
use whatsapp_rust::voip::audio::WA_FRAME_SAMPLES;

/// Frames of 60 ms that may wait. More would be heard as delay.
const WAITING: usize = 5;
/// What a call speaks.
const RATE: u32 = 16000;

/// Joins what the microphone gives into the frames a call takes.
struct Ear {
    frame: Vec<i16>,
    to: Sender<Vec<i16>>,
}

impl Ear {
    fn hear(&mut self, sample: i16) {
        self.frame.push(sample);
        if self.frame.len() == WA_FRAME_SAMPLES {
            // A slow network loses sound instead of piling it up.
            let _ = self.to.try_send(std::mem::take(&mut self.frame));
        }
    }
}

/// Gives the speaker what arrived, and silence while nothing does.
struct Mouth {
    waiting: VecDeque<i16>,
    from: Receiver<Vec<i16>>,
}

impl Mouth {
    fn next(&mut self) -> i16 {
        if self.waiting.is_empty() {
            while let Ok(frame) = self.from.try_recv() {
                self.waiting.extend(frame);
            }
        }
        self.waiting.pop_front().unwrap_or(0)
    }
}

type Ends = (Receiver<Vec<i16>>, Sender<Vec<i16>>);

fn ends() -> (Ear, Mouth, Ends) {
    let (to, microphone) = bounded(WAITING);
    let (speaker, from) = bounded(WAITING);
    (Ear { frame: Vec::new(), to }, Mouth { waiting: VecDeque::new(), from }, (microphone, speaker))
}

#[cfg(target_os = "linux")]
mod system {
    use super::*;
    use pulseaudio::{AsPlaybackSource, Client, protocol as pa};
    use std::process::Stdio;
    use std::time::Duration;
    use tokio::process::{Child, Command};

    pub const CLEAN: &str = "unofficial-whatsapp-api-microphone";

    /// The device this program was told to use, as the tools of PulseAudio are told, or the usual one.
    fn device(told: &str, usual: &std::ffi::CStr) -> std::ffi::CString {
        std::env::var(told).ok().filter(|d| !d.is_empty()).and_then(|d| std::ffi::CString::new(d).ok()).unwrap_or_else(|| usual.to_owned())
    }

    fn client() -> Result<Client, String> {
        Client::from_env(c"WhatsApp").map_err(|e| e.to_string())
    }

    /// A microphone without what the speakers play, the game included: on a TV the other person would hear themselves.
    /// None when this PC cannot, and the microphone is used as it is.
    pub async fn without_echo(capture: &str) -> Option<Child> {
        let file = std::env::temp_dir().join(format!("unofficial-whatsapp-api-echo-{}.conf", std::process::id()));
        let text = format!(
            r#"context.properties = {{ log.level = 1 }}
context.spa-libs = {{ audio.convert.* = audioconvert/libspa-audioconvert support.* = support/libspa-support }}
context.modules = [
{{ name = libpipewire-module-rt flags = [ ifexists nofail ] }}
{{ name = libpipewire-module-protocol-native }}
{{ name = libpipewire-module-client-node }}
{{ name = libpipewire-module-adapter }}
{{ name = libpipewire-module-echo-cancel args = {{
  library.name = aec/libspa-aec-webrtc
  monitor.mode = true
  audio.channels = 1
  capture.props = {{ node.name = "{CLEAN}-in" {capture} }}
  source.props = {{ node.name = "{CLEAN}" node.description = "WhatsApp" }}
}} }}
]
"#
        );
        std::fs::write(&file, text).ok()?;
        let mut running = Command::new("pipewire").arg("-c").arg(&file).stdout(Stdio::null()).stderr(Stdio::null()).stdin(Stdio::null()).kill_on_drop(true).spawn().ok()?;
        let client = client().ok()?;
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if !matches!(running.try_wait(), Ok(None)) {
                return None;
            }
            let all = client.list_sources().await.ok()?;
            if all.iter().any(|s| s.name.to_bytes() == CLEAN.as_bytes()) {
                return Some(running);
            }
        }
        None
    }

    pub async fn open(clean: Option<Child>) -> Result<Ends, String> {
        let (mut ear, mut mouth, given) = ends();
        let client = client()?;
        let spec = pa::SampleSpec { format: pa::SampleFormat::S16Le, channels: 1, sample_rate: RATE };
        // 40 ms, in bytes.
        let piece = RATE / 25 * 2;
        let flags = pa::stream::StreamFlags { adjust_latency: true, ..Default::default() };
        let source = if clean.is_some() { std::ffi::CString::new(CLEAN).expect("no zero") } else { device("PULSE_SOURCE", pa::DEFAULT_SOURCE) };
        let listen = pa::RecordStreamParams {
            sample_spec: spec,
            channel_map: pa::ChannelMap::mono(),
            source_name: Some(source),
            buffer_attr: pa::stream::BufferAttr { fragment_size: piece, ..Default::default() },
            flags: flags.clone(),
            ..Default::default()
        };
        let record = client.create_record_stream(listen, move |bytes: &[u8]| {
            for pair in bytes.as_chunks::<2>().0 {
                ear.hear(i16::from_le_bytes(*pair));
            }
        }).await.map_err(|e| e.to_string())?;
        let speak = pa::PlaybackStreamParams {
            sample_spec: spec,
            channel_map: pa::ChannelMap::mono(),
            sink_name: Some(device("PULSE_SINK", pa::DEFAULT_SINK)),
            buffer_attr: pa::stream::BufferAttr { target_length: piece, minimum_request_length: piece / 4, ..Default::default() },
            flags,
            ..Default::default()
        };
        let ended = mouth.from.clone();
        let play = client.create_playback_stream(speak, (move |bytes: &mut [u8]| {
            for pair in bytes.as_chunks_mut::<2>().0 {
                *pair = mouth.next().to_le_bytes();
            }
            bytes.len()
        }).as_playback_source()).await.map_err(|e| e.to_string())?;
        tokio::spawn(async move {
            let _open = (clean, client, record, play);
            while !ended.is_closed() {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        });
        Ok(given)
    }
}

#[cfg(not(target_os = "linux"))]
mod system {
    use super::*;
    use crate::media::Rate;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    /// The streams of some systems may not change thread: they live and end in one of their own.
    pub async fn open() -> Result<Ends, String> {
        let (ear, mouth, given) = ends();
        let ended = mouth.from.clone();
        let (tell, opened) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || match streams(ear, mouth) {
            Ok(_open) => {
                let _ = tell.send(Ok(()));
                while !ended.is_closed() {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
            }
            Err(e) => {
                let _ = tell.send(Err(e));
            }
        });
        opened.await.map_err(|e| e.to_string())??;
        Ok(given)
    }

    // shortcut: only devices that take f32, as the default ones of Windows and macOS do; match on the format if one is found that does not
    fn streams(mut ear: Ear, mut mouth: Mouth) -> Result<(cpal::Stream, cpal::Stream), String> {
        let text = |e: cpal::Error| e.to_string();
        let host = cpal::default_host();
        let microphone = host.default_input_device().ok_or("no microphone")?;
        let speaker = host.default_output_device().ok_or("no speaker")?;
        let config: cpal::StreamConfig = microphone.default_input_config().map_err(text)?.into();
        let channels = usize::from(config.channels);
        let mut rate = Rate::new(config.sample_rate, RATE);
        let record = microphone.build_input_stream(config, move |data: &[f32], _: &_| {
            for one in data.chunks(channels) {
                let mono = one.iter().sum::<f32>() / channels as f32;
                rate.feed(mono, |s| ear.hear((s * 32767.0) as i16));
            }
        }, |e| eprintln!("microphone: {e}"), None).map_err(text)?;
        let config: cpal::StreamConfig = speaker.default_output_config().map_err(text)?.into();
        let channels = usize::from(config.channels);
        let mut rate = Rate::new(RATE, config.sample_rate);
        let mut made = VecDeque::new();
        let play = speaker.build_output_stream(config, move |data: &mut [f32], _: &_| {
            for one in data.chunks_mut(channels) {
                while made.is_empty() {
                    rate.feed(f32::from(mouth.next()) / 32768.0, |s| made.push_back(s));
                }
                one.fill(made.pop_front().unwrap_or(0.0));
            }
        }, |e| eprintln!("speaker: {e}"), None).map_err(text)?;
        record.play().map_err(text)?;
        play.play().map_err(text)?;
        Ok((record, play))
    }
}

/// Microphone and speaker. They end by themselves when the call lets go of the channels.
pub async fn open() -> Result<Ends, crate::Problem> {
    #[cfg(target_os = "linux")]
    let opened = system::open(system::without_echo("").await).await;
    #[cfg(not(target_os = "linux"))]
    let opened = system::open().await;
    opened.map_err(|e| {
        eprintln!("sound: {e}");
        ("failed", "O som deste PC não abriu".into())
    })
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::time::Duration;

    /// How loud the microphone hears what the speaker plays, at the end of three seconds.
    async fn heard(clean: Option<tokio::process::Child>) -> f64 {
        let (microphone, speaker) = system::open(clean).await.unwrap();
        let (mut seed, mut last) = (1u32, Vec::new());
        for i in 0..55 {
            // Noise that comes and goes, as speech does: a steady tone teaches nothing to who takes the echo out.
            let loud = if i % 6 < 4 { 6000.0 } else { 300.0 };
            let frame = (0..WA_FRAME_SAMPLES).map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                ((f64::from(seed >> 16) / 32768.0 - 1.0) * loud) as i16
            }).collect();
            speaker.send(frame).await.unwrap();
            while let Ok(frame) = microphone.try_recv() {
                assert_eq!(frame.len(), WA_FRAME_SAMPLES);
                if i > 30 {
                    last.extend(frame);
                }
            }
            tokio::time::sleep(Duration::from_millis(57)).await;
        }
        assert!(!last.is_empty(), "the microphone gave nothing");
        (last.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / last.len() as f64).sqrt()
    }

    /// Needs a sound server whose microphone hears its own output: it is run by hand.
    #[test]
    #[ignore]
    fn the_call_is_heard_and_its_echo_is_not() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let raw = heard(None).await;
            assert!(raw > 500.0, "nothing heard: {raw}");
            let clean = system::without_echo("stream.capture.sink = true").await.expect("no echo cancelling here");
            let clean = heard(Some(clean)).await;
            eprintln!("echo: {raw:.0} before, {clean:.0} after");
            assert!(clean * 5.0 < raw, "the echo goes on");
        });
    }
}
