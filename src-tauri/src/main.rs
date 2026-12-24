// Prevents additional console window on Windows in release, DO NOT REMOVE!!
// #![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::command;

// From the library rather than declared again here. Listing the modules in both places
// compiled every one of them twice - once into `liboverseer`, which the tests link against,
// and once into this binary - so the two could drift, and a helper used only by a test was
// reported as dead code because this half of the build did not call it. That was most of the
// build's warnings, and it hid the real ones among them.
use overseer::file_ops::FileOperations;
use overseer::types::*;
use overseer::{app_api, docmgr, page_commands};

/// The documents kept to hand, in this app's own settings folder - see `overseer::menu`. The
/// desktop's list names files anywhere on this computer, so it is kept here rather than beside
/// any one of them.
fn menu_file(app: &tauri::AppHandle) -> Result<std::path::PathBuf> {
    use tauri::Manager;
    let folder = app
        .path()
        .app_config_dir()
        .map_err(|e| OverseerError::IoError(format!("no settings folder: {}", e)))?;
    Ok(folder.join(overseer::menu::FILE))
}

/// The drawer this app draws, in the same settings folder - see `overseer::drawer` - made the
/// first time from what the menu there held.
#[command]
async fn drawer_location(app: tauri::AppHandle) -> Result<String> {
    let menu = menu_file(&app)?;
    let file = menu.with_file_name(overseer::drawer::FILE);
    overseer::drawer::ensure(&file, &menu, |path| Some(std::path::PathBuf::from(path)))?;
    Ok(file.to_string_lossy().to_string())
}

/// How every document is drawn - see `overseer::environment` - kept in the same settings folder
/// as the menu, and made the settings everything this app works out is drawn through.
fn settings_file(app: &tauri::AppHandle) -> Result<std::path::PathBuf> {
    use tauri::Manager;
    let folder = app
        .path()
        .app_config_dir()
        .map_err(|e| OverseerError::IoError(format!("no settings folder: {}", e)))?;
    let file = folder.join(overseer::environment::FILE);
    overseer::environment::set_file(Some(file.clone()));
    Ok(file)
}

/// What a document calls itself - its first tab's label - or nothing, for a file that is not
/// there or names no label. The desktop opens any file, so any file may be described.
#[command]
async fn document_label(path: String) -> Result<String> {
    Ok(overseer::menu::label_in(std::path::Path::new(&path)).unwrap_or_default())
}

/// What a link to a page is drawn as with `view="preview"` - see `overseer::link_preview`. The
/// desktop keeps no accounts, so whoever has the document open may have its links read.
#[command]
async fn link_preview(url: String) -> Result<Option<overseer::link_preview::Preview>> {
    Ok(overseer::link_preview::preview(&url).await)
}

#[command]
async fn settings_read(app: tauri::AppHandle) -> Result<app_api::Settings> {
    Ok(app_api::settings_in(&settings_file(&app)?))
}

#[command]
async fn settings_choose(
    app: tauri::AppHandle,
    theme: Option<String>,
    mode: Option<String>,
    week_start: Option<String>,
) -> Result<app_api::Settings> {
    let file = settings_file(&app)?;
    if let Some(folder) = file.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    app_api::choose_settings(&file, theme, mode, week_start)
}

/// The scheme the page is in, which a `mode` of "system" stands for, and the first day of the week
/// in its locale, which a `week_start` of "system" stands for. The app has one page, so both are
/// kept for the process until the page says otherwise.
#[command]
async fn report_color_scheme(
    app: tauri::AppHandle,
    scheme: String,
    week_start: Option<String>,
) -> Result<()> {
    settings_file(&app)?;
    overseer::environment::set_scheme(Some(&scheme));
    if week_start.is_some() {
        overseer::environment::set_week_start(week_start.as_deref());
    }
    Ok(())
}

#[command]
async fn load_overseer_file(path: String) -> Result<String> {
    // Record the document's directory so a mount's relative source resolves against the
    // document that declares it.
    // The app has one document open, so recording it here is enough; anything serving several
    // at once names the document per operation instead, through
    // DocumentManager::with_document, which takes precedence over this.
    //
    // Changing the process working directory used to happen here as well. Resolution has not
    // depended on it for some time, and it is exactly the kind of process-wide state that
    // makes a second open document behave unpredictably, so it no longer does.
    docmgr::manager::DocumentManager::set_current_document(Some(&path));
    match FileOperations::read_file(&path).await {
        Ok(content) => Ok(content),
        Err(e) => Err(OverseerError::IoError(format!(
            "Failed to read file: {}",
            e
        ))),
    }
}

