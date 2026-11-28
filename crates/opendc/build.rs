//! Lists the files of the base game, which the browser demo has built in, and
//! gives the Windows program its icon.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

/// Every file below `folder`, with its path from `root` written with `/`.
fn walk(root: &Path, folder: &Path, found: &mut Vec<(String, PathBuf)>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            walk(root, &path, found)?;
        } else if let Ok(inside) = path.strip_prefix(root) {
            let parts: Vec<_> = inside.iter().map(|p| p.to_string_lossy()).collect();
            found.push((parts.join("/"), path));
        }
    }
    Ok(())
}

fn windows_icon() -> io::Result<()> {
    // The tool that compiles it comes with the compiler on Windows.
    if cfg!(windows) && env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let icon = "../../packaging/art/opendc.ico";
        println!("cargo::rerun-if-changed={icon}");
        winresource::WindowsResource::new()
            .set_icon(icon)
            .set("ProductName", "OpenDC")
            .set("FileDescription", "OpenDC")
            .compile()?;
    }
    Ok(())
}

fn main() -> io::Result<()> {
    windows_icon()?;
    let missing = |_| io::Error::other("run this through Cargo");
    let base =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(missing)?).join("../../mods/base");
    println!("cargo::rerun-if-changed={}", base.display());
    println!("cargo::rerun-if-env-changed=OPENDC_BUILD");

    let mut files = Vec::new();
    walk(&base, &base, &mut files)?;
    files.sort();
    let (mut text, mut images) = (String::new(), String::new());
    for (name, path) in &files {
        let path = path.display().to_string();
        if name.ends_with(".toml") {
            let _ = writeln!(text, "    ({name:?}, include_str!({path:?})),");
        } else if name.ends_with(".png") {
            let _ = writeln!(images, "    ({name:?}, include_bytes!({path:?})),");
        }
    }
    let code = format!(
        "const FILES: &[(&str, &str)] = &[\n{text}];\n\
         const IMAGES: &[(&str, &[u8])] = &[\n{images}];\n"
    );
    let out = PathBuf::from(env::var("OUT_DIR").map_err(missing)?);
    fs::write(out.join("base_mod.rs"), code)
}
