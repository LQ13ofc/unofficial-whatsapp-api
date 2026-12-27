//! The microphone and the speaker of a call, through PipeWire's own tools: nothing runs outside a call.

use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};
use whatsapp_rust::async_channel::{Receiver, Sender, bounded};
use whatsapp_rust::voip::audio::WA_FRAME_SAMPLES;

/// Frames of 60 ms that may wait. More would be heard as delay.
const WAITING: usize = 5;
const CLEAN: &str = "unofficial-whatsapp-api-microphone";

fn tool(name: &str) -> Command {
    let mut command = Command::new(name);
    command.args(["--raw", "--format=s16le", "--rate=16000", "--channels=1", "--latency-msec=40", "--client-name=WhatsApp"]);
    command.stderr(Stdio::null()).kill_on_drop(true);
    command
}

/// A microphone without what the speakers play, the game included: on a TV the other person would hear themselves.
/// None when this PC cannot, and the microphone is used as it is.
async fn without_echo(capture: &str) -> Option<Child> {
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
  source.props = {{ node.name = "{CLEAN}" node.description = "Microfone do WhatsApp" }}
}} }}
]
"#
    );
    std::fs::write(&file, text).ok()?;
    let mut running = Command::new("pipewire").arg("-c").arg(&file).stdout(Stdio::null()).stderr(Stdio::null()).stdin(Stdio::null()).kill_on_drop(true).spawn().ok()?;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if !matches!(running.try_wait(), Ok(None)) {
            return None;
        }
        let list = Command::new("pactl").args(["list", "short", "sources"]).output().await.ok()?;
        if String::from_utf8_lossy(&list.stdout).split_whitespace().any(|w| w == CLEAN) {
            return Some(running);
        }
    }
    None
}

/// Microphone and speaker. They end by themselves when the call lets go of the channels.
pub async fn open() -> std::io::Result<(Receiver<Vec<i16>>, Sender<Vec<i16>>)> {
    open_from(without_echo("").await)
}

fn open_from(clean: Option<Child>) -> std::io::Result<(Receiver<Vec<i16>>, Sender<Vec<i16>>)> {
    let (heard, microphone) = bounded::<Vec<i16>>(WAITING);
    let (speaker, said) = bounded::<Vec<i16>>(WAITING);
    let mut listen = tool("parec");
    if clean.is_some() {
        listen.args(["-d", CLEAN]);
    }
    let mut record: Child = listen.stdout(Stdio::piped()).stdin(Stdio::null()).spawn()?;
    let mut play: Child = tool("pacat").stdin(Stdio::piped()).stdout(Stdio::null()).spawn()?;
    let mut input = record.stdout.take().expect("piped");
    let mut output = play.stdin.take().expect("piped");
    tokio::spawn(async move {
        let _running = (record, clean);
        let mut bytes = [0u8; WA_FRAME_SAMPLES * 2];
        while input.read_exact(&mut bytes).await.is_ok() && !heard.is_closed() {
            let frame = bytes.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
            // A slow network loses sound instead of piling it up.
            let _ = heard.try_send(frame);
        }
    });
    tokio::spawn(async move {
        let _play = play;
        while let Ok(frame) = said.recv().await {
            let bytes: Vec<u8> = frame.iter().flat_map(|s| s.to_le_bytes()).collect();
            if output.write_all(&bytes).await.is_err() {
                break;
            }
        }
    });
    Ok((microphone, speaker))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How loud the microphone hears what the speaker plays, at the end of three seconds.
    async fn heard(clean: Option<Child>) -> f64 {
        let (microphone, speaker) = open_from(clean).unwrap();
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
            let clean = without_echo("stream.capture.sink = true").await.expect("no echo cancelling here");
            let clean = heard(Some(clean)).await;
            eprintln!("eco: {raw:.0} antes, {clean:.0} depois");
            assert!(clean * 5.0 < raw, "the echo goes on");
        });
    }
}