/// The text an answer named by its version rather than sent - see `app_api::for_the_page`.
/// Nothing when it is no longer kept and the file says something else.
#[command]
async fn load_overseer_text(path: String, version: String) -> Result<Option<String>> {
    Ok(app_api::text_of_version(&path, &version))
}

/// An SVG icon the open document names by a path relative to its own folder - see
/// `app_api::icon_beside`.
#[command]
async fn load_overseer_icon(path: String, icon: String) -> Result<String> {
    app_api::icon_beside(std::path::Path::new(&path), &icon).map_err(|refused| match refused {
        app_api::IconRefused::NotAName(m) | app_api::IconRefused::Missing(m) => OverseerError::IoError(m),
    })
}

/// A raster image the open document names beside it - see `app_api::image_beside`.
#[command]
async fn load_overseer_image(path: String, image: String) -> Result<serde_json::Value> {
    app_api::image_beside(std::path::Path::new(&path), &image).map_err(|refused| match refused {
        app_api::IconRefused::NotAName(m) | app_api::IconRefused::Missing(m) => OverseerError::IoError(m),
    })
}

/// A sound the open document names beside it - see `app_api::audio_beside`.
#[command]
async fn load_overseer_audio(path: String, audio: String) -> Result<serde_json::Value> {
    app_api::audio_beside(std::path::Path::new(&path), &audio).map_err(|refused| match refused {
        app_api::IconRefused::NotAName(m) | app_api::IconRefused::Missing(m) => OverseerError::IoError(m),
    })
}

/// A font the theme names, kept in a themes folder - see `app_api::font_in_themes`.
#[command]
async fn load_overseer_font(font: String) -> Result<serde_json::Value> {
    app_api::font_in_themes(&font).map_err(|refused| match refused {
        app_api::IconRefused::NotAName(m) | app_api::IconRefused::Missing(m) => OverseerError::IoError(m),
    })
}

/// An image pasted into the open document's text, kept beside it - see
/// `app_api::save_image_beside`.
#[command]
async fn save_overseer_image(path: String, mime: String, data: String) -> Result<String> {
    app_api::save_image_beside(std::path::Path::new(&path), &mime, &data).map_err(|refused| match refused {
        app_api::IconRefused::NotAName(m) | app_api::IconRefused::Missing(m) => OverseerError::IoError(m),
    })
}

/// A sound dropped into the open document's text or recorded in its editor, kept beside it -
/// see `app_api::save_audio_beside`.
#[command]
async fn save_overseer_audio(path: String, mime: String, data: String) -> Result<String> {
    app_api::save_audio_beside(std::path::Path::new(&path), &mime, &data).map_err(|refused| match refused {
        app_api::IconRefused::NotAName(m) | app_api::IconRefused::Missing(m) => OverseerError::IoError(m),
    })
}

#[command]
async fn save_overseer_file(
    path: String,
    content: String,
    original: Option<String>,
    original_version: Option<String>,
) -> Result<()> {
    refuse_if_moved_on(&path, original.as_deref(), original_version.as_deref())?;
    let regenerated = app_api::canonicalize_document(&content);
    app_api::write_file_keeping_a_step_back(&path, &regenerated)
        .map_err(|e| OverseerError::IoError(format!("Failed to save file: {}", e)))
}


/// What the window was working from, if it said: when the file no longer says that, something
/// else has written since - the server, the bot, another window - and the text in hand was built
/// without it. See `app_api::refuse_if_moved_on`, which the server asks too.
fn refuse_if_moved_on(path: &str, was: Option<&str>, version: Option<&str>) -> Result<()> {
    let at = std::path::Path::new(path);
    let named = at.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    app_api::refuse_if_moved_on(at, &named, was, version).map_err(OverseerError::ValidationError)
}

/// Save a document the caller holds as text, restoring guarded fields to what was authored.
#[command]
async fn save_overseer_file_from_text(
    path: String,
    content: String,
    guarded: Option<Vec<app_api::GuardedRevert>>,
    original: Option<String>,
    // The same by version, which is all the window holds of a file it last heard of from an
    // instruction's answer - see `app_api::for_the_page`.
    original_version: Option<String>,
) -> Result<()> {
    refuse_if_moved_on(&path, original.as_deref(), original_version.as_deref())?;
    let text = app_api::save_document_from_text(content, guarded.unwrap_or_default())?;
    app_api::write_file_keeping_a_step_back(&path, &text)
        .map_err(|e| OverseerError::IoError(format!("Failed to save file: {}", e)))
}

