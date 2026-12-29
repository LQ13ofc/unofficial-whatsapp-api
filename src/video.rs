//! The picture of a call with the devices of the PC: ffmpeg brings the camera and ffplay shows the other side. Nothing runs outside a video call.

use crate::tools;
use std::process::Stdio;
#[cfg(feature = "ffmpeg")]
use tokio::io::AsyncReadExt;
#[cfg(feature = "ffplay")]
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
#[cfg(feature = "ffmpeg")]
use tokio::{process::Child, sync::watch};
#[cfg(feature = "ffmpeg")]
use whatsapp_rust::async_channel::Receiver;
#[cfg(feature = "ffplay")]
use whatsapp_rust::async_channel::Sender;
use whatsapp_rust::async_channel::bounded;
#[cfg(feature = "ffplay")]
use whatsapp_rust::wacore::voip_control::VideoFrame;

/// Frames that may wait: more would be seen as delay.
const WAITING: usize = 8;

#[cfg(feature = "ffmpeg")]
/// Cuts a stream of H.264 into pictures. Each begins with the delimiter (type 9) that the encoder was asked for.
fn next_picture(stream: &mut Vec<u8>) -> Option<Vec<u8>> {
    let starts = |at: usize| stream[at..].starts_with(&[0, 0, 0, 1]) && stream[at + 4] & 0x1f == 9;
    let end = (4..stream.len().saturating_sub(4)).find(|&at| starts(at))?;
    let rest = stream.split_off(end);
    Some(std::mem::replace(stream, rest))
}

#[cfg(feature = "ffmpeg")]
/// The first camera of this PC.
// shortcut: only found on Linux; the others show a dark picture until the names dshow and avfoundation use are listed here
pub fn camera() -> Option<String> {
    let device = "/dev/video0";
    std::fs::File::open(device).is_ok().then(|| device.to_string())
}

#[cfg(feature = "ffmpeg")]
/// `from` is a camera, or None for a dark picture: the other side sees that there is somebody, and the person goes on seeing them.
fn film(from: Option<&str>) -> std::io::Result<Child> {
    let mut command = Command::new(tools::ffmpeg());
    command.args(["-nostdin", "-v", "error"]);
    match from {
        Some(device) => command.args(["-f", "v4l2", "-framerate", "24", "-video_size", "640x480", "-i", device]),
        None => command.args(["-re", "-f", "lavfi", "-i", "color=c=0x101318:s=640x480:r=5"]),
    };
    command
        .args(["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "ultrafast", "-tune", "zerolatency", "-profile:v", "baseline"])
        .args(["-b:v", "700k", "-maxrate", "900k", "-bufsize", "450k", "-g", "48", "-x264-params", "aud=1:repeat-headers=1", "-f", "h264", "pipe:1"])
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true).spawn()
}

#[cfg(feature = "ffmpeg")]
/// What this side shows. Each change of `wanted` starts a new film, which begins with a whole picture.
pub fn pictures(mut wanted: watch::Receiver<Option<String>>) -> std::io::Result<Receiver<Vec<u8>>> {
    let (seen, camera) = bounded::<Vec<u8>>(WAITING);
    let mut running = film(wanted.borrow_and_update().as_deref())?;
    tokio::spawn(async move {
        loop {
            let mut output = running.stdout.take().expect("piped");
            let (mut stream, mut piece) = (Vec::new(), [0u8; 16 * 1024]);
            let ended = loop {
                tokio::select! {
                    read = output.read(&mut piece) => match read {
                        Ok(size @ 1..) => stream.extend_from_slice(&piece[..size]),
                        _ => break true,
                    },
                    changed = wanted.changed() => break changed.is_err(),
                }
                while let Some(picture) = next_picture(&mut stream) {
                    let _ = seen.try_send(picture);
                }
                if seen.is_closed() {
                    return;
                }
            };
            // A camera that was taken out, or that another program uses: the dark picture takes its place.
            let from = if ended { None } else { wanted.borrow_and_update().clone() };
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            match film(from.as_deref()) {
                Ok(next) => running = next,
                Err(_) => return,
            }
        }
    });
    Ok(camera)
}

/// A window that shows the other side.
#[cfg(feature = "ffplay")]
pub fn window() -> std::io::Result<Sender<VideoFrame>> {
    let (screen, received) = bounded::<VideoFrame>(WAITING);
    let mut show = Command::new(tools::ffplay())
        .args(["-v", "error", "-f", "h264", "-fflags", "nobuffer", "-flags", "low_delay", "-window_title", "WhatsApp", "-i", "pipe:0"])
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true).spawn()?;
    let mut input = show.stdin.take().expect("piped");
    tokio::spawn(async move {
        let _show = show;
        while let Ok(frame) = received.recv().await {
            if input.write_all(&frame.data).await.is_err() {
                // The window was closed: the call goes on, and what comes is let go.
                while received.recv().await.is_ok() {}
            }
        }
    });
    Ok(screen)
}

#[cfg(all(test, feature = "ffmpeg"))]
mod tests {
    #[test]
    fn cuts_at_each_picture() {
        let one = [0, 0, 0, 1, 9, 16, 0, 0, 0, 1, 0x65, 1, 2];
        let mut stream = [one, one].concat();
        stream.extend([0, 0, 0, 1, 9, 16]);
        assert_eq!(super::next_picture(&mut stream).as_deref(), Some(&one[..]));
        assert_eq!(super::next_picture(&mut stream).as_deref(), Some(&one[..]));
        assert_eq!(super::next_picture(&mut stream), None);
        assert_eq!(stream.len(), 6);
    }

    /// No camera is opened here: a device that does not exist stands for one that was taken out.
    #[test]
    fn the_film_goes_on_without_the_camera() {
        if std::process::Command::new(crate::tools::ffmpeg()).arg("-version").output().is_err() {
            return eprintln!("no ffmpeg here");
        }
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let (wanted, watched) = tokio::sync::watch::channel(None);
            let camera = super::pictures(watched).unwrap();
            let next = || tokio::time::timeout(std::time::Duration::from_secs(8), camera.recv());
            let first = next().await.unwrap().unwrap();
            assert!(first.starts_with(&[0, 0, 0, 1, 9]) && first.windows(4).any(|w| w == [0, 0, 1, 0x67]), "the first has what a decoder needs");
            wanted.send(Some("/dev/no-camera".into())).unwrap();
            for _ in 0..12 {
                next().await.expect("the film stopped").unwrap();
            }
        });
    }
}
