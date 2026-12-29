//! `EMBED_FFMPEG=/path/of/ffmpeg` and `EMBED_FFPLAY=/path/of/ffplay` put those programs inside this one.

use std::hash::{DefaultHasher, Hash, Hasher};

fn main() {
    let mut made = String::new();
    for name in ["FFMPEG", "FFPLAY"] {
        let asked = format!("EMBED_{name}");
        println!("cargo::rerun-if-env-changed={asked}");
        let path = std::env::var(&asked).ok().filter(|p| !p.is_empty());
        let value = match path {
            None => "None".to_string(),
            Some(path) => {
                assert!(std::env::var_os(format!("CARGO_FEATURE_{name}")).is_some(), "{asked} needs --features {}", name.to_lowercase());
                let path = std::path::absolute(&path).expect("a path");
                println!("cargo::rerun-if-changed={}", path.display());
                let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{asked}: {}: {e}", path.display()));
                let mut hash = DefaultHasher::new();
                bytes.hash(&mut hash);
                format!("Some(Inside {{ bytes: include_bytes!({:?}), mark: \"{:016x}\" }})", path.display().to_string(), hash.finish())
            }
        };
        made += &format!("#[allow(dead_code)]\nconst {name}: Option<Inside> = {value};\n");
    }
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo"));
    std::fs::write(out.join("inside.rs"), made).expect("the build folder is writable");
}