/// Work out what a command asks as the page that sent it sees: the drawer's pane names the
/// document open beside it in an `Overseer-Open` header, which its document reads as `host/open`,
/// encoded because a header holds Latin-1 alone. The main document's own commands say nothing,
/// and see nothing open beside them. Each command
/// does its work without awaiting anything, so what `environment::beside` holds for this thread
/// holds for the whole of it.
fn beside<T>(request: &tauri::ipc::Request<'_>, f: impl FnOnce() -> T) -> T {
    let open = request
        .headers()
        .get("Overseer-Open")
        .map(|value| percent_encoding::percent_decode(value.as_bytes()).decode_utf8_lossy().into_owned())
        .filter(|path| !path.is_empty())
        .map(|path| app_api::open_beside(&path));
    overseer::environment::beside(open, f)
}

/// The window is the viewer, so its guarded fields are kept under one name.
///
/// The server keeps a viewer's own values against the session its page minted, because several
/// pages reach it. The app has one window, and that window is the only viewer there is.
const THE_WINDOW: &str = "desktop";

/// The arguments a command was sent, as the page wrote them. Read by `page_commands`, which the
/// server reads the same arguments with, so the two cannot take a command differently - which is
/// why the commands below spell out no parameters of their own.
fn args_of(request: &tauri::ipc::Request<'_>) -> Result<serde_json::Value> {
    match request.body() {
        tauri::ipc::InvokeBody::Json(args) => Ok(args.clone()),
        _ => Err(OverseerError::ValidationError("the command's arguments were not sent as JSON".into())),
    }
}

/// One of the page's commands about the window's document, which is named by its path and kept
/// for the window under that path. Answered for the page - see `ForThePage`.
fn on_the_document<T>(
    request: &tauri::ipc::Request<'_>,
    command: impl FnOnce(&serde_json::Value, &str, &str, &str) -> Result<T>,
) -> Result<ForThePage<T>> {
    beside(request, || {
        let args = args_of(request)?;
        let path = args
            .get("path")
            .and_then(|path| path.as_str())
            .ok_or_else(|| OverseerError::ValidationError("'path' is required".into()))?
            .to_string();
        command(&args, &path, &path, THE_WINDOW).map(ForThePage)
    })
}

/// One of the page's commands about a text it sends, which reaches no file.
fn on_the_text<T>(
    request: &tauri::ipc::Request<'_>,
    command: impl FnOnce(&serde_json::Value) -> Result<T>,
) -> Result<ForThePage<T>> {
    beside(request, || command(&args_of(request)?).map(ForThePage))
}

/// Set values, each named by the path of node names the page already speaks in.
///
/// The document is read, changed and written here, rather than being sent up as text to be
/// written over the file. That is what stops a change made elsewhere in the meantime from being
/// thrown away without a word.
#[command]
async fn write_overseer_values(request: tauri::ipc::Request<'_>) -> Result<ForThePage<app_api::ResolvedUpdate>> {
    on_the_document(&request, page_commands::write_values)
}

/// What the page should show now that something else wrote the file. Nothing here tells the page
/// a file moved yet; offered so the page asks both hosts the same things.
#[command]
async fn catch_up_overseer_document(request: tauri::ipc::Request<'_>) -> Result<ForThePage<app_api::ResolvedUpdate>> {
    on_the_document(&request, page_commands::catch_up)
}

#[command]
async fn run_overseer_on_load(request: tauri::ipc::Request<'_>) -> Result<ForThePage<app_api::ResolvedUpdate>> {
    on_the_document(&request, page_commands::run_on_load)
}

#[command]
async fn run_overseer_tick(request: tauri::ipc::Request<'_>) -> Result<ForThePage<app_api::ResolvedUpdate>> {
    on_the_document(&request, page_commands::run_tick)
}

#[command]
async fn show_more_of_overseer_list(request: tauri::ipc::Request<'_>) -> Result<ForThePage<app_api::ResolvedUpdate>> {
    on_the_document(&request, page_commands::show_more)
}

#[command]
async fn read_overseer_tab(request: tauri::ipc::Request<'_>) -> Result<ForThePage<Option<OverseerNode>>> {
    on_the_document(&request, page_commands::read_tab)
}

#[command]
async fn read_overseer_chip_records(
    request: tauri::ipc::Request<'_>,
) -> Result<ForThePage<app_api::ChipRecords>> {
    on_the_document(&request, page_commands::chip_records)
}

