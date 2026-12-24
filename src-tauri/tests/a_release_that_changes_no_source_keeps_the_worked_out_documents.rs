//! The documents kept on disk are named by the sources the program is built from, so a release
//! that changes none of them finds what the last one kept, and any other finds nothing.

#[path = "../src/sources.rs"]
mod sources;

use std::path::{Path, PathBuf};

const MANIFEST: &str = "[package]\nname = \"overseer\"\nversion = \"1.0.0\"\n\n[dependencies]\nregex = \"1.10\"\n";
const LOCK: &str = "[[package]]\nname = \"other\"\nversion = \"3.0.0\"\n\n[[package]]\nname = \"overseer\"\nversion = \"1.0.0\"\n";

struct Package(PathBuf);

impl Drop for Package {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Package {
    fn new(tag: &str) -> Package {
        let root = std::env::temp_dir().join(format!("overseer_sources_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let package = Package(root);
        package.write("Cargo.toml", MANIFEST);
        package.write("Cargo.lock", LOCK);
        package.write("build.rs", "fn main() {}\n");
        package.write("src/lib.rs", "mod resolver;\n");
        package.write("src/resolver/passes.rs", "const PASSES: u32 = 3;\n");
        package
    }

    fn write(&self, name: &str, text: &str) {
        let file = self.0.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn key(&self) -> String {
        sources::key(&self.0, &["rustc 1".to_string()]).unwrap()
    }
}

#[test]
fn a_release_that_raises_only_the_version_keeps_the_key() {
    let package = Package::new("version");
    let before = package.key();
    package.write("Cargo.toml", &MANIFEST.replace("1.0.0", "1.0.1"));
    package.write("Cargo.lock", &LOCK.replace("1.0.0", "1.0.1"));
    package.write("src/lib.rs", "mod resolver;\n");
    assert_eq!(package.key(), before);
}

#[test]
fn any_other_change_to_what_is_built_changes_the_key() {
    let package = Package::new("change");
    let mut seen = vec![package.key()];
    let mut changed = |what: &str| {
        let key = package.key();
        assert!(!seen.contains(&key), "{what} left the key as it was");
        seen.push(key);
    };
    package.write("src/resolver/passes.rs", "const PASSES: u32 = 4;\n");
    changed("a changed byte");
    std::fs::rename(package.0.join("src/resolver/passes.rs"), package.0.join("src/resolver/steps.rs")).unwrap();
    changed("a renamed file");
    package.write("src/numbers.rs", "");
    changed("an added file, though empty,");
    package.write("build.rs", "fn main() { }\n");
    changed("the build script");
    package.write("Cargo.toml", &MANIFEST.replace("1.10", "1.11"));
    changed("a dependency asked for");
    package.write("Cargo.lock", &LOCK.replace("3.0.0", "3.0.1"));
    changed("a dependency's locked version");
    let compiled_otherwise = sources::key(&package.0, &["rustc 2".to_string()]).unwrap();
    assert_ne!(compiled_otherwise, package.key(), "another compiler left the key as it was");
}

#[test]
fn the_package_itself_is_read_as_it_is_laid_out() {
    let package = Path::new(env!("CARGO_MANIFEST_DIR"));
    let own = format!("name = \"overseer\"\nversion = \"{}\"\n", env!("CARGO_PKG_VERSION"));
    for file in ["Cargo.toml", "Cargo.lock"] {
        let text = std::fs::read_to_string(package.join(file)).unwrap().replace("\r\n", "\n");
        assert!(text.contains(&own), "{file} does not give the version straight after the name");
    }
    sources::key(package, &[]).unwrap();
}
