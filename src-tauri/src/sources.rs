//! A key for the sources the program is built from, worked out by `build.rs` and used by
//! `document_disk::made_by` to name the documents kept on disk.
//!
//! Not a module of the library: the build script and a test each include this file by its path. It
//! lies in `src` because that is what every build of the program has beside `build.rs`, the
//! container's included.

use std::collections::hash_map::DefaultHasher;
use std::hash::Hasher;
use std::path::{Path, PathBuf};

/// The key of every file under `package/src`, by its path and contents, and of the package's
/// manifest, lock file and build script, with `more` - how they are compiled - beside them.
///
/// Every file, rather than the ones documents are worked out by: a list of those could miss one,
/// and a document worked out by the old rules would then be handed out with nobody noticing.
/// Line endings and comments count too; the worst that comes of it is a document worked out again.
pub fn key(package: &Path, more: &[String]) -> std::io::Result<String> {
    let mut files = Vec::new();
    files_in(&package.join("src"), &mut files)?;
    let mut named: Vec<(String, PathBuf)> = files
        .into_iter()
        .chain(["Cargo.toml", "Cargo.lock", "build.rs"].map(|name| package.join(name)))
        .map(|file| {
            let name = file.strip_prefix(package).unwrap_or(&file).to_string_lossy().replace('\\', "/");
            (name, file)
        })
        .collect();
    named.sort();
    // The standard library's hasher may change with the compiler, which is itself in `more`: the
    // key would have changed anyway.
    let mut hasher = DefaultHasher::new();
    let mut add = |bytes: &[u8]| {
        // Its length first, so that nothing moves from one file, or name, to the next unseen.
        hasher.write_u64(bytes.len() as u64);
        hasher.write(bytes);
    };
    for (name, file) in named {
        let bytes = std::fs::read(&file)?;
        add(name.as_bytes());
        if name.starts_with("Cargo.") {
            add(without_own_version(&String::from_utf8_lossy(&bytes)).as_bytes());
        } else {
            add(&bytes);
        }
    }
    for one in more {
        add(one.as_bytes());
    }
    Ok(format!("{:016x}", hasher.finish()))
}

fn files_in(folder: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            files_in(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

/// A manifest or a lock file without this package's own version, which every release raises
/// whether or not it changes anything else. In both it is the line after the package's name.
fn without_own_version(text: &str) -> String {
    let mut after_name = false;
    text.lines()
        .filter(|line| {
            let own_version = after_name && line.starts_with("version = ");
            after_name = *line == r#"name = "overseer""#;
            !own_version
        })
        .collect::<Vec<_>>()
        .join("\n")
}