#[command]
async fn read_overseer_stub_texts(
    request: tauri::ipc::Request<'_>,
) -> Result<ForThePage<Option<Vec<Option<overseer::tab_stubs::Texts>>>>> {
    on_the_document(&request, page_commands::read_stub_texts)
}

#[command]
async fn read_overseer_formula(request: tauri::ipc::Request<'_>) -> Result<ForThePage<Option<String>>> {
    on_the_document(&request, page_commands::formula_text)
}

#[command]
async fn ensure_overseer_entry(request: tauri::ipc::Request<'_>) -> Result<ForThePage<app_api::ResolvedUpdate>> {
    on_the_document(&request, page_commands::ensure_entry)
}

#[command]
async fn move_overseer_entry(request: tauri::ipc::Request<'_>) -> Result<ForThePage<app_api::ResolvedUpdate>> {
    on_the_document(&request, page_commands::move_entry)
}

#[command]
async fn copy_overseer_entry(request: tauri::ipc::Request<'_>) -> Result<ForThePage<app_api::ResolvedUpdate>> {
    on_the_document(&request, page_commands::copy_entry)
}

#[command]
async fn set_overseer_entry_fields(request: tauri::ipc::Request<'_>) -> Result<ForThePage<app_api::ResolvedUpdate>> {
    on_the_document(&request, page_commands::set_entry_fields)
}

#[command]
async fn run_overseer_event(request: tauri::ipc::Request<'_>) -> Result<ForThePage<app_api::ResolvedUpdate>> {
    on_the_document(&request, page_commands::run_event)
}

/// A document worked out from its text. One nobody has saved yet has no path, and is worked out
/// with no folder; the server, which cannot guess which of its documents a text is, refuses one.
#[command]
async fn parse_overseer_content(request: tauri::ipc::Request<'_>) -> Result<ForThePage<Vec<OverseerNode>>> {
    beside(&request, || {
        let args = args_of(&request)?;
        let path = args.get("path").and_then(|path| path.as_str());
        page_commands::open(&args, path, THE_WINDOW, |_| {}).map(ForThePage)
    })
}

/// The document in a file, worked out from what it says now - see `page_commands::open_file`.
#[command]
async fn open_overseer_document(request: tauri::ipc::Request<'_>) -> Result<ForThePage<page_commands::Opened>> {
    on_the_document(&request, |args, path, document, session| {
        // What the document mounts is found from its folder, as in `load_overseer_file`.
        docmgr::manager::DocumentManager::set_current_document(Some(path));
        page_commands::open_file(args, path, document, session, |_| {})
    })
}

#[command]
async fn parse_overseer_content_selective_with_text(
    request: tauri::ipc::Request<'_>,
) -> Result<ForThePage<app_api::ResolvedDocument>> {
    on_the_text(&request, page_commands::edit_with_text)
}

#[command]
async fn parse_overseer_content_selective_update(
    request: tauri::ipc::Request<'_>,
) -> Result<ForThePage<app_api::ResolvedUpdate>> {
    on_the_text(&request, page_commands::edit_update)
}

#[command]
async fn execute_overseer_event_with_text(
    request: tauri::ipc::Request<'_>,
) -> Result<ForThePage<app_api::ResolvedDocument>> {
    on_the_text(&request, page_commands::text_event_with_text)
}

#[command]
async fn execute_overseer_event_update(request: tauri::ipc::Request<'_>) -> Result<ForThePage<app_api::ResolvedUpdate>> {
    on_the_text(&request, page_commands::text_event_update)
}

/// A document's text and its version, for the page's source editor. The person owns the disk,
/// so any file they opened is theirs to read.
#[command]
async fn read_overseer_source(path: String) -> Result<serde_json::Value> {
    let text = overseer::writelock::read_to_string(&path)
        .map_err(|e| OverseerError::IoError(format!("Failed to read file: {}", e)))?;
    Ok(serde_json::json!({ "version": app_api::version_of(&text), "text": text }))
}

/// And its text written back as given, onto the version it was read at, with one undo step - as
/// the server's `write_overseer_source` does. Text the parser would pass over is refused, with
/// the lines it could not read, rather than written.
#[command]
async fn write_overseer_source(path: String, text: String, version: String) -> Result<serde_json::Value> {
    let unread = app_api::unreadable(&text);
    if !unread.is_empty() {
        return Err(OverseerError::ValidationError(format!("nothing was written: {}", unread.join("; "))));
    }
    refuse_if_moved_on(&path, None, Some(&version))?;
    app_api::write_file_keeping_a_step_back(&path, &text)
        .map_err(|e| OverseerError::IoError(format!("Failed to save file: {}", e)))?;
    Ok(serde_json::json!({ "version": app_api::version_of(&text) }))
}

