use std::path::Path;

#[path = "src/sources.rs"]
mod sources;

/// Hand the program the key of its sources as `OVERSEER_SOURCES` - see `document_disk::made_by`.
///
/// How they are compiled counts too: the compiler, the target, the features and the profile. All of
/// it is told to a build script by Cargo, in the environment.
fn say_the_sources() {
    let package = std::env::var("CARGO_MANIFEST_DIR").expect("Cargo says where the package is");
    let compiler = std::process::Command::new(std::env::var("RUSTC").expect("Cargo names the compiler"))
        .arg("-vV")
        .output()
        .expect("the compiler says its version");
    let mut how = vec![String::from_utf8_lossy(&compiler.stdout).into_owned()];
    let mut told: Vec<String> = std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.to_string_lossy().into_owned())))
        .filter(|(name, _)| {
            name.starts_with("CARGO_FEATURE_")
                || name.starts_with("CARGO_CFG_")
                || ["TARGET", "PROFILE", "OPT_LEVEL", "DEBUG", "CARGO_ENCODED_RUSTFLAGS"].contains(&name.as_str())
        })
        .map(|(name, value)| format!("{}={}", name, value))
        .collect();
    told.sort();
    how.extend(told);
    let key = sources::key(Path::new(&package), &how).expect("the sources can be read");
    println!("cargo:rustc-env=OVERSEER_SOURCES={}", key);
    for read in ["src", "Cargo.toml", "Cargo.lock", "build.rs"] {
        println!("cargo:rerun-if-changed={}", read);
    }
}

fn main() {
    say_the_sources();

    // Only the desktop app needs any of this. The server binary is built without the `desktop`
    // feature - in a Linux container, among other places - where there is no webview to find
    // and no Tauri application to configure. Exiting with an error there would fail a build
    // that has nothing to do with any of it.
    if std::env::var("CARGO_FEATURE_DESKTOP").is_err() {
        return;
    }

    // The runtime is a Windows artefact; nothing looks for it elsewhere.
    if cfg!(target_os = "windows") {
        let webview2_path =
            Path::new("webview2/Microsoft.WebView2.FixedVersionRuntime.138.0.3351.95.x64");
        if !webview2_path.exists() {
            eprintln!("⚠️  WebView2 Fixed Version Runtime not found!");
            eprintln!("📁 Expected location: {}", webview2_path.display());
            eprintln!("📖 Please follow DEVELOPMENT.md to set up the WebView2 runtime");
            eprintln!();
            eprintln!("Quick setup:");
            eprintln!("1. Download WebView2 Fixed Version Runtime (.cab file) from Microsoft");
            eprintln!("2. Extract it: expand \"path\to\runtime.cab\" \"webview2\" -F:*");
            eprintln!("3. Re-run the build");
            std::process::exit(1);
        }
        println!("✅ WebView2 runtime found");
    }

    tauri_build::build()
}
