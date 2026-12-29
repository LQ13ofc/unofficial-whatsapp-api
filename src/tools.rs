//! The programs this one may use, `ffmpeg` and `ffplay`: the ones carried inside it, or else the ones of the PC.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[cfg_attr(not(any(feature = "ffmpeg", feature = "ffplay")), allow(dead_code))]
struct Inside {
    bytes: &'static [u8],
    mark: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/inside.rs"));

/// Where what is carried inside is written, to be run.
static FOLDER: OnceLock<PathBuf> = OnceLock::new();

pub fn set_folder(folder: &Path) {
    let _ = FOLDER.set(folder.join("bin"));
}

/// Writes a program once. The mark in its name changes with its content.
#[cfg_attr(not(any(feature = "ffmpeg", feature = "ffplay")), allow(dead_code))]
fn unpack(folder: &Path, name: &str, inside: &Inside) -> std::io::Result<PathBuf> {
    let path = folder.join(format!("{name}-{}{}", inside.mark, std::env::consts::EXE_SUFFIX));
    if std::fs::metadata(&path).is_ok_and(|m| m.len() == inside.bytes.len() as u64) {
        return Ok(path);
    }
    std::fs::create_dir_all(folder)?;
    let part = folder.join(format!(".{name}-{}", std::process::id()));
    std::fs::write(&part, inside.bytes)?;
    #[cfg(unix)]
    std::fs::set_permissions(&part, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    std::fs::rename(&part, &path)?;
    Ok(path)
}

#[cfg_attr(not(any(feature = "ffmpeg", feature = "ffplay")), allow(dead_code))]
fn find(name: &str, inside: Option<Inside>) -> PathBuf {
    let own = inside.zip(FOLDER.get()).and_then(|(inside, folder)| unpack(folder, name, &inside).inspect_err(|e| eprintln!("could not write the {name} carried inside: {e}")).ok());
    own.unwrap_or_else(|| name.into())
}

#[cfg(feature = "ffmpeg")]
pub fn ffmpeg() -> PathBuf {
    find("ffmpeg", FFMPEG)
}

#[cfg(feature = "ffplay")]
pub fn ffplay() -> PathBuf {
    find("ffplay", FFPLAY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_carried_runs() {
        let folder = std::env::temp_dir().join(format!("unofficial-whatsapp-api-inside-{}", std::process::id()));
        for (name, inside) in [("ffmpeg", FFMPEG), ("ffplay", FFPLAY)] {
            let Some(inside) = inside else { continue };
            let path = unpack(&folder, name, &inside).unwrap();
            let ran = std::process::Command::new(path).arg("-version").output().unwrap();
            assert!(ran.status.success() && ran.stdout.starts_with(name.as_bytes()), "{name}");
        }
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn writes_what_is_carried_once() {
        let folder = std::env::temp_dir().join(format!("unofficial-whatsapp-api-tools-{}", std::process::id()));
        let inside = Inside { bytes: b"abc", mark: "1" };
        let path = unpack(&folder, "x", &inside).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        std::fs::write(&path, "xyz").unwrap();
        assert_eq!(std::fs::read(unpack(&folder, "x", &inside).unwrap()).unwrap(), b"xyz", "not written again");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