/// Put the document back the way it was before the last write.
#[command]
async fn undo_overseer_file(path: String) -> Result<serde_json::Value> {
    let (left, left_alone) = app_api::undo_document(&path)?;
    Ok(serde_json::json!({ "undone": path, "steps_left": left, "left_alone": left_alone }))
}

fn main() {
    overseer::environment::set_kind("desktop");
    // Install a panic hook to surface detailed errors in the terminal during development
    std::panic::set_hook(Box::new(|info| {
        eprintln!("\n================= RUST PANIC =================");
        eprintln!("{}", info);
        if let Ok(bt) = std::env::var("RUST_BACKTRACE") {
            if bt != "0" {
                eprintln!("Backtrace enabled (set RUST_BACKTRACE=1)");
            }
        }
        eprintln!("============================================\n");
    }));
    // Set WebView2 fixed version path with debug cache folder
    let debug_cache_folder = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("webview2_debug");

    std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", &debug_cache_folder);

    // Point at a bundled fixed-version WebView2 runtime, but only if one is actually there.
    //
    // Setting this unconditionally pins the app to a path that exists for exactly one build
    // profile: the runtime sits beside the executable, so a `target/debug` build finds it and
    // a `target/release` build does not, failing with "could not find WebView2 runtime" on a
    // machine that has WebView2 installed - because naming a folder here means the installed
    // one is never consulted. The runtime is 565 MB, so copying it per profile is not the
    // answer; finding it where it already lives is.
    const RUNTIME_DIR: &str = "Microsoft.WebView2.FixedVersionRuntime.138.0.3351.95.x64";
    let bundled_runtime = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("webview2").join(RUNTIME_DIR)))
        .filter(|path| path.exists())
        .or_else(|| {
            // Anything built by cargo can use the copy kept in the source tree, whichever
            // profile it was built with.
            let in_source_tree = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("webview2")
                .join(RUNTIME_DIR);
            in_source_tree.exists().then_some(in_source_tree)
        });

    match bundled_runtime {
        Some(path) => std::env::set_var("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", path),
        // Nothing bundled: leave the variable alone so the system-installed runtime is used.
        None => std::env::remove_var("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER"),
    }

    match tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // The icon names the page's build lists, for `host/icons`. The resolver reads the
            // embedded page, and in development the built one in `dist`, where there may be none.
            let names = app
                .asset_resolver()
                .get("icons/index.json".to_string())
                .and_then(|asset| overseer::environment::icon_names(asset.bytes()))
                .unwrap_or_default();
            overseer::environment::set_icons(names);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            load_overseer_file,
            load_overseer_text,
            load_overseer_icon,
            load_overseer_image,
            load_overseer_audio,
            load_overseer_font,
            save_overseer_image,
            save_overseer_audio,
            save_overseer_file,
            save_overseer_file_from_text,
            parse_overseer_content,
            open_overseer_document,
            parse_overseer_content_selective_with_text,
            parse_overseer_content_selective_update,
            undo_overseer_file,
            read_overseer_source,
            write_overseer_source,
            execute_overseer_event_with_text,
            execute_overseer_event_update,
            write_overseer_values,
            catch_up_overseer_document,
            run_overseer_on_load,
            run_overseer_tick,
            show_more_of_overseer_list,
            read_overseer_tab,
            read_overseer_stub_texts,
            read_overseer_chip_records,
            read_overseer_formula,
            run_overseer_event,
            move_overseer_entry,
            copy_overseer_entry,
            set_overseer_entry_fields,
            ensure_overseer_entry,
            drawer_location,
            document_label,
            link_preview,
            settings_read,
            settings_choose,
            report_color_scheme
        ])
        .run(tauri::generate_context!())
    {
        Ok(_) => {}
        Err(e) => {
            eprintln!("Failed to start Overseer application: {}", e);
            eprintln!("This might be due to WebView2 runtime issues.");
            eprintln!("Please try:");
            eprintln!("1. Installing the latest WebView2 runtime from Microsoft");
            eprintln!("2. Running as administrator");
            eprintln!("3. Temporarily disabling antivirus/Windows Defender");
            eprintln!("4. Running from the development environment with `npm run tauri dev`");
            std::process::exit(1);
        }
    }
}
