// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Anadolu Panteri <bilgi@anadolupanteri.org.tr>

//! Altay — a sandboxed, touch-friendly Linux file manager.
//!
//! `main.rs` is the controller: it owns the application state and bridges the
//! Slint UI to the backend modules. All filesystem access goes through
//! [`security::Sandbox`], so the UI can never reach a forbidden path.

mod archive;
mod config;
mod desktop;
mod devices;
mod diller;
mod exo;
mod filesystem;
mod network;
mod permissions;
mod portal;
mod preview;
mod search;
mod security;
mod transfer;
mod trash;
mod userdirs;

use bacak_sdk::dil::{tr, trf};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::SystemTime;

use filesystem::{Entry, SortKey};
use security::{RootKind, Sandbox};
use slint::{ModelRc, SharedString, VecModel};


slint::include_modules!();

thread_local! {
    /// Lets UI-thread callbacks (e.g. the hotplug handler dispatched via
    /// `upgrade_in_event_loop`) reach the app state without capturing the
    /// non-`Send` `Rc` across thread boundaries.
    static APP: RefCell<Option<Rc<RefCell<AppState>>>> = const { RefCell::new(None) };
}

/// Mutable application state, shared between UI callbacks.
struct AppState {
    sandbox: Sandbox,
    current: PathBuf,
    entries: Vec<Entry>,
    selected: HashSet<usize>,
    show_hidden: bool,
    sort: SortKey,
    selection_mode: bool,
    in_trash_view: bool,
    /// In the trash view, the trash record behind each row of `entries`
    /// (same order): rows can share an original path, the record can't.
    trash_items: Vec<trash::TrashedItem>,
    /// Last (entry index, time) tapped — used to distinguish tap from double-tap.
    last_click: Option<(usize, std::time::Instant)>,
    /// Copy/cut clipboard: the staged paths and whether paste should move them.
    clipboard: Option<(Vec<PathBuf>, transfer::Kind)>,
    transfers: transfer::Manager,
    /// How many transfers had finished at the last poll (to trigger a reload).
    last_terminal: usize,
    /// Live filename index for the home tree (fast search).
    index: Option<search::Index>,
    /// Path currently shown in the preview pane (target of chmod actions).
    preview_path: Option<PathBuf>,
    /// (mtime, size) of the previewed entry when it was loaded, to notice a
    /// change on disk and reload the pane.
    preview_stamp: Option<(Option<SystemTime>, u64)>,
    /// Bumped by each preview load; its content is read off the UI thread
    /// and only shown if no newer load came after it (see [`fill_preview`]).
    preview_req: u64,
    /// A chmod that was refused for lack of ownership, awaiting elevation.
    pending_chmod: Option<(PathBuf, u32)>,
    /// File currently shown in the "Open With" dialog.
    open_with_path: Option<PathBuf>,
    /// If Some, we're in archive-browser mode for this archive file.
    archive_path: Option<PathBuf>,
    /// Cancel flag for an in-flight compress operation. Set to `true` by the
    /// cancel button to abort the background thread.
    compress_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// Set while `entries` is the plain listing of `current` (not search,
    /// trash, archive or category results) — only then is it live-refreshed.
    listing: bool,
    /// The folder `entries` was listed from, while `listing` is set.
    listed_dir: Option<PathBuf>,
    /// Latest folder listing requested, and the latest one applied (see
    /// [`request_listing`]).
    list_req: u64,
    list_done: u64,
    /// Live refresh of the listed directory (see [`filesystem::watch`]).
    dir_watch: Option<filesystem::watch::DirWatch>,
    /// Destructive action waiting for the confirm dialog.
    pending_confirm: Option<Confirm>,
    /// Item counts shown for sub-folders, keyed by path and the folder's
    /// mtime (which changes when entries are added, removed or renamed).
    child_counts: HashMap<PathBuf, (SystemTime, usize)>,
    /// Bumped on every view rebuild, so a background count started for an
    /// older view is dropped instead of being patched into the current one.
    view_gen: Arc<AtomicU64>,
    /// Paths of the last trash action, while it can still be undone.
    undo_trash: Option<Vec<PathBuf>>,
    /// Bumped with each new undoable action so an older expiry timer leaves
    /// a newer undo alone.
    undo_gen: u64,
    /// Bumped each time the Recent view is requested; a background scan
    /// only fills the view if it is still the latest request.
    recent_req: u64,
    /// Latest folder navigation, and the latest one entered: its path is
    /// checked off the UI thread and only applied if no other navigation or
    /// view came after it (see [`navigate`]).
    nav_req: u64,
    nav_done: u64,
    /// Network shares (by URI) and udisks2 volumes (by object path) being
    /// mounted or ejected (see [`mount_in_background`],
    /// [`volume_in_background`]).
    mounting: HashSet<String>,
    /// A roots scan is running; what to call when it is applied, and the
    /// requests that came in meanwhile (see [`reload_roots_then`]).
    roots_busy: bool,
    roots_done: Vec<RootsDone>,
    roots_next: Option<Vec<RootsDone>>,
}

/// A destructive action that runs only after the user confirms it.
enum Confirm {
    /// Move these paths to the trash (captured when asking, so a live refresh
    /// while the dialog is open cannot change the target).
    Trash(Vec<PathBuf>),
    /// Delete these paths for good (on a network share: no trash there).
    Delete(Vec<PathBuf>),
    /// Permanently delete everything in the trash.
    EmptyTrash,
    /// Accept a server's certificate no known authority signed, then mount
    /// the share again (`done` as the first attempt had it).
    TrustCertificate { conn: network::Connection, secret: Secret, host: String, port: u16, fingerprint: String, done: MountDone },
}

/// What a mount does on the UI thread when it finished.
type MountDone = Box<dyn FnOnce(&MainWindow, &Rc<RefCell<AppState>>, network::Connection, Result<PathBuf, network::NetworkError>) + Send>;

impl AppState {
    fn new(sandbox: Sandbox) -> Self {
        let current = sandbox.home().into_path_buf();
        AppState {
            sandbox,
            current,
            entries: Vec::new(),
            selected: HashSet::new(),
            show_hidden: false,
            sort: SortKey::Name,
            selection_mode: false,
            in_trash_view: false,
            trash_items: Vec::new(),
            last_click: None,
            clipboard: None,
            transfers: transfer::Manager::new(),
            last_terminal: 0,
            index: None,
            preview_path: None,
            preview_stamp: None,
            preview_req: 0,
            pending_chmod: None,
            open_with_path: None,
            archive_path: None,
            compress_cancel: None,
            listing: false,
            listed_dir: None,
            list_req: 0,
            list_done: 0,
            dir_watch: None,
            pending_confirm: None,
            child_counts: HashMap::new(),
            view_gen: Arc::new(AtomicU64::new(0)),
            undo_trash: None,
            undo_gen: 0,
            recent_req: 0,
            nav_req: 0,
            nav_done: 0,
            mounting: HashSet::new(),
            roots_busy: false,
            roots_done: Vec::new(),
            roots_next: None,
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    bacak_sdk::dil::baslat(diller::KATALOGLAR);
    // Quiet zbus's very chatty socket-level INFO logs by default.
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("info,zbus=warn,tracing=warn"),
    )
    .init();

    network::netfs::clear_stale();
    let sandbox = Sandbox::from_env();
    // First run after install: localise the XDG user directories to Turkish
    // names (create if missing, rename an English counterpart if present) so
    // the sidebar categories land on real, correctly-named folders.
    userdirs::ensure_localized(&sandbox.home().into_path_buf());
    // Start building the home filename index in the background for fast search.
    let index = search::Index::build(&sandbox, sandbox.home().into_path_buf());
    let state = Rc::new(RefCell::new(AppState::new(sandbox)));
    state.borrow_mut().index = index;

    // Apply persisted preferences.
    let cfg = config::load();
    state.borrow_mut().show_hidden = cfg.prefs.show_hidden;

    APP.with(|a| *a.borrow_mut() = Some(state.clone()));

    let _ = slint::set_xdg_app_id("altay");
    let ui = MainWindow::new()?;
    if let Some(img) = load_file_icon("folder") {
        ui.set_new_folder_icon(img);
    }
    ui.set_view_mode(0);
    ui.set_grid_scale(cfg.prefs.grid_scale.clamp(0.6, 2.2));
    ui.set_show_hidden_pref(cfg.prefs.show_hidden);
    ui.set_compress_builds_hint(SharedString::from(archive::exclude::BUILD_OUTPUTS.join(", ")));
    // Dark mode is desktop-wide (BacakOsSDK): read it now, follow changes made
    // in the Control Center or any other app.
    ui.global::<Theme>().set_dark(bacak_sdk::Gorunum::load().koyu);
    {
        let ui_w = ui.as_weak();
        bacak_sdk::gorunum::izle(move |g| {
            let _ = ui_w.upgrade_in_event_loop(move |ui| ui.global::<Theme>().set_dark(g.koyu));
        });
    }
    ui.set_lang_names(ModelRc::new(VecModel::from(
        std::iter::once("").chain(bacak_sdk::dil::DILLER.iter().map(|(_, ad)| *ad)).map(SharedString::from).collect::<Vec<_>>(),
    )));
    apply_language(&ui);
    sync_connections(&ui);

    // Sidebar storage rows and volumes: scanned off the UI thread (see
    // `reload_roots`), once the event loop runs.
    {
        let weak = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(150), move || {
            if let Some(ui) = weak.upgrade() {
                reload_roots(&ui);
            }
        });
    }

    // Live device hotplug: rebuild the sandbox roots (which pick up new mount
    // points) and the sidebar whenever udisks2 reports a change.
    {
        let weak = ui.as_weak();
        devices::monitor(move || {
            let _ = weak.upgrade_in_event_loop(|ui| reload_roots(&ui));
        });
    }

    // Live refresh: files added/removed/renamed in the listed directory by
    // another app (or another Altay window) show up without pressing F5.
    {
        let weak = ui.as_weak();
        state.borrow_mut().dir_watch = filesystem::watch::DirWatch::new(move || {
            let _ = weak.upgrade_in_event_loop(|ui| {
                APP.with(|a| {
                    if let Some(state) = a.borrow().as_ref() {
                        live_reload(&ui, state);
                    }
                });
            });
        });
    }

    // ---- Wire callbacks -----------------------------------------------------
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_navigate(move |path| {
            if let Some(ui) = ui_w.upgrade() {
                navigate(&ui, &st, path.as_str());
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_open_entry(move |idx| {
            if let Some(ui) = ui_w.upgrade() {
                open_entry(&ui, &st, idx as usize);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_toggle_entry(move |idx| {
            if let Some(ui) = ui_w.upgrade() {
                {
                    let mut s = st.borrow_mut();
                    let i = idx as usize;
                    if s.selected.contains(&i) {
                        s.selected.remove(&i);
                    } else {
                        s.selected.insert(i);
                    }
                }
                refresh_view(&ui, &st);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_go_up(move || {
            if let Some(ui) = ui_w.upgrade() {
                // If in archive-browser mode, exit back to the folder containing the archive.
                let arc = st.borrow().archive_path.clone();
                if let Some(arc_path) = arc {
                    st.borrow_mut().archive_path = None;
                    ui.set_in_archive(false);
                    let parent = arc_path.parent().map(PathBuf::from).unwrap_or_else(|| st.borrow().current.clone());
                    navigate(&ui, &st, &parent.to_string_lossy());
                } else {
                    let parent = st.borrow().current.parent().map(PathBuf::from);
                    if let Some(p) = parent {
                        navigate(&ui, &st, &p.to_string_lossy());
                    }
                }
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_go_down(move || {
            let Some(ui) = ui_w.upgrade() else { return };
            // Enter the first selected directory, or first directory in the listing.
            let target = {
                let s = st.borrow();
                let selected_dir = s.selected.iter()
                    .filter_map(|&i| s.entries.get(i))
                    .find(|e| e.is_dir)
                    .map(|e| e.path.clone());
                selected_dir.or_else(|| {
                    s.entries.iter().find(|e| e.is_dir).map(|e| e.path.clone())
                })
            };
            if let Some(path) = target {
                navigate(&ui, &st, &path.to_string_lossy());
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_go_home(move || {
            if let Some(ui) = ui_w.upgrade() {
                let home = st.borrow().sandbox.home().into_path_buf();
                navigate(&ui, &st, &home.to_string_lossy());
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_refresh(move || {
            if let Some(ui) = ui_w.upgrade() {
                reload_roots(&ui); // pick up newly-mounted devices manually too
                // Like a live refresh, keep the selection (and so the preview
                // pane, which describes it) on the re-read rows.
                let keep = {
                    let s = st.borrow();
                    s.selected.iter().filter_map(|&i| s.entries.get(i)).map(|e| e.path.clone()).collect()
                };
                request_listing(&ui, &st, keep, true);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        ui.on_toggle_fullscreen(move || {
            if let Some(ui) = ui_w.upgrade() {
                let w = ui.window();
                w.set_fullscreen(!w.is_fullscreen());
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_do_search(move |term| {
            if let Some(ui) = ui_w.upgrade() {
                run_search(&ui, &st, term.as_str());
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_new_folder(move || {
            if let Some(ui) = ui_w.upgrade() {
                make_new_folder(&ui, &st);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_trash_selected(move || {
            if let Some(ui) = ui_w.upgrade() {
                trash_selected(&ui, &st);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_compress_selected(move || {
            if let Some(ui) = ui_w.upgrade() {
                compress_selected(&ui, &st);
            }
        });
    }
    {
        let st = state.clone();
        ui.on_cancel_compress(move || {
            if let Some(c) = st.borrow().compress_cancel.as_ref() {
                c.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_restore_selected(move || {
            if let Some(ui) = ui_w.upgrade() {
                restore_selected(&ui, &st);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_empty_trash(move || {
            if let Some(ui) = ui_w.upgrade() {
                empty_trash(&ui, &st);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_extract_selected(move || {
            if let Some(ui) = ui_w.upgrade() {
                extract_selected(&ui, &st);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_extract_archive(move || {
            if let Some(ui) = ui_w.upgrade() {
                extract_from_archive_view(&ui, &st);
            }
        });
    }
    {
        let st = state.clone();
        let ui_w = ui.as_weak();
        ui.on_copy_selected(move || {
            if let Some(ui) = ui_w.upgrade() {
                stage_clipboard(&ui, &st, transfer::Kind::Copy);
            }
        });
    }
    {
        let st = state.clone();
        let ui_w = ui.as_weak();
        ui.on_cut_selected(move || {
            if let Some(ui) = ui_w.upgrade() {
                stage_clipboard(&ui, &st, transfer::Kind::Move);
            }
        });
    }
    {
        let st = state.clone();
        let ui_w = ui.as_weak();
        ui.on_paste(move || {
            if let Some(ui) = ui_w.upgrade() {
                paste(&ui, &st);
            }
        });
    }
    {
        let st = state.clone();
        ui.on_pause_transfer(move |id| st.borrow().transfers.pause(id as u64));
    }
    {
        let st = state.clone();
        ui.on_resume_transfer(move |id| st.borrow().transfers.resume(id as u64));
    }
    {
        let st = state.clone();
        ui.on_cancel_transfer(move |id| st.borrow().transfers.cancel(id as u64));
    }
    {
        let st = state.clone();
        let ui_w = ui.as_weak();
        ui.on_clear_transfers(move || {
            st.borrow().transfers.clear_finished();
            if let Some(ui) = ui_w.upgrade() {
                sync_transfers(&ui, &st);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        ui.on_toggle_preview(move || {
            if let Some(ui) = ui_w.upgrade() {
                ui.set_show_preview(!ui.get_show_preview());
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_chmod_toggle_exec(move || {
            if let Some(ui) = ui_w.upgrade() {
                chmod_toggle_exec(&ui, &st);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_chmod_as_admin(move || {
            if let Some(ui) = ui_w.upgrade() {
                chmod_as_admin(&ui, &st);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_import_files(move || {
            if let Some(ui) = ui_w.upgrade() {
                import_files(&ui, &st);
            }
        });
    }
    // Context-menu actions.
    macro_rules! ctx_handler {
        ($setter:ident, $func:ident) => {{
            let ui_w = ui.as_weak();
            let st = state.clone();
            ui.$setter(move || {
                if let Some(ui) = ui_w.upgrade() {
                    $func(&ui, &st);
                }
            });
        }};
    }
    ctx_handler!(on_ctx_open, ctx_open);
    ctx_handler!(on_ctx_copy, ctx_copy);
    ctx_handler!(on_ctx_cut, ctx_cut);
    ctx_handler!(on_ctx_rename, ctx_rename);
    ctx_handler!(on_ctx_compress, ctx_compress);
    ctx_handler!(on_ctx_extract, ctx_extract);
    ctx_handler!(on_ctx_trash, ctx_trash);
    ctx_handler!(on_do_rename, do_rename);
    ctx_handler!(on_open_with_dialog, open_with_dialog);
    ctx_handler!(on_key_rename, key_rename);
    ctx_handler!(on_confirm_accepted, confirm_accepted);
    ctx_handler!(on_do_compress, do_compress);
    ctx_handler!(on_undo_action, undo_trash);
    ctx_handler!(on_confirm_cancelled, confirm_cancelled);
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_rename_selected(move || {
            if let Some(ui) = ui_w.upgrade() {
                let first = st.borrow().selected.iter().min().copied();
                if let Some(i) = first {
                    ui.global::<ContextState>().set_index(i as i32);
                    ctx_rename(&ui, &st);
                }
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_open_with_selected(move || {
            if let Some(ui) = ui_w.upgrade() {
                let first = st.borrow().selected.iter().min().copied();
                if let Some(i) = first {
                    ui.global::<ContextState>().set_index(i as i32);
                    open_with_dialog(&ui, &st);
                }
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_ow_pick(move |id| {
            if let Some(ui) = ui_w.upgrade() {
                ow_pick(&ui, &st, id.as_str());
            }
        });
    }
    ctx_handler!(on_select_all, select_all);
    ctx_handler!(on_clear_selection, clear_selection);
    {
        // Persist the grid zoom level when it changes.
        ui.on_grid_scale_changed(move |scale| {
            let mut cfg = config::load();
            cfg.prefs.grid_scale = scale;
            let _ = config::save(&cfg);
        });
    }
    {
        let ui_w = ui.as_weak();
        ui.on_open_connect_dialog(move || {
            if let Some(ui) = ui_w.upgrade() {
                open_connect_dialog(&ui);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        ui.on_cancel_connect(move || {
            if let Some(ui) = ui_w.upgrade() {
                ui.set_show_connect(false);
                ui.set_connect_password(SharedString::from(""));
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_do_connect(move || {
            if let Some(ui) = ui_w.upgrade() {
                do_connect(&ui, &st);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_open_connection(move |uri| {
            if let Some(ui) = ui_w.upgrade() {
                open_connection(&ui, &st, uri.as_str());
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_mount_volume(move |obj| {
            if let Some(ui) = ui_w.upgrade() {
                let obj = obj.to_string();
                ui.set_status_text(SharedString::from(tr("Bağlanıyor…")));
                volume_in_background(&ui, &st, obj.clone(), move || devices::mount(&obj), |ui, _, result| match result {
                    Ok(mp) => {
                        // Navigate once the sandbox trusts the new mount point.
                        reload_roots_then(ui, move |ui, state| navigate(ui, state, &mp.to_string_lossy()));
                    }
                    Err(e) => ui.set_status_text(SharedString::from(trf("Bağlama başarısız: {}", &[&e]))),
                });
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_unmount_volume(move |obj| {
            if let Some(ui) = ui_w.upgrade() {
                let obj = obj.to_string();
                ui.set_status_text(SharedString::from(tr("Çıkarılıyor…")));
                volume_in_background(&ui, &st, obj.clone(), move || devices::unmount(&obj), |ui, _, result| match result {
                    Ok(()) => reload_roots_then(ui, |ui, _| ui.set_status_text(SharedString::from(tr("Çıkarıldı")))),
                    Err(e) => ui.set_status_text(SharedString::from(trf("Çıkarma başarısız: {}", &[&e]))),
                });
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_perform_drop(move || {
            if let Some(ui) = ui_w.upgrade() {
                let ds = ui.global::<DragState>();
                let source_index = ds.get_source_index();
                let target = ds.get_target_path().to_string();
                perform_drop(&ui, &st, source_index, &target);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        ui.on_set_view(move |mode| {
            if let Some(ui) = ui_w.upgrade() {
                ui.set_view_mode(mode);
                let mut cfg = config::load();
                cfg.prefs.view_mode = mode;
                let _ = config::save(&cfg);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_set_show_hidden(move |show| {
            state_set_show_hidden(&st, show);
            let mut cfg = config::load();
            cfg.prefs.show_hidden = show;
            let _ = config::save(&cfg);
            if let Some(ui) = ui_w.upgrade() {
                show_listing(&ui, &st);
            }
        });
    }
    {
        // Altay's theme switch changes it for the whole desktop; the IPC call
        // may wait for its timeout, so keep it off the UI thread.
        ui.on_set_dark(move |dark| {
            std::thread::spawn(move || {
                if let Err(e) = bacak_sdk::gorunum::ayarla(dark) {
                    log::warn!("koyu mod ayarlanamadı: {e}");
                }
            });
        });
    }
    {
        let ui_w = ui.as_weak();
        ui.set_app_version(bacak_sdk::surum!().into());
        ui.on_open_link(|a| bacak_sdk::hakkinda::adres_ac(&a));
        let st = state.clone();
        ui.on_set_language(move |i| {
            bacak_sdk::dil::sec(if i <= 0 { "" } else { bacak_sdk::dil::DILLER.get(i as usize - 1).map_or("", |(k, _)| *k) });
            if let Some(ui) = ui_w.upgrade() {
                apply_language(&ui);
                refresh_view(&ui, &st);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_toggle_selection_mode(move || {
            if let Some(ui) = ui_w.upgrade() {
                let on = {
                    let mut s = st.borrow_mut();
                    s.selection_mode = !s.selection_mode;
                    if !s.selection_mode {
                        s.selected.clear();
                    }
                    s.selection_mode
                };
                ui.set_selection_mode(on);
                refresh_view(&ui, &st);
            }
        });
    }

    // Poll the transfer manager so the queue panel stays live and finished
    // pastes refresh the listing. The timer must outlive `run()`.
    let poll_timer = slint::Timer::default();
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        poll_timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(250),
            move || {
                if let Some(ui) = ui_w.upgrade() {
                    // Only touch the model while transfers exist (cheap otherwise).
                    let has_any = !st.borrow().transfers.snapshots().is_empty();
                    if has_any {
                        sync_transfers(&ui, &st);
                    }
                }
            },
        );
    }

    // ---- Samsung-style new callbacks ----------------------------------------
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_navigate_category(move |cat| {
            if let Some(ui) = ui_w.upgrade() {
                let home = st.borrow().sandbox.home().into_path_buf();
                // Archives has no dedicated XDG folder — show a home-wide
                // filtered view of archive files instead of falling back to
                // the raw home listing.
                if cat.as_str() == "archives" {
                    show_category_files(&ui, &st, &home, search::Category::Archives);
                } else {
                    let dir = xdg_dir_for_category(cat.as_str(), &home);
                    navigate(&ui, &st, &dir.to_string_lossy());
                }
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_show_recent(move || {
            if let Some(ui) = ui_w.upgrade() {
                show_recent(&ui, &st);
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        ui.on_sort_by_column(move |col| {
            if let Some(ui) = ui_w.upgrade() {
                let key = match col.as_str() {
                    "date" => SortKey::Modified,
                    "type" => SortKey::Kind,
                    "size" => SortKey::Size,
                    _      => SortKey::Name,
                };
                st.borrow_mut().sort = key;
                show_listing(&ui, &st);
            }
        });
    }

    // Initial disk usage.
    {
        let home = state.borrow().sandbox.home().into_path_buf();
        ui.set_disk_usage(build_disk_usage(&home));
    }

    // Initial load. Deferred so the window paints its first frame before the
    // directory listing and icon loading run — without this, nothing appears
    // on screen until the listing finishes.
    {
        let ui_w = ui.as_weak();
        let st = state.clone();
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(ui) = ui_w.upgrade() {
                show_listing(&ui, &st);
            }
        });
    }
    ui.run()?;
    network::netfs::unmount_all();
    Ok(())
}

// ---- Controller actions -----------------------------------------------------

fn navigate(ui: &MainWindow, state: &Rc<RefCell<AppState>>, target: &str) {
    let req = {
        let mut s = state.borrow_mut();
        s.nav_req += 1;
        s.nav_req
    };
    if target == "trash://" {
        load_trash(ui, state);
        return;
    }
    // A network URI in the path bar (smb://, sftp://, …) triggers a gvfs mount.
    if let Some((scheme, _)) = target.split_once("://") {
        if network::Protocol::from_scheme(scheme).is_some() {
            mount_uri(ui, state, target);
            return;
        }
    }
    // Resolving canonicalises the path, which stats every component: on a
    // stalled network mount or a sleeping USB disk that alone can hang, so
    // it runs off the UI thread like the listing itself.
    let sandbox = state.borrow().sandbox.clone();
    let target = target.to_string();
    let weak = ui.as_weak();
    std::thread::Builder::new()
        .name("resolve-dir".into())
        .spawn(move || {
            let result = sandbox.resolve(&target);
            let _ = weak.upgrade_in_event_loop(move |ui| {
                APP.with(|a| {
                    if let Some(state) = a.borrow().as_ref() {
                        if state.borrow().nav_req == req {
                            enter_dir(&ui, state, result);
                        }
                    }
                });
            });
        })
        .ok();
    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(200), move || {
        let Some(ui) = weak.upgrade() else { return };
        APP.with(|a| {
            if let Some(state) = a.borrow().as_ref() {
                let s = state.borrow();
                // Still resolving: neither entered nor superseded yet.
                if s.nav_req == req && s.nav_done != req {
                    ui.set_status_text(loading_text());
                }
            }
        });
    });
}

/// Show a folder [`navigate`] resolved, or why it can't be opened.
fn enter_dir(ui: &MainWindow, state: &Rc<RefCell<AppState>>, result: Result<security::SafePath, security::AccessDenied>) {
    {
        let mut s = state.borrow_mut();
        s.nav_done = s.nav_req;
    }
    match result {
        Ok(safe) => {
            {
                let mut s = state.borrow_mut();
                s.current = safe.into_path_buf();
                s.in_trash_view = false;
                s.archive_path = None;
                s.selected.clear();
            }
            show_listing(ui, state);
        }
        Err(e) => {
            ui.set_status_text(SharedString::from(trf("Erişim reddedildi: {}", &[&e])));
        }
    }
}

/// Mount a network share from a URI typed in the path bar. Uses a keyring
/// password if one is saved; otherwise opens the credential dialog on failure.
fn mount_uri(ui: &MainWindow, state: &Rc<RefCell<AppState>>, uri: &str) {
    let Some(conn) = network::Connection::from_uri(uri) else {
        ui.set_status_text(SharedString::from(trf("Geçersiz ağ adresi: {}", &[&uri])));
        return;
    };
    let key = conn.uri();
    mount_in_background(ui, state, conn, Secret::Keyring(key), |ui, _, conn, result| match result {
        Ok(local) => {
            persist_connection(&conn);
            sync_connections(ui);
            reload_roots_then(ui, move |ui, state| navigate(ui, state, &local.to_string_lossy()));
        }
        Err(e) => open_connect_prefilled(ui, &conn.uri(), conn.username.as_deref(), &e),
    });
}

/// Mount or eject the udisks2 volume `obj` off the UI thread — udisks2
/// answers only once the disk has spun up, the filesystem was checked or
/// PolicyKit asked for a password — then call `done` on the UI thread. A
/// second request for a volume already busy is ignored.
fn volume_in_background<T: Send + 'static>(
    ui: &MainWindow,
    state: &Rc<RefCell<AppState>>,
    obj: String,
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(&MainWindow, &Rc<RefCell<AppState>>, T) + Send + 'static,
) {
    if !state.borrow_mut().mounting.insert(obj.clone()) {
        return;
    }
    let weak = ui.as_weak();
    std::thread::Builder::new()
        .name("volume".into())
        .spawn(move || {
            let result = work();
            let _ = weak.upgrade_in_event_loop(move |ui| {
                APP.with(|a| {
                    if let Some(state) = a.borrow().as_ref() {
                        state.borrow_mut().mounting.remove(&obj);
                        done(&ui, state, result);
                    }
                });
            });
        })
        .ok();
}

/// Where [`mount_in_background`] gets the password.
enum Secret {
    /// The keyring entry under this key, if any.
    Keyring(String),
    /// Typed in the connect dialog; stored in the keyring on success if `save`.
    Typed { password: String, save: bool },
}

/// Mount `conn` off the UI thread — `gio mount` waits for the server (many
/// seconds for an unreachable host) and the keyring can block on an unlock
/// prompt — then call `done` on the UI thread. A second request for a share
/// already being mounted is ignored: gio would fail it as "already mounted".
fn mount_in_background(
    ui: &MainWindow,
    state: &Rc<RefCell<AppState>>,
    conn: network::Connection,
    secret: Secret,
    done: impl FnOnce(&MainWindow, &Rc<RefCell<AppState>>, network::Connection, Result<PathBuf, network::NetworkError>) + Send + 'static,
) {
    let uri = conn.uri();
    if !state.borrow_mut().mounting.insert(uri.clone()) {
        return;
    }
    ui.set_status_text(SharedString::from(trf("{} sunucusuna bağlanılıyor…", &[&conn.host])));
    let weak = ui.as_weak();
    std::thread::Builder::new()
        .name("net-mount".into())
        .spawn(move || {
            let result = match &secret {
                Secret::Keyring(key) => network::mount(&conn, network::load_secret(key).as_deref()),
                Secret::Typed { password, save } => {
                    let pw = (!password.is_empty()).then_some(password.as_str());
                    let result = network::mount(&conn, pw);
                    if result.is_ok() && *save && !password.is_empty() {
                        network::store_secret(&conn.uri(), password);
                    }
                    result
                }
            };
            let _ = weak.upgrade_in_event_loop(move |ui| {
                APP.with(|a| {
                    if let Some(state) = a.borrow().as_ref() {
                        state.borrow_mut().mounting.remove(&uri);
                        if result.is_err() {
                            ui.set_status_text(SharedString::new()); // drop "Connecting…"
                        }
                        match result {
                            Err(network::NetworkError::UnknownCertificate { host, port, fingerprint }) => {
                                ask_trust_certificate(&ui, state, conn, secret, host, port, fingerprint, Box::new(done));
                            }
                            result => done(&ui, state, conn, result),
                        }
                    }
                });
            });
        })
        .ok();
}

/// Import files chosen through the file-chooser portal into the current folder.
/// The sources are portal-authorized (they may live outside the sandbox); the
/// destination is the current sandboxed directory, validated as usual.
fn import_files(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let files = portal::pick_files();
    if files.is_empty() {
        ui.set_status_text(SharedString::from(tr("İçe aktarılan yok")));
        return;
    }
    let dir = state.borrow().current.clone();
    let mut ok = 0usize;
    let mut last_err = String::new();
    for src in &files {
        let Some(name) = src.file_name() else { continue };
        let stem = std::path::Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
        let ext = std::path::Path::new(name).extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
        let dst = unique_path(&dir, &stem, &ext);
        // Validate only the destination; the source is authorized by the portal.
        match state.borrow().sandbox.resolve_for_create(&dst) {
            Ok(safe) => match copy_external(src, safe.as_path()) {
                Ok(()) => ok += 1,
                Err(e) => last_err = e.to_string(),
            },
            Err(e) => last_err = e.to_string(),
        }
    }
    if last_err.is_empty() {
        ui.set_status_text(SharedString::from(trf("{} öğe içe aktarıldı", &[&ok])));
    } else {
        ui.set_status_text(SharedString::from(trf("{}/{} içe aktarıldı — {}", &[&ok, &files.len(), &last_err])));
    }
    reload(ui, state);
}

/// Recursively copy a portal-authorized source (possibly outside the sandbox)
/// to a sandbox-validated destination.
fn copy_external(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(src)?;
    if meta.is_dir() {
        std::fs::create_dir_all(dst)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            copy_external(&entry.path(), &dst.join(entry.file_name()))?;
        }
    } else {
        std::fs::copy(src, dst)?;
    }
    Ok(())
}

// ---- Context-menu actions ---------------------------------------------------

/// The entry index the context menu targets (read from the Slint global).
fn ctx_target(ui: &MainWindow) -> Option<usize> {
    let i = ui.global::<ContextState>().get_index();
    (i >= 0).then_some(i as usize)
}

/// Make `idx` the sole selection (context actions reuse the selection-based ops).
fn select_one(state: &Rc<RefCell<AppState>>, idx: usize) {
    let mut s = state.borrow_mut();
    s.selected.clear();
    s.selected.insert(idx);
}

fn ctx_open(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    if let Some(i) = ctx_target(ui) {
        open_entry_real(ui, state, i);
    }
}

fn ctx_copy(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    if let Some(i) = ctx_target(ui) {
        select_one(state, i);
        stage_clipboard(ui, state, transfer::Kind::Copy);
    }
}

fn ctx_cut(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    if let Some(i) = ctx_target(ui) {
        select_one(state, i);
        stage_clipboard(ui, state, transfer::Kind::Move);
    }
}

fn ctx_compress(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    if let Some(i) = ctx_target(ui) {
        select_one(state, i);
        compress_selected(ui, state);
    }
}

fn ctx_extract(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    if let Some(i) = ctx_target(ui) {
        select_one(state, i);
        extract_selected(ui, state);
    }
}

fn ctx_trash(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    if let Some(i) = ctx_target(ui) {
        select_one(state, i);
        trash_selected(ui, state);
    }
}

/// Populate and show the "Open With" dialog for the context-menu target.
fn open_with_dialog(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let Some(i) = ctx_target(ui) else { return };
    let (path, name) = match state.borrow().entries.get(i) {
        Some(e) => (e.path.clone(), e.name.clone()),
        None => return,
    };
    let apps = exo::apps_for(&state.borrow().sandbox, &path).unwrap_or_default();
    if apps.is_empty() {
        ui.set_status_text(SharedString::from(tr("Bu dosya için uygulama bulunamadı")));
        return;
    }
    let default_id = exo::mime_type(&path).and_then(|m| exo::default_app(&m));
    let models: Vec<AppModel> = apps
        .iter()
        .map(|a| {
            let icon = exo::icon_path(a).and_then(|p| slint::Image::load_from_path(&p).ok());
            AppModel {
                id: SharedString::from(a.id.clone()),
                name: SharedString::from(a.name.clone()),
                is_default: default_id.as_deref() == Some(a.id.as_str()),
                has_icon: icon.is_some(),
                icon: icon.unwrap_or_default(),
            }
        })
        .collect();
    state.borrow_mut().open_with_path = Some(path);
    ui.set_open_with_apps(ModelRc::new(VecModel::from(models)));
    ui.set_ow_title(SharedString::from(trf("“{}” şununla aç", &[&name])));
    ui.set_ow_set_default(false);
    ui.set_show_open_with(true);
}

/// The user picked an application in the "Open With" dialog.
fn ow_pick(ui: &MainWindow, state: &Rc<RefCell<AppState>>, app_id: &str) {
    let Some(path) = state.borrow().open_with_path.clone() else { return };
    if ui.get_ow_set_default() {
        if let Some(mime) = exo::mime_type(&path) {
            let _ = exo::set_default(&mime, app_id);
        }
    }
    let res = exo::open_with(&state.borrow().sandbox, &path, app_id);
    ui.set_show_open_with(false);
    match res {
        Ok(()) => ui.set_status_text(SharedString::from(trf("{} ile açılıyor…", &[&app_id]))),
        Err(e) => ui.set_status_text(SharedString::from(trf("Açma başarısız: {}", &[&e]))),
    }
}

/// Open the rename dialog prefilled with the target's current name.
fn ctx_rename(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    if let Some(i) = ctx_target(ui) {
        if let Some(e) = state.borrow().entries.get(i) {
            ui.set_rename_text(SharedString::from(e.name.clone()));
            ui.set_show_rename(true);
        }
    }
}

/// Apply the rename from the dialog (uses `filesystem::rename`, sandbox-checked).
fn do_rename(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let Some(i) = ctx_target(ui) else {
        ui.set_show_rename(false);
        return;
    };
    let new_name = ui.get_rename_text().to_string();
    let Some(path) = state.borrow().entries.get(i).map(|e| e.path.clone()) else {
        ui.set_show_rename(false);
        return;
    };
    let res = filesystem::rename(&state.borrow().sandbox, &path, &new_name);
    match res {
        Ok(_) => {
            ui.set_show_rename(false);
            reload(ui, state);
            ui.set_status_text(SharedString::from(trf("{} olarak yeniden adlandırıldı", &[&new_name])));
        }
        Err(e) => ui.set_status_text(SharedString::from(trf("Yeniden adlandırma başarısız: {}", &[&e]))),
    }
}

/// Toggle whether dotfiles are listed.
fn state_set_show_hidden(state: &Rc<RefCell<AppState>>, show: bool) {
    state.borrow_mut().show_hidden = show;
}

// ---- Keyboard-shortcut helpers ----------------------------------------------

/// F2: rename the first selected entry (reuses the context-menu rename dialog).
fn key_rename(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let first = state.borrow().selected.iter().min().copied();
    if let Some(i) = first {
        ui.global::<ContextState>().set_index(i as i32);
        ctx_rename(ui, state);
    } else {
        ui.set_status_text(SharedString::from(tr("Yeniden adlandırmak için bir öğe seçin (F2)")));
    }
}

/// Ctrl+A: select every entry in the current listing.
fn select_all(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    {
        let mut s = state.borrow_mut();
        let n = s.entries.len();
        s.selected = (0..n).collect();
    }
    refresh_view(ui, state);
}

/// Esc: clear the current selection.
fn clear_selection(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    state.borrow_mut().selected.clear();
    refresh_view(ui, state);
}

/// Convert a saved connection record into a live [`network::Connection`].
fn saved_to_conn(s: &config::SavedConnection) -> Option<network::Connection> {
    Some(network::Connection {
        name: s.name.clone(),
        protocol: s.protocol()?,
        host: s.host.clone(),
        port: s.port,
        share: s.share.clone(),
        username: s.username.clone(),
    })
}

/// Refresh the sidebar's saved-connection list from the config.
fn sync_connections(ui: &MainWindow) {
    let cfg = config::load();
    let models: Vec<ConnModel> = cfg
        .connections
        .iter()
        .filter_map(|s| {
            let conn = saved_to_conn(s)?;
            let name = if s.name.is_empty() { conn.host.clone() } else { s.name.clone() };
            Some(ConnModel {
                name: SharedString::from(name),
                uri: SharedString::from(conn.uri()),
            })
        })
        .collect();
    ui.set_connections(ModelRc::new(VecModel::from(models)));
}

/// Open the connect dialog with empty fields.
fn open_connect_dialog(ui: &MainWindow) {
    ui.set_connect_address(SharedString::from(""));
    ui.set_connect_user(SharedString::from(""));
    ui.set_connect_password(SharedString::from(""));
    ui.set_connect_error(SharedString::from(""));
    ui.set_connect_save(true);
    ui.set_show_connect(true);
}

/// Open the connect dialog prefilled for a known share whose mount failed
/// (stored password wrong or missing, server unreachable, …), saying why.
fn open_connect_prefilled(ui: &MainWindow, uri: &str, user: Option<&str>, err: &network::NetworkError) {
    ui.set_connect_address(SharedString::from(uri));
    ui.set_connect_user(SharedString::from(user.unwrap_or_default()));
    ui.set_connect_password(SharedString::from(""));
    ui.set_connect_error(network_error_text(err));
    ui.set_connect_save(true);
    ui.set_show_connect(true);
}

/// A failed mount, in the UI language. gio's own message (in the system
/// language) says what went wrong: bad password, unreachable host, …
fn network_error_text(err: &network::NetworkError) -> SharedString {
    match err {
        network::NetworkError::BackendUnavailable => SharedString::from(tr("NFS paylaşımları için gvfs-backends paketi gerekli")),
        network::NetworkError::Connect(e) => match e.kind() {
            std::io::ErrorKind::ConnectionRefused => SharedString::from(tr("Sunucu bağlantıyı reddetti (hizmet çalışıyor mu?)")),
            std::io::ErrorKind::TimedOut => SharedString::from(tr("Sunucu zamanında yanıt vermedi")),
            _ => SharedString::from(trf("Sunucuya ulaşılamıyor: {}", &[&e])),
        },
        network::NetworkError::AuthFailed => SharedString::from(tr("Kullanıcı adı ya da parola yanlış")),
        network::NetworkError::PasswordNeeded => SharedString::from(tr("Parolayı girin")),
        network::NetworkError::UnknownCertificate { .. } => SharedString::from(tr("Sunucunun sertifikası kabul edilmedi")),
        network::NetworkError::ShareNotFound(name) => SharedString::from(trf("Sunucuda “{}” adlı paylaşım yok (smb://sunucu/ paylaşımları listeler)", &[&name])),
        network::NetworkError::NoTls => SharedString::from(tr("Sunucu şifreleme (TLS) sunmuyor; şifresiz bağlanmak için ftp:// kullanın")),
        network::NetworkError::CertificateChanged => SharedString::from(tr("Sunucunun sertifikası daha önce kabul edilenden farklı — güvenlik için bağlanılmadı (~/.config/altay/known_certs)")),
        network::NetworkError::HostKeyChanged => SharedString::from(tr("Sunucunun kimlik anahtarı değişmiş — güvenlik için bağlanılmadı (~/.ssh/known_hosts)")),
        network::NetworkError::MountFailed(why) if why.is_empty() => {
            SharedString::from(tr("Bağlanılamadı"))
        }
        network::NetworkError::MountFailed(why) => {
            SharedString::from(trf("Bağlanılamadı: {}", &[&why]))
        }
        network::NetworkError::PathNotFound => SharedString::from(tr("Paylaşım bağlandı ama klasörü bulunamadı")),
    }
}

/// Attempt to connect using the dialog's fields, saving the password to the
/// keyring when requested.
fn do_connect(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let address = ui.get_connect_address().to_string();
    let user = ui.get_connect_user().to_string();
    let password = ui.get_connect_password().to_string();
    let save = ui.get_connect_save();

    let Some(mut conn) = network::Connection::from_uri(&address) else {
        ui.set_connect_error(SharedString::from(tr("Geçersiz adres — smb://sunucu/paylaşım biçiminde yazın")));
        return;
    };
    if !user.is_empty() {
        conn.username = Some(user);
    }
    ui.set_connect_error(SharedString::new());
    mount_in_background(ui, state, conn, Secret::Typed { password, save }, |ui, _, conn, result| match result {
        Ok(local) => {
            persist_connection(&conn);
            ui.set_connect_password(SharedString::from(""));
            ui.set_show_connect(false);
            sync_connections(ui);
            reload_roots_then(ui, move |ui, state| navigate(ui, state, &local.to_string_lossy()));
        }
        Err(e) => ui.set_connect_error(network_error_text(&e)),
    });
}

/// Mount a saved connection, using its keyring password if present.
fn open_connection(ui: &MainWindow, state: &Rc<RefCell<AppState>>, uri: &str) {
    let Some(conn) = network::Connection::from_uri(uri) else { return };
    let uri = uri.to_string();
    mount_in_background(ui, state, conn, Secret::Keyring(uri.clone()), move |ui, _, conn, result| match result {
        Ok(local) => {
            reload_roots_then(ui, move |ui, state| navigate(ui, state, &local.to_string_lossy()));
        }
        Err(e) => open_connect_prefilled(ui, &uri, conn.username.as_deref(), &e),
    });
}

/// Save a successfully-mounted connection to the config (deduplicated by URI).
fn persist_connection(conn: &network::Connection) {
    let mut cfg = config::load();
    let uri = conn.uri();
    if cfg.connections.iter().any(|c| {
        c.host == conn.host && c.share == conn.share && c.protocol == conn.protocol.scheme()
    }) {
        return;
    }
    cfg.connections.push(config::SavedConnection {
        name: conn.name.clone(),
        protocol: conn.protocol.scheme().to_string(),
        host: conn.host.clone(),
        port: conn.port,
        share: conn.share.clone(),
        username: conn.username.clone(),
    });
    if let Err(e) = config::save(&cfg) {
        log::warn!("could not save connection {uri}: {e}");
    }
}

/// Tap dispatcher: a second tap on the same item within 400 ms opens it
/// (Android-style); a single tap selects it and updates the preview pane.
fn open_entry(ui: &MainWindow, state: &Rc<RefCell<AppState>>, idx: usize) {
    use std::time::{Duration, Instant};
    let now = Instant::now();
    let is_double = {
        let mut s = state.borrow_mut();
        let dbl = matches!(s.last_click, Some((i, t)) if i == idx && now.duration_since(t) < Duration::from_millis(400));
        s.last_click = Some((idx, now));
        dbl
    };
    if is_double {
        open_entry_real(ui, state, idx);
    } else {
        select_and_preview(ui, state, idx);
    }
}

/// Single-tap: make `idx` the sole selection and refresh the preview pane.
fn select_and_preview(ui: &MainWindow, state: &Rc<RefCell<AppState>>, idx: usize) {
    {
        let mut s = state.borrow_mut();
        s.selected.clear();
        s.selected.insert(idx);
    }
    update_preview(ui, state, idx);
    refresh_view(ui, state);
}

/// Load preview content for `idx` and push it into the UI preview properties.
fn update_preview(ui: &MainWindow, state: &Rc<RefCell<AppState>>, idx: usize) {
    let entry = match state.borrow().entries.get(idx).cloned() {
        Some(e) => e,
        None => return,
    };
    fill_preview(ui, state, &entry);
    // Surface the pane automatically on first preview.
    ui.set_show_preview(true);
}

/// Load `entry` into the preview pane (without opening the pane). Name, date
/// and permissions show at once; a folder's item count and the content
/// (which may read a whole folder tree, render a PDF page or a video frame)
/// are read off the UI thread, so a tap never freezes the window — and a
/// second tap still lands in time to count as a double tap.
fn fill_preview(ui: &MainWindow, state: &Rc<RefCell<AppState>>, entry: &Entry) {
    ui.set_preview_title(SharedString::from(entry.name.clone()));
    // Remember the previewed path and refresh its permission display.
    let (req, sandbox) = {
        let mut s = state.borrow_mut();
        s.preview_path = Some(entry.path.clone());
        s.preview_stamp = Some((entry.modified, entry.size));
        s.pending_chmod = None;
        s.preview_req += 1;
        (s.preview_req, s.sandbox.clone())
    };
    ui.set_preview_needs_elevation(false);
    set_preview_meta(ui, entry, None);
    ui.set_preview_can_chmod(false);
    ui.set_preview_perms(SharedString::new());
    ui.set_preview_is_image(false);
    ui.set_preview_text(loading_text());
    let entry = entry.clone();
    let weak = ui.as_weak();
    std::thread::Builder::new()
        .name("preview".into())
        .spawn(move || {
            let count = entry.is_dir.then(|| filesystem::child_count(&entry.path));
            let perms = permissions::read(&sandbox, &entry.path);
            let content = preview::load(&sandbox, &entry);
            let pixels = match &content {
                Ok(preview::Content::Image(path)) => decode_preview_image(path),
                _ => None,
            };
            let _ = weak.upgrade_in_event_loop(move |ui| {
                APP.with(|a| {
                    if let Some(state) = a.borrow().as_ref() {
                        let s = state.borrow();
                        // Superseded by another preview, or the pane was cleared.
                        if s.preview_req != req || s.preview_path.as_ref() != Some(&entry.path) {
                            return;
                        }
                        drop(s);
                        set_preview_meta(&ui, &entry, count);
                        show_preview_perms(&ui, perms);
                        show_preview_content(&ui, content, pixels);
                    }
                });
            });
        })
        .ok();
}

/// The pane's size line (a folder's item count once known) and date.
fn set_preview_meta(ui: &MainWindow, entry: &Entry, count: Option<usize>) {
    let meta_size = match (entry.is_dir, count) {
        (true, Some(n)) => SharedString::from(trf("{} öğe", &[&n])).to_string(),
        (true, None) => "…".to_string(),
        (false, _) => humansize::format_size(entry.size, humansize::DECIMAL),
    };
    let meta_date = format_time(entry.modified);
    ui.set_preview_meta(SharedString::from(format!("{meta_size}\n{meta_date}")));
}

/// Longest side the preview pane ever needs; larger images are scaled down
/// while decoding.
const PREVIEW_MAX_SIDE: u32 = 1024;

/// Decode an image for the pane, off the UI thread: when no thumbnail could
/// be made this is the original file, possibly tens of megapixels. `None` for
/// what the `image` crate can't read (e.g. SVG), which Slint then loads itself.
fn decode_preview_image(path: &std::path::Path) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    let mut img = image::open(path).ok()?;
    if img.width() > PREVIEW_MAX_SIDE || img.height() > PREVIEW_MAX_SIDE {
        img = img.thumbnail(PREVIEW_MAX_SIDE, PREVIEW_MAX_SIDE);
    }
    let rgba = img.into_rgba8();
    Some(slint::SharedPixelBuffer::clone_from_slice(rgba.as_raw(), rgba.width(), rgba.height()))
}

fn show_preview_content(
    ui: &MainWindow,
    content: Result<preview::Content, preview::PreviewError>,
    pixels: Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>>,
) {
    match (content, pixels) {
        (Ok(preview::Content::Image(_)), Some(pixels)) => {
            ui.set_preview_image(slint::Image::from_rgba8(pixels));
            ui.set_preview_is_image(true);
        }
        (Ok(preview::Content::Image(path)), None) => {
            match slint::Image::load_from_path(&path) {
                Ok(img) => {
                    ui.set_preview_image(img);
                    ui.set_preview_is_image(true);
                }
                Err(_) => {
                    ui.set_preview_is_image(false);
                    ui.set_preview_text(SharedString::from(tr("(görsel çözülemedi)")));
                }
            }
        }
        (Ok(preview::Content::Text(text)), _) => {
            ui.set_preview_is_image(false);
            ui.set_preview_text(SharedString::from(text));
        }
        (Ok(preview::Content::Info(info)), _) => {
            ui.set_preview_is_image(false);
            ui.set_preview_text(preview_info_text(&info));
        }
        (Err(e), _) => {
            ui.set_preview_is_image(false);
            ui.set_preview_text(preview_error_text(&e));
        }
    }
}

/// The pane's description of an entry it cannot show, in the UI language.
fn preview_info_text(info: &preview::Info) -> SharedString {
    use preview::{Info, PreviewKind};
    let size = |n: u64| humansize::format_size(n, humansize::DECIMAL);
    match *info {
        Info::Folder { count, total } => SharedString::from(trf("Klasör\n{} öğe\nToplam: {}", &[&count, &size(total)])),
        Info::NoRenderer { kind: PreviewKind::Pdf, size: n } => SharedString::from(trf("PDF belgesi\nBoyut: {}\n(önizleme için poppler-utils ya da ghostscript kurun)", &[&size(n)])),
        Info::NoRenderer { size: n, .. } => SharedString::from(trf("Video\nBoyut: {}\n(önizleme için ffmpegthumbnailer ya da ffmpeg kurun)", &[&size(n)])),
        Info::File { kind, size: n } => {
            let tur = match kind {
                PreviewKind::Audio => tr("Ses dosyası"),
                PreviewKind::Archive => tr("Arşiv"),
                _ => tr("Dosya"),
            };
            SharedString::from(trf("{}\nBoyut: {}", &[&tur, &size(n)]))
        }
    }
}

fn preview_error_text(err: &preview::PreviewError) -> SharedString {
    match err {
        preview::PreviewError::Denied(_) => SharedString::from(tr("Önizleme yok: erişim reddedildi")),
        preview::PreviewError::Unsupported => SharedString::from(tr("Bu dosya türü için önizleme yok")),
        preview::PreviewError::Io(e) => SharedString::from(trf("Önizleme yok: dosya okunamadı ({})", &[&e])),
    }
}

/// After the listing was re-read: drop the preview of an item that no longer
/// exists, and reload it if the item changed on disk (edited, resized, or —
/// for a folder — entries added/removed). An item in another folder (the
/// user navigated away) is left as it is.
fn sync_preview(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let (path, stamp) = {
        let s = state.borrow();
        let Some(path) = s.preview_path.clone() else { return };
        (path, s.preview_stamp)
    };
    if std::fs::symlink_metadata(&path).is_err() {
        clear_preview(ui, state);
        return;
    }
    let changed = {
        let s = state.borrow();
        s.entries.iter().find(|e| e.path == path).filter(|e| Some((e.modified, e.size)) != stamp).cloned()
    };
    if let Some(entry) = changed {
        fill_preview(ui, state, &entry);
    }
}

fn clear_preview(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    {
        let mut s = state.borrow_mut();
        s.preview_path = None;
        s.preview_stamp = None;
        s.pending_chmod = None;
    }
    ui.set_show_preview(false);
    ui.set_preview_title(SharedString::new());
    ui.set_preview_meta(SharedString::new());
    ui.set_preview_text(SharedString::new());
    ui.set_preview_is_image(false);
    ui.set_preview_can_chmod(false);
    ui.set_preview_needs_elevation(false);
    ui.set_preview_perms(SharedString::new());
}

/// Refresh the preview pane's permission line for `path`.
fn refresh_preview_perms(ui: &MainWindow, state: &Rc<RefCell<AppState>>, path: &PathBuf) {
    let perms = permissions::read(&state.borrow().sandbox, path);
    show_preview_perms(ui, perms);
}

fn show_preview_perms(ui: &MainWindow, perms: Result<permissions::Permissions, permissions::PermError>) {
    match perms {
        Ok(p) => {
            ui.set_preview_can_chmod(true);
            ui.set_preview_perms(SharedString::from(format!("{} ({:o})", p.symbolic(), p.mode)));
        }
        Err(_) => {
            ui.set_preview_can_chmod(false);
            ui.set_preview_perms(SharedString::from(""));
        }
    }
}

/// Toggle the executable bits of the previewed file. If the OS refuses because
/// the user does not own the file, stage the change for PolicyKit elevation.
fn chmod_toggle_exec(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let Some(path) = state.borrow().preview_path.clone() else { return };
    let current = permissions::read(&state.borrow().sandbox, &path);
    let Ok(p) = current else {
        ui.set_status_text(SharedString::from(tr("İzinler okunamadı")));
        return;
    };
    let new_mode = if p.mode & 0o111 != 0 { p.mode & !0o111 } else { p.mode | 0o111 };
    let res = permissions::set_mode(&state.borrow().sandbox, &path, new_mode);
    match res {
        Ok(()) => {
            ui.set_preview_needs_elevation(false);
            state.borrow_mut().pending_chmod = None;
            refresh_preview_perms(ui, state, &path);
            ui.set_status_text(SharedString::from(tr("İzinler güncellendi")));
        }
        Err(e) if e.is_permission_denied() => {
            state.borrow_mut().pending_chmod = Some((path, new_mode));
            ui.set_preview_needs_elevation(true);
            ui.set_status_text(SharedString::from(tr("İzin reddedildi — bu dosya size ait değil. Yönetici olarak'ı kullanın.")));
        }
        Err(e) => ui.set_status_text(SharedString::from(trf("chmod başarısız: {}", &[&e]))),
    }
}

/// Re-apply the pending chmod with PolicyKit elevation (`pkexec`).
fn chmod_as_admin(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let Some((path, mode)) = state.borrow().pending_chmod.clone() else {
        ui.set_status_text(SharedString::from(tr("Yükseltilecek bir şey yok")));
        return;
    };
    let res = permissions::set_mode_elevated(&state.borrow().sandbox, &path, mode);
    match res {
        Ok(()) => {
            ui.set_preview_needs_elevation(false);
            state.borrow_mut().pending_chmod = None;
            refresh_preview_perms(ui, state, &path);
            ui.set_status_text(SharedString::from(tr("İzinler güncellendi (yükseltildi)")));
        }
        Err(e) => ui.set_status_text(SharedString::from(trf("Yükseltme başarısız: {}", &[&e]))),
    }
}

fn open_entry_real(ui: &MainWindow, state: &Rc<RefCell<AppState>>, idx: usize) {
    let (is_dir, path) = {
        let s = state.borrow();
        match s.entries.get(idx) {
            Some(e) => (e.is_dir, e.path.clone()),
            None => return,
        }
    };
    // Check for an explicit MIME default *before* archive sniffing.
    // Some archive-like containers (EPUB = ZIP, APK, …) have dedicated apps;
    // the user's choice must win over the built-in archive browser.
    let has_mime_default = !is_dir
        && exo::mime_type(&path)
            .and_then(|m| exo::default_app(&m))
            .is_some();

    if is_dir {
        navigate(ui, state, &path.to_string_lossy());
    } else if !has_mime_default && archive::Format::detect(&path).is_some() {
        open_archive_view(ui, state, &path);
    } else {
        // Launch in the associated/default application (exo-utils opener,
        // falling back to xdg-open).
        match exo::open(&state.borrow().sandbox, &path) {
            Ok(()) => ui.set_status_text(SharedString::from(trf("{} açılıyor…", &[&path.display()]))),
            Err(e) => ui.set_status_text(SharedString::from(trf("Açma başarısız: {}", &[&e]))),
        }
    }
}

/// Enter archive-browser mode: list the archive members and show them in the grid.
fn open_archive_view(ui: &MainWindow, state: &Rc<RefCell<AppState>>, archive: &std::path::Path) {
    let sandbox = state.borrow().sandbox.clone();
    let arc_name = archive
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let archive_path = archive.to_path_buf();

    // Show the archive banner immediately with loading state.
    {
        let mut s = state.borrow_mut();
        s.archive_path = Some(archive_path.clone());
        s.entries = Vec::new();
        s.selected.clear();
        leave_listing(&mut s);
    }
    ui.set_in_archive(true);
    ui.set_archive_loading(true);
    ui.set_archive_loaded_count(0);
    ui.set_archive_load_fraction(0.0);
    ui.set_archive_name(SharedString::from(arc_name));

    let weak = ui.as_weak();
    std::thread::Builder::new()
        .name("archive-list".into())
        .spawn(move || {
            let result = archive::list_members_tracked(
                &sandbox,
                &archive_path,
                &archive::Options::default(),
                &mut |done, total| {
                    let fraction = if total > 0 { (done as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
                    let count = done as i32;
                    let _ = weak.upgrade_in_event_loop(move |ui| {
                        ui.set_archive_loaded_count(count);
                        ui.set_archive_load_fraction(fraction);
                    });
                },
            );

            let _ = weak.upgrade_in_event_loop(move |ui| {
                ui.set_archive_loading(false);
                ui.set_archive_load_fraction(0.0);
                match result {
                    Err(e) => {
                        ui.set_in_archive(false);
                        ui.set_status_text(SharedString::from(trf("Arşiv okunamadı: {}", &[&e])));
                    }
                    Ok(members) => {
                        APP.with(|a| {
                            if let Some(state) = a.borrow().as_ref() {
                                let entries: Vec<Entry> = members.into_iter().map(|m| {
                                    let name = m.path.file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or_else(|| m.path.to_string_lossy().into_owned());
                                    let extension = if m.is_dir { String::new() } else {
                                        m.path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
                                    };
                                    Entry {
                                        path: archive_path.join(&m.path),
                                        name,
                                        is_dir: m.is_dir,
                                        is_symlink: false,
                                        size: m.size,
                                        modified: None,
                                        extension,
                                    }
                                }).collect();
                                let count = entries.len();
                                state.borrow_mut().entries = entries;
                                let msg = SharedString::from(trf("{} öğe", &[&count]));
                                ui.set_status_text(msg);
                                refresh_view(&ui, state);
                            }
                        });
                    }
                }
            });
        })
        .ok();
}

/// Extract the archive currently open in archive-browser mode to the folder beside it.
fn extract_from_archive_view(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let (arc, dir, sandbox) = {
        let s = state.borrow();
        let arc = match s.archive_path.clone() {
            Some(p) => p,
            None => return,
        };
        let dir = arc.parent().map(PathBuf::from).unwrap_or_else(|| s.current.clone());
        (arc, dir, s.sandbox.clone())
    };
    let stem = archive_stem(&arc);
    let dest = unique_path(&dir, &stem, "");
    let arc_name = arc.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();

    ui.set_extract_active(true);
    ui.set_extract_fraction(0.0);
    ui.set_extract_label(SharedString::from(format!("1/1 — {arc_name}")));

    let weak = ui.as_weak();
    std::thread::Builder::new()
        .name("extract".into())
        .spawn(move || {
            let result = archive::extract(
                &sandbox,
                &arc,
                &dest,
                &archive::Options::default(),
                &mut |p| {
                    let frac = if p.files_total > 0 {
                        p.files_done as f32 / p.files_total as f32
                    } else { 0.0 };
                    let _ = weak.upgrade_in_event_loop(move |ui| {
                        ui.set_extract_fraction(frac.clamp(0.0, 1.0));
                    });
                },
            );
            let msg = match result {
                Ok(()) => SharedString::from(trf("{} çıkarıldı", &[&arc_name])),
                Err(e) => SharedString::from(trf("Çıkarma başarısız: {}", &[&e])),
            };
            let _ = weak.upgrade_in_event_loop(move |ui| {
                ui.set_extract_active(false);
                ui.set_extract_fraction(0.0);
                // Stay in archive view; the extracted folder appears beside the archive.
                ui.set_status_text(msg);
            });
        })
        .ok();
}

/// Re-list `current` after an action (paste, rename, trash, …), keeping the
/// status line: it carries that action's result.
fn reload(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    request_listing(ui, state, HashSet::new(), false);
}

/// Open `current` (navigation, F5, sort/hidden change): like [`reload`] but
/// the status line then shows the item count.
fn show_listing(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    request_listing(ui, state, HashSet::new(), true);
}

/// Read `current` off the UI thread — on a network share or a slow USB stick
/// a listing can take seconds — and show it when it arrives. Only the latest
/// request is applied; a view change (trash, search, …) cancels it, see
/// [`leave_listing`]. Entries whose paths are in `keep` are re-selected.
fn request_listing(ui: &MainWindow, state: &Rc<RefCell<AppState>>, keep: HashSet<PathBuf>, announce: bool) {
    /// Below this, a listing appears without a "Loading…" flash.
    const LOADING_AFTER: std::time::Duration = std::time::Duration::from_millis(200);
    let (dir, show_hidden, sort, sandbox, req, switching) = {
        let mut s = state.borrow_mut();
        s.list_req += 1;
        let switching = !s.listing || s.listed_dir.as_deref() != Some(s.current.as_path());
        (s.current.clone(), s.show_hidden, s.sort, s.sandbox.clone(), s.list_req, switching)
    };
    if switching {
        // A different folder: drop the previous rows right away so nothing
        // stale can be opened or trashed while the new listing loads.
        {
            let mut s = state.borrow_mut();
            s.entries.clear();
            s.selected.clear();
        }
        show_listing_location(ui, state, &dir);
        refresh_view(ui, state);
    }
    // A quiet refresh of the same folder keeps its rows and the action's
    // status line on screen meanwhile, so it shows no placeholder.
    if switching || announce {
        let weak = ui.as_weak();
        slint::Timer::single_shot(LOADING_AFTER, move || {
            let Some(ui) = weak.upgrade() else { return };
            APP.with(|a| {
                if let Some(state) = a.borrow().as_ref() {
                    if state.borrow().list_req == req && state.borrow().list_done != req {
                        ui.set_status_text(loading_text());
                    }
                }
            });
        });
    }
    let weak = ui.as_weak();
    std::thread::Builder::new()
        .name("list-dir".into())
        .spawn(move || {
            let listing = filesystem::list_dir(&sandbox, &dir, show_hidden, sort);
            let _ = weak.upgrade_in_event_loop(move |ui| {
                APP.with(|a| {
                    if let Some(state) = a.borrow().as_ref() {
                        apply_listing(&ui, state, req, &dir, listing, &keep, announce);
                    }
                });
            });
        })
        .ok();
}

fn loading_text() -> SharedString {
    SharedString::from(tr("Yükleniyor…"))
}

/// Path bar, breadcrumbs and view flags for a folder listing.
fn show_listing_location(ui: &MainWindow, state: &Rc<RefCell<AppState>>, dir: &std::path::Path) {
    let dir = &dir.to_path_buf();
    ui.set_current_path(SharedString::from(dir.to_string_lossy().to_string()));
    ui.set_active_root_path(SharedString::from(active_root(&state.borrow(), dir)));
    // Kenar çubuğundaki kategori vurgusu gösterilen klasörü izlesin: Ev'e,
    // yukarıya ya da bir klasöre geçince eski kategori (ör. İndirilenler)
    // seçili kalıyordu. Klasör bir kategorinin XDG klasörüyse o vurgulanır.
    let home = state.borrow().sandbox.home().into_path_buf();
    let cat = ["images", "audio", "videos", "docs", "downloads"]
        .into_iter()
        .find(|c| {
            let d = xdg_dir_for_category(c, &home);
            d != home && d == *dir
        })
        .unwrap_or("");
    ui.set_active_category(SharedString::from(cat));
    set_breadcrumbs(ui, state, dir);
    ui.set_in_trash(false);
    ui.set_in_archive(false);
}

fn apply_listing(
    ui: &MainWindow,
    state: &Rc<RefCell<AppState>>,
    req: u64,
    dir: &std::path::Path,
    listing: Result<Vec<Entry>, filesystem::ListError>,
    keep: &HashSet<PathBuf>,
    announce: bool,
) {
    {
        let mut s = state.borrow_mut();
        // Superseded by a newer listing or by another view.
        if s.list_req != req || s.current != dir {
            return;
        }
        s.list_done = req;
    }
    // The "Loading…" placeholder is replaced either way.
    let announce = announce || ui.get_status_text() == loading_text();
    match listing {
        Ok(entries) => {
            let count = entries.len();
            {
                let mut s = state.borrow_mut();
                s.selected = entries.iter().enumerate().filter(|(_, e)| keep.contains(&e.path)).map(|(i, _)| i).collect();
                s.entries = entries;
                s.listing = true;
                s.listed_dir = Some(dir.to_path_buf());
                if let Some(w) = s.dir_watch.as_mut() {
                    w.set_dir(dir);
                }
            }
            sync_preview(ui, state);
            show_listing_location(ui, state, dir);
            if announce {
                ui.set_status_text(SharedString::from(trf("{} öğe", &[&count])));
            }
            refresh_view(ui, state);
        }
        Err(e) => {
            ui.set_status_text(SharedString::from(trf("Klasör açılamadı: {}", &[&e])));
        }
    }
}

/// The view no longer shows the plain listing of `current`: stop live refresh.
/// Also invalidates a Recent scan still in flight, so it can't overwrite the
/// view (search, category, …) that replaced it.
fn leave_listing(s: &mut AppState) {
    s.listing = false;
    s.recent_req += 1;
    s.list_req += 1;
    s.nav_req += 1;
    if let Some(w) = s.dir_watch.as_mut() {
        w.clear();
    }
}

/// The listed directory changed on disk: list it again, keeping the selection
/// (and, as with any [`reload`], the status line). If the directory itself is gone, step up to the
/// nearest ancestor that still exists.
fn live_reload(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let (dir, keep) = {
        let s = state.borrow();
        if !s.listing {
            return;
        }
        let keep: HashSet<PathBuf> = s.selected.iter().filter_map(|i| s.entries.get(*i)).map(|e| e.path.clone()).collect();
        (s.current.clone(), keep)
    };
    // Checking the folder (and, if it is gone, its ancestors) stats them,
    // which can hang on a stalled mount: done off the UI thread, like the
    // listing itself, and dropped if the user moved on meanwhile.
    let weak = ui.as_weak();
    std::thread::Builder::new()
        .name("live-reload".into())
        .spawn(move || {
            let gone = (!dir.is_dir()).then(|| dir.ancestors().skip(1).find(|p| p.is_dir()).map(PathBuf::from));
            let _ = weak.upgrade_in_event_loop(move |ui| {
                APP.with(|a| {
                    let Some(state) = a.borrow().clone() else { return };
                    if !state.borrow().listing || state.borrow().current != dir {
                        return;
                    }
                    match gone {
                        None => {
                            log::debug!("live refresh: {}", dir.display());
                            request_listing(&ui, &state, keep, false);
                        }
                        Some(Some(up)) => navigate(&ui, &state, &up.to_string_lossy()),
                        Some(None) => {}
                    }
                });
            });
        })
        .ok();
}

fn run_search(ui: &MainWindow, state: &Rc<RefCell<AppState>>, term: &str) {
    if term.trim().is_empty() {
        show_listing(ui, state);
        return;
    }
    let in_content = ui.get_search_in_content();
    let (root, query) = {
        let s = state.borrow();
        let q = if in_content {
            // Content search: match file bodies, ignore the name filter.
            search::Query {
                content_contains: Some(term.to_string()),
                include_hidden: s.show_hidden,
                limit: 1000,
                ..Default::default()
            }
        } else {
            search::Query {
                name_contains: Some(term.to_string()),
                include_hidden: s.show_hidden,
                limit: 1000,
                ..Default::default()
            }
        };
        (s.current.clone(), q)
    };
    // Content searches must read files, so they always use the live walk; name
    // searches prefer the in-memory index when it covers this directory.
    let (hits, how) = {
        let s = state.borrow();
        match &s.index {
            Some(idx) if !in_content && idx.covers(&root) && idx.is_ready() => {
                (idx.query(&root, &query), "indexed")
            }
            _ => (search::search(&s.sandbox, &root, &query), if in_content { "in files" } else { "scanned" }),
        }
    };
    let count = hits.len();
    {
        let mut s = state.borrow_mut();
        s.entries = hits;
        s.selected.clear();
        leave_listing(&mut s);
    }
    let nasil = match how {
        "indexed" => tr("indeksli"),
        "in files" => tr("dosyada"),
        _ => tr("tarandı"),
    };
    ui.set_status_text(SharedString::from(trf("\"{}\" için {} sonuç ({})", &[&term, &count, &nasil])));
    refresh_view(ui, state);
}

/// Show a category that has no dedicated XDG directory (e.g. Archives) as a
/// home-wide filtered view: every file under the home directory whose type
/// matches `category`, with the breadcrumb kept at Home.
///
/// The scan runs on a background thread (index if ready, else a live walk)
/// so a large home — or a slow/unresponsive mount under it — never freezes
/// the UI. Results are posted back on the event loop, and only applied if
/// the user is still viewing this home category.
fn show_category_files(
    ui: &MainWindow,
    state: &Rc<RefCell<AppState>>,
    home: &std::path::Path,
    category: search::Category,
) {
    let home = home.to_path_buf();
    // Set the view context up front so the breadcrumb/path show Home with an
    // empty list while the scan runs off the UI thread.
    {
        let mut s = state.borrow_mut();
        s.current = home.clone();
        s.in_trash_view = false;
        s.archive_path = None;
        s.entries = Vec::new();
        s.selected.clear();
        leave_listing(&mut s);
    }
    ui.set_current_path(SharedString::from(home.to_string_lossy().to_string()));
    ui.set_active_root_path(SharedString::from(active_root(&state.borrow(), &home)));
    set_breadcrumbs(ui, state, &home);
    ui.set_in_trash(false);
    ui.set_in_archive(false);
    refresh_view(ui, state);
    ui.set_status_text(SharedString::from(tr("Taranıyor…")));

    let (sandbox, index, show_hidden) = {
        let s = state.borrow();
        (s.sandbox.clone(), s.index.clone(), s.show_hidden)
    };
    let query = search::Query {
        category: Some(category),
        include_hidden: show_hidden,
        limit: 1000,
        ..Default::default()
    };
    let weak = ui.as_weak();
    std::thread::Builder::new()
        .name("category-scan".into())
        .spawn(move || {
            let hits = match &index {
                Some(idx) if idx.covers(&home) && idx.is_ready() => idx.query(&home, &query),
                _ => search::search(&sandbox, &home, &query),
            };
            let _ = weak.upgrade_in_event_loop(move |ui| {
                let count = hits.len();
                APP.with(|a| {
                    if let Some(state) = a.borrow().as_ref() {
                        // Skip if the user navigated away while we scanned.
                        if state.borrow().current != home {
                            return;
                        }
                        state.borrow_mut().entries = hits;
                        refresh_view(&ui, state);
                        ui.set_status_text(SharedString::from(trf("{} arşiv", &[&count])));
                    }
                });
            });
        })
        .ok();
}

/// The Recent view: files under home modified or opened in the last 30 days,
/// newest first (see [`search::recent`]). Gathered off the UI thread.
fn show_recent(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let home = state.borrow().sandbox.home().into_path_buf();
    let req = {
        let mut s = state.borrow_mut();
        s.current = home.clone();
        s.in_trash_view = false;
        s.archive_path = None;
        s.entries = Vec::new();
        s.selected.clear();
        leave_listing(&mut s);
        s.recent_req += 1;
        s.recent_req
    };
    ui.set_current_path(SharedString::from(home.to_string_lossy().to_string()));
    ui.set_active_root_path(SharedString::from(active_root(&state.borrow(), &home)));
    set_breadcrumbs(ui, state, &home);
    ui.set_in_trash(false);
    ui.set_in_archive(false);
    refresh_view(ui, state);
    ui.set_status_text(SharedString::from(tr("Son dosyalar aranıyor…")));

    let (sandbox, index) = {
        let s = state.borrow();
        (s.sandbox.clone(), s.index.clone())
    };
    let weak = ui.as_weak();
    std::thread::Builder::new()
        .name("recent-scan".into())
        .spawn(move || {
            let hits = search::recent::recent_files(&sandbox, &home, index.as_ref());
            let _ = weak.upgrade_in_event_loop(move |ui| {
                APP.with(|a| {
                    let Some(state) = a.borrow().as_ref().cloned() else { return };
                    {
                        // Dropped if another view took over meanwhile: a listing
                        // sets `listing`, every other view bumps `recent_req`.
                        let s = state.borrow();
                        if s.listing || s.recent_req != req {
                            return;
                        }
                    }
                    let count = hits.len();
                    state.borrow_mut().entries = hits;
                    refresh_view(&ui, &state);
                    ui.set_status_text(SharedString::from(trf("{} son dosya (son 30 gün)", &[&count])));
                });
            });
        })
        .ok();
}

fn make_new_folder(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let dir = state.borrow().current.clone();
    // Named in the interface language, like the button that creates it.
    let base = SharedString::from(tr("Yeni Klasör")).to_string();
    let mut name = base.clone();
    let mut n = 2;
    while dir.join(&name).exists() {
        name = format!("{base} {n}");
        n += 1;
    }
    let created = filesystem::create_dir(&state.borrow().sandbox, dir.join(&name));
    match created {
        Ok(_) => reload(ui, state),
        Err(e) => ui.set_status_text(SharedString::from(trf("Oluşturma başarısız: {}", &[&e]))),
    }
}

/// Ask before moving the selection to the trash (Delete key, bottom bar,
/// context menu). A single tap on a touch screen must not trash anything.
fn trash_selected(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let paths: Vec<PathBuf> = {
        let s = state.borrow();
        s.selected.iter().filter_map(|i| s.entries.get(*i)).map(|e| e.path.clone()).collect()
    };
    if paths.is_empty() {
        ui.set_status_text(SharedString::from(tr("Seçim yok")));
        return;
    }
    // A network share has no trash (one there would keep the server full and
    // show other users a .Trash folder): deleting is final, and said so.
    if paths.iter().any(|p| state.borrow().sandbox.is_network(p)) {
        let message = match paths.as_slice() {
            [one] => {
                let name = one.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                SharedString::from(trf("“{}” kalıcı olarak silinsin mi? Ağ paylaşımlarında çöp yok; geri alınamaz.", &[&name]))
            }
            many => {
                let n = many.len();
                SharedString::from(trf("{} öğe kalıcı olarak silinsin mi? Ağ paylaşımlarında çöp yok; geri alınamaz.", &[&n]))
            }
        };
        let action = SharedString::from(tr("Kalıcı olarak sil"));
        ask_confirm(ui, state, Confirm::Delete(paths), action.clone(), message, action);
        return;
    }
    let message = match paths.as_slice() {
        [one] => {
            let name = one.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            SharedString::from(trf("“{}” çöpe taşınsın mı?", &[&name]))
        }
        many => {
            let n = many.len();
            SharedString::from(trf("{} öğe çöpe taşınsın mı?", &[&n]))
        }
    };
    ask_confirm(
        ui,
        state,
        Confirm::Trash(paths),
        SharedString::from(tr("Çöpe taşı")),
        message,
        SharedString::from(tr("Çöpe taşı")),
    );
}

fn do_trash(ui: &MainWindow, state: &Rc<RefCell<AppState>>, paths: Vec<PathBuf>) {
    let trashed = trash::move_many_to_trash(&state.borrow().sandbox, &paths);
    match trashed {
        Ok(()) => {
            ui.set_status_text(SharedString::from(trf("{} öğe çöpe taşındı", &[&paths.len()])));
            offer_undo(ui, state, paths);
            reload(ui, state);
        }
        Err(e) => ui.set_status_text(SharedString::from(trf("Çöpe atma başarısız: {}", &[&e]))),
    }
}

/// Delete `paths` for good, off the UI thread: on a network share every file
/// of a folder is a round trip to the server.
fn do_delete(ui: &MainWindow, state: &Rc<RefCell<AppState>>, paths: Vec<PathBuf>) {
    ui.set_status_text(SharedString::from(tr("Siliniyor…")));
    let sandbox = state.borrow().sandbox.clone();
    let weak = ui.as_weak();
    std::thread::Builder::new()
        .name("delete".into())
        .spawn(move || {
            let n = paths.len();
            let failed = paths.iter().map(|p| filesystem::delete_permanently(&sandbox, p)).find_map(Result::err);
            let _ = weak.upgrade_in_event_loop(move |ui| {
                APP.with(|a| {
                    if let Some(state) = a.borrow().as_ref() {
                        match failed {
                            None => ui.set_status_text(SharedString::from(trf("{} öğe silindi", &[&n]))),
                            Some(e) => ui.set_status_text(SharedString::from(trf("Silme başarısız: {}", &[&e]))),
                        }
                        if state.borrow().listing {
                            reload(&ui, state);
                        }
                    }
                });
            });
        })
        .ok();
}

/// How long the "Undo" button stays after a trash action.
const UNDO_FOR: std::time::Duration = std::time::Duration::from_secs(20);

/// Show "Undo" for the trash action that just moved `paths`.
fn offer_undo(ui: &MainWindow, state: &Rc<RefCell<AppState>>, paths: Vec<PathBuf>) {
    let gen = {
        let mut s = state.borrow_mut();
        s.undo_gen += 1;
        s.undo_trash = Some(paths);
        s.undo_gen
    };
    ui.set_undo_label(SharedString::from(tr("Geri al")));
    let weak = ui.as_weak();
    slint::Timer::single_shot(UNDO_FOR, move || {
        let Some(ui) = weak.upgrade() else { return };
        APP.with(|a| {
            if let Some(state) = a.borrow().as_ref() {
                if state.borrow().undo_gen == gen {
                    clear_undo(&ui, state);
                }
            }
        });
    });
}

fn clear_undo(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    state.borrow_mut().undo_trash = None;
    ui.set_undo_label(SharedString::new());
}

/// Put the last trashed items back where they were (button or Ctrl+Z).
fn undo_trash(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let Some(paths) = state.borrow_mut().undo_trash.take() else { return };
    clear_undo(ui, state);
    let restored = trash::restore_latest(&state.borrow().sandbox, &paths);
    match restored {
        Ok(n) => ui.set_status_text(SharedString::from(trf("{} öğe geri yüklendi", &[&n]))),
        Err(e) => ui.set_status_text(SharedString::from(trf("Geri alma başarısız: {}", &[&e]))),
    }
    if state.borrow().listing {
        reload(ui, state);
    }
}

/// Open the compress dialog (what to leave out), prefilled with the last
/// choices. The archive is written by [`do_compress`].
fn compress_selected(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let (dir, paths) = {
        let s = state.borrow();
        let paths: Vec<PathBuf> =
            s.selected.iter().filter_map(|i| s.entries.get(*i)).map(|e| e.path.clone()).collect();
        (s.current.clone(), paths)
    };
    if paths.is_empty() {
        ui.set_status_text(SharedString::from(tr("Sıkıştırılacak öğeleri seçin")));
        return;
    }
    let suggested = unique_path(&dir, &suggested_archive_stem(&dir, &paths), "zip");
    ui.set_compress_name(SharedString::from(
        suggested.file_name().unwrap_or_default().to_string_lossy().into_owned(),
    ));
    ui.set_compress_error(SharedString::new());
    let prefs = config::load().prefs;
    ui.set_compress_skip_builds(prefs.compress_skip_builds);
    ui.set_compress_exclude(SharedString::from(prefs.compress_exclude));
    ui.set_show_compress(true);
}

fn do_compress(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    // Validate the name first; on error the dialog stays open with a reason.
    let Some(name) = archive_file_name(&ui.get_compress_name()) else {
        ui.set_compress_error(SharedString::from(tr("Bir dosya adı girin (\"/\" içeremez).")));
        return;
    };
    let target = state.borrow().current.join(&name);
    if target.symlink_metadata().is_ok() {
        ui.set_compress_error(SharedString::from(trf("“{}” zaten var; başka bir ad seçin.", &[&name])));
        return;
    }
    ui.set_show_compress(false);
    let skip_builds = ui.get_compress_skip_builds();
    let exclude_list = ui.get_compress_exclude().to_string();
    {
        let mut cfg = config::load();
        cfg.prefs.compress_skip_builds = skip_builds;
        cfg.prefs.compress_exclude = exclude_list.trim().to_string();
        let _ = config::save(&cfg);
    }
    let exclude = archive::Exclude::new(&exclude_list, skip_builds);
    let (paths, sandbox) = {
        let s = state.borrow();
        let paths: Vec<PathBuf> =
            s.selected.iter().filter_map(|i| s.entries.get(*i)).map(|e| e.path.clone()).collect();
        (paths, s.sandbox.clone())
    };
    if paths.is_empty() {
        ui.set_status_text(SharedString::from(tr("Sıkıştırılacak öğeleri seçin")));
        return;
    }
    let count = paths.len();

    // Fresh cancel token, shared with the worker and the cancel button.
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    state.borrow_mut().compress_cancel = Some(cancel.clone());

    ui.set_compress_active(true);
    ui.set_compress_fraction(0.0);
    ui.set_compress_label(SharedString::from(tr("Sıkıştırılıyor…")));

    // Compress on a background thread — a large directory would otherwise
    // block the UI thread and freeze the window. Progress and the final
    // result are posted back on the event loop. The user can abort via the
    // cancel button, which flips `cancel`.
    let weak = ui.as_weak();
    let cancel_thread = cancel.clone();
    std::thread::Builder::new()
        .name("compress".into())
        .spawn(move || {
            let progress_weak = weak.clone();
            let opts = archive::Options { cancel: Some(cancel_thread.clone()), exclude, ..Default::default() };
            let result = archive::create(
                &sandbox,
                &target,
                &paths,
                &opts,
                &mut |p: filesystem::Progress| {
                    // Prefer byte progress; fall back to file count when the
                    // total byte size is unknown/zero (e.g. only empty files).
                    let frac = if p.bytes_total > 0 {
                        p.bytes_done as f32 / p.bytes_total as f32
                    } else if p.files_total > 0 {
                        p.files_done as f32 / p.files_total as f32
                    } else {
                        0.0
                    };
                    let frac = frac.clamp(0.0, 1.0);
                    let _ = progress_weak.upgrade_in_event_loop(move |ui| {
                        ui.set_compress_fraction(frac);
                    });
                },
            );
            let cancelled =
                cancel_thread.load(std::sync::atomic::Ordering::SeqCst) || matches!(result, Err(archive::ArchiveError::Cancelled));
            let target_name =
                target.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let target_for_cleanup = target.clone();
            let _ = weak.upgrade_in_event_loop(move |ui| {
                ui.set_compress_active(false);
                ui.set_compress_fraction(0.0);
                APP.with(|a| {
                    if let Some(state) = a.borrow().as_ref() {
                        state.borrow_mut().compress_cancel = None;
                    }
                });
                if cancelled {
                    // Remove the partial archive left behind by the abort.
                    let _ = std::fs::remove_file(&target_for_cleanup);
                    ui.set_status_text(SharedString::from(tr("Sıkıştırma iptal edildi")));
                    APP.with(|a| {
                        if let Some(state) = a.borrow().as_ref() {
                            reload(&ui, state);
                        }
                    });
                    return;
                }
                match result {
                    Ok(()) => {
                        ui.set_status_text(SharedString::from(trf("{} öğe sıkıştırıldı → {}", &[&count, &target_name])));
                        APP.with(|a| {
                            if let Some(state) = a.borrow().as_ref() {
                                reload(&ui, state);
                            }
                        });
                    }
                    Err(e) => {
                        log::warn!("compress into {} failed: {e}", target_for_cleanup.display());
                        // Don't leave a truncated, unreadable archive behind.
                        let _ = std::fs::remove_file(&target_for_cleanup);
                        let why = describe_archive_error(&e);
                        ui.set_status_text(SharedString::from(trf("Sıkıştırma başarısız: {}", &[&why])));
                        APP.with(|a| {
                            if let Some(state) = a.borrow().as_ref() {
                                reload(&ui, state);
                            }
                        });
                    }
                }
            });
        })
        .ok();
}

/// A user-facing reason for an archive failure: common I/O causes (disk full,
/// read-only medium, …) in plain words plus the file involved, instead of the
/// raw OS message.
fn describe_archive_error(e: &archive::ArchiveError) -> SharedString {
    match e {
        archive::ArchiveError::Unsafe(p) => {
            return SharedString::from(format!(
                "{} ({})",
                SharedString::from(tr("güvensiz arşiv öğesi, çıkarma durduruldu")),
                p.display()
            ))
        }
        archive::ArchiveError::PasswordRequired => {
            return SharedString::from(tr("arşiv parola korumalı"))
        }
        archive::ArchiveError::Unsupported => {
            return SharedString::from(tr("desteklenmeyen arşiv biçimi"))
        }
        _ => {}
    }
    let Some((io, path)) = e.io() else {
        return SharedString::from(e.to_string());
    };
    let reason = match io.raw_os_error() {
        Some(libc::ENOSPC) => Some(SharedString::from(tr("diskte yer kalmadı"))),
        Some(libc::EDQUOT) => Some(SharedString::from(tr("disk kotası doldu"))),
        Some(libc::EROFS) => Some(SharedString::from(tr("disk salt okunur"))),
        // e.g. a file over 4 GiB on a FAT32 USB stick.
        Some(libc::EFBIG) => Some(SharedString::from(tr("dosya bu disk için çok büyük"))),
        _ => match io.kind() {
            std::io::ErrorKind::PermissionDenied => Some(SharedString::from(tr("izin yok"))),
            std::io::ErrorKind::NotFound => Some(SharedString::from(tr("dosya bulunamadı"))),
            _ => None,
        },
    };
    let reason = reason.unwrap_or_else(|| SharedString::from(io.to_string()));
    match path {
        Some(p) => SharedString::from(format!("{reason} ({})", p.display())),
        None => reason,
    }
}

fn extract_selected(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let (dir, archives, sandbox) = {
        let s = state.borrow();
        let archives: Vec<PathBuf> = s
            .selected
            .iter()
            .filter_map(|i| s.entries.get(*i))
            .filter(|e| !e.is_dir && archive::Format::detect(&e.path).is_some())
            .map(|e| e.path.clone())
            .collect();
        (s.current.clone(), archives, s.sandbox.clone())
    };
    if archives.is_empty() {
        ui.set_status_text(SharedString::from(tr("Arşiv seçilmedi")));
        return;
    }
    let total = archives.len();
    ui.set_extract_active(true);
    ui.set_extract_fraction(0.0);
    ui.set_extract_label(SharedString::from(tr("Hazırlanıyor…")));

    let weak = ui.as_weak();
    std::thread::Builder::new()
        .name("extract".into())
        .spawn(move || {
            let mut ok = 0usize;
            let mut last_err: Option<(String, archive::ArchiveError)> = None;
            for (idx, arc) in archives.iter().enumerate() {
                let stem = archive_stem(arc);
                let dest = unique_path(&dir, &stem, "");
                let arc_name = arc.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let label = format!("{}/{} — {}", idx + 1, total, arc_name);
                let fraction = idx as f32 / total as f32;
                let lbl = SharedString::from(label.clone());
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    ui.set_extract_label(lbl);
                    ui.set_extract_fraction(fraction);
                });
                let result = archive::extract(
                    &sandbox,
                    arc,
                    &dest,
                    &archive::Options::default(),
                    &mut |p| {
                        // send per-file progress within a single archive
                        let file_frac = if p.files_total > 0 {
                            p.files_done as f32 / p.files_total as f32
                        } else {
                            0.0
                        };
                        let overall = (idx as f32 + file_frac) / total as f32;
                        let _ = weak.upgrade_in_event_loop(move |ui| {
                            ui.set_extract_fraction(overall);
                        });
                    },
                );
                match result {
                    Ok(()) => ok += 1,
                    Err(e) => {
                        log::warn!("extract {} into {} failed: {e}", arc.display(), dest.display());
                        // `dest` was a fresh, unused name: drop the half-written folder.
                        let _ = std::fs::remove_dir_all(&dest);
                        last_err = Some((arc_name, e));
                    }
                }
            }
            let _ = weak.upgrade_in_event_loop(move |ui| {
                ui.set_extract_active(false);
                ui.set_extract_fraction(0.0);
                let msg = match &last_err {
                    None => SharedString::from(trf("{} arşiv çıkarıldı", &[&ok])),
                    Some((name, e)) => {
                        let why = describe_archive_error(e);
                        SharedString::from(trf("{}/{} çıkarıldı — {}: {}", &[&ok, &total, &name, &why]))
                    }
                };
                ui.set_status_text(msg);
                APP.with(|a| {
                    if let Some(state) = a.borrow().as_ref() {
                        reload(&ui, state);
                    }
                });
            });
        })
        .ok();
}

/// Strip compound archive suffixes (.tar.gz → name, .tar.bz2 → name, etc.)
fn archive_stem(path: &std::path::Path) -> String {
    let name = path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "extracted".into());
    const COMPOUND: &[&str] = &[
        ".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".tar.lz", ".tar.lzo",
        ".tar.lzma", ".tar.br", ".tar.z",
        ".tgz", ".tbz2", ".txz", ".tlz", ".tzo", ".taz",
    ];
    let lower = name.to_lowercase();
    for suffix in COMPOUND {
        if lower.ends_with(suffix) {
            return name[..name.len() - suffix.len()].to_string();
        }
    }
    // Single-extension: strip once
    std::path::Path::new(&name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or(name)
}

/// Default archive name for the selection: a single folder keeps its name, a
/// single file drops its extension, several items take the name of the
/// folder they are in.
fn suggested_archive_stem(dir: &std::path::Path, paths: &[PathBuf]) -> String {
    let name = match paths {
        [one] if one.is_dir() => one.file_name().map(|n| n.to_string_lossy().into_owned()),
        [one] => one.file_stem().map(|n| n.to_string_lossy().into_owned()),
        _ => dir.file_name().map(|n| n.to_string_lossy().into_owned()),
    };
    name.filter(|n| !n.is_empty()).unwrap_or_else(|| "Archive".into())
}

/// Normalise the name typed in the compress dialog: trimmed, with `.zip`
/// appended when missing. `None` for an empty name or one that is a path.
fn archive_file_name(input: &str) -> Option<String> {
    let name = input.trim();
    if matches!(name, "" | "." | "..") || name.contains('/') || name.contains('\0') {
        return None;
    }
    let name = if name.to_lowercase().ends_with(".zip") { name.to_string() } else { format!("{name}.zip") };
    // Just ".zip" typed: an extension with no name.
    (name.len() > ".zip".len()).then_some(name)
}

/// Build a non-colliding `dir/<base>.<ext>` (or `dir/<base>` if ext empty).
fn unique_path(dir: &std::path::Path, base: &str, ext: &str) -> PathBuf {
    let make = |n: u32| {
        let stem = if n == 1 { base.to_string() } else { format!("{base} {n}") };
        if ext.is_empty() {
            dir.join(stem)
        } else {
            dir.join(format!("{stem}.{ext}"))
        }
    };
    (1..=9999).map(make).find(|p| !p.exists()).unwrap_or_else(|| make(1))
}

/// Handle a drag-and-drop release: move the dragged item(s) into `target_path`.
/// If the dragged entry is part of a multi-selection, the whole selection moves.
fn perform_drop(ui: &MainWindow, state: &Rc<RefCell<AppState>>, source_index: i32, target_path: &str) {
    if target_path.is_empty() || source_index < 0 {
        return;
    }
    let dest = PathBuf::from(target_path);
    let sources: Vec<PathBuf> = {
        let s = state.borrow();
        let idx = source_index as usize;
        if s.selected.contains(&idx) && s.selected.len() > 1 {
            s.selected.iter().filter_map(|i| s.entries.get(*i)).map(|e| e.path.clone()).collect()
        } else {
            s.entries.get(idx).map(|e| vec![e.path.clone()]).unwrap_or_default()
        }
    };
    if sources.is_empty() {
        return;
    }
    // Don't drop something into itself, its own parent (no-op), or its subtree.
    if sources.iter().any(|src| {
        dest == *src || dest.starts_with(src) || src.parent() == Some(dest.as_path())
    }) {
        ui.set_status_text(SharedString::from(tr("Yapılacak bir şey yok (aynı konum)")));
        return;
    }
    let id = {
        let s = state.borrow();
        s.transfers.enqueue(&s.sandbox, sources.clone(), dest.clone(), transfer::Kind::Move)
    };
    let name = dest.file_name().unwrap_or_default().to_string_lossy().into_owned();
    ui.set_status_text(SharedString::from(trf("{} öğe taşınıyor → {} (#{})", &[&sources.len(), &name, &id])));
    sync_transfers(ui, state);
}

/// Stage the current selection into the copy/cut clipboard.
fn stage_clipboard(ui: &MainWindow, state: &Rc<RefCell<AppState>>, kind: transfer::Kind) {
    let paths: Vec<PathBuf> = {
        let s = state.borrow();
        s.selected.iter().filter_map(|i| s.entries.get(*i)).map(|e| e.path.clone()).collect()
    };
    if paths.is_empty() {
        ui.set_status_text(SharedString::from(tr("Seçim yok")));
        return;
    }
    let n = paths.len();
    // Also publish to the system clipboard so other apps can paste these files.
    let exported = desktop::clipboard_export(&paths, kind == transfer::Kind::Move).is_ok();
    state.borrow_mut().clipboard = Some((paths, kind));
    ui.set_has_clipboard(true);
    let cut = kind == transfer::Kind::Move;
    let ileti = match (cut, exported) {
        (true, true) => trf("{} öğe kesildi (sistem panosuna da) — Bir klasöre yapıştırın", &[&n]),
        (true, false) => trf("{} öğe kesildi — Bir klasöre yapıştırın", &[&n]),
        (false, true) => trf("{} öğe kopyalandı (sistem panosuna da) — Bir klasöre yapıştırın", &[&n]),
        (false, false) => trf("{} öğe kopyalandı — Bir klasöre yapıştırın", &[&n]),
    };
    ui.set_status_text(ileti.into());
}

/// Paste the clipboard into the current directory as a background transfer.
fn paste(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let (clip, dir) = {
        let s = state.borrow();
        (s.clipboard.clone(), s.current.clone())
    };
    // Prefer Altay's own clipboard; otherwise accept files copied in another app.
    let (paths, kind) = match clip {
        Some(c) => c,
        None => match desktop::clipboard_import() {
            Some((paths, cut)) => {
                (paths, if cut { transfer::Kind::Move } else { transfer::Kind::Copy })
            }
            None => {
                ui.set_status_text(SharedString::from(tr("Pano boş")));
                return;
            }
        },
    };
    let id = {
        let s = state.borrow();
        s.transfers.enqueue(&s.sandbox, paths, dir, kind)
    };
    if kind == transfer::Kind::Move {
        state.borrow_mut().clipboard = None;
        ui.set_has_clipboard(false);
    }
    ui.set_status_text(SharedString::from(trf("Aktarım #{} başladı", &[&id])));
    sync_transfers(ui, state);
}

/// Rebuild the transfers model from the manager, and reload the listing when a
/// transfer has just finished (so newly-pasted files appear).
fn sync_transfers(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let snaps = state.borrow().transfers.snapshots();
    let terminal_now = snaps.iter().filter(|s| s.status.is_terminal()).count();
    let prev = state.borrow().last_terminal;
    state.borrow_mut().last_terminal = terminal_now;

    let models: Vec<TransferModel> = snaps
        .iter()
        .map(|s| {
            let active = !s.status.is_terminal();
            TransferModel {
                id: s.id as i32,
                label: SharedString::from(s.label.clone()),
                status: SharedString::from(transfer_status_str(s.status)),
                detail: SharedString::from(match &s.error {
                    Some(e) => e.clone(),
                    None => format!(
                        "{} / {}",
                        humansize::format_size(s.bytes_done, humansize::DECIMAL),
                        humansize::format_size(s.bytes_total, humansize::DECIMAL),
                    ),
                }),
                fraction: s.fraction(),
                paused: matches!(s.status, transfer::Status::Paused),
                active,
            }
        })
        .collect();
    ui.set_transfers(ModelRc::new(VecModel::from(models)));

    if terminal_now > prev {
        reload(ui, state);
    }
}

fn transfer_status_str(s: transfer::Status) -> &'static str {
    match s {
        transfer::Status::Running => "Running",
        transfer::Status::Paused => "Paused",
        transfer::Status::Done => "Done",
        transfer::Status::Cancelled => "Cancelled",
        transfer::Status::Failed => "Failed",
    }
}

/// Restore the selected trashed items to their original locations. Rows are
/// matched to their own trash record, so two items deleted from the same
/// place can be told apart.
fn restore_selected(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let items: Vec<trash::TrashedItem> = {
        let s = state.borrow();
        if !s.in_trash_view {
            return;
        }
        let mut rows: Vec<usize> = s.selected.iter().copied().collect();
        rows.sort_unstable();
        rows.iter().filter_map(|i| s.trash_items.get(*i)).cloned().collect()
    };
    if items.is_empty() {
        ui.set_status_text(SharedString::from(tr("Geri yüklenecek öğeleri seçin")));
        return;
    }
    let result = trash::restore_items(&state.borrow().sandbox, &items);
    // Re-list first: load_trash writes its own status line.
    load_trash(ui, state);
    match result {
        Ok(trash::Restored { restored: n, kept: 0 }) => {
            ui.set_status_text(SharedString::from(trf("{} öğe geri yüklendi", &[&n])));
        }
        Ok(trash::Restored { restored: n, kept }) => ui.set_status_text(SharedString::from(trf("{} öğe geri yüklendi; aynı yerden silinmiş {} eski kopya çöpte kaldı", &[&n, &kept]))),
        Err(e) => ui.set_status_text(SharedString::from(trf("Geri yükleme başarısız: {}", &[&e]))),
    }
}

/// Ask before emptying the trash — this one cannot be undone.
fn empty_trash(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    ask_confirm(
        ui,
        state,
        Confirm::EmptyTrash,
        SharedString::from(tr("Çöpü boşalt")),
        SharedString::from(tr("Çöpteki tüm öğeler kalıcı olarak silinecek. Bu işlem geri alınamaz.")),
        SharedString::from(tr("Çöpü boşalt")),
    );
}

fn do_empty_trash(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    match trash::empty() {
        Ok(()) => {
            // The trashed items are gone for good: nothing left to undo.
            clear_undo(ui, state);
            ui.set_status_text(SharedString::from(tr("Çöp boşaltıldı")));
            load_trash(ui, state);
        }
        Err(e) => ui.set_status_text(SharedString::from(trf("Boşaltma başarısız: {}", &[&e]))),
    }
}

fn ask_confirm(
    ui: &MainWindow,
    state: &Rc<RefCell<AppState>>,
    action: Confirm,
    title: SharedString,
    message: SharedString,
    button: SharedString,
) {
    state.borrow_mut().pending_confirm = Some(action);
    ui.set_confirm_title(title);
    ui.set_confirm_message(message);
    ui.set_confirm_action(button);
    ui.set_show_confirm(true);
}

fn confirm_accepted(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    ui.set_show_confirm(false);
    let action = state.borrow_mut().pending_confirm.take();
    match action {
        Some(Confirm::Trash(paths)) => do_trash(ui, state, paths),
        Some(Confirm::Delete(paths)) => do_delete(ui, state, paths),
        Some(Confirm::EmptyTrash) => do_empty_trash(ui, state),
        Some(Confirm::TrustCertificate { conn, secret, host, port, fingerprint, done }) => {
            if let Err(e) = network::tls::trust(&host, port, &fingerprint) {
                ui.set_status_text(SharedString::from(trf("Sertifika kaydedilemedi: {}", &[&e])));
                return;
            }
            mount_in_background(ui, state, conn, secret, done);
        }
        None => {}
    }
}

fn confirm_cancelled(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    ui.set_show_confirm(false);
    let action = state.borrow_mut().pending_confirm.take();
    // A certificate not accepted: the mount failed, and its caller says so.
    if let Some(Confirm::TrustCertificate { conn, host, port, fingerprint, done, .. }) = action {
        done(ui, state, conn, Err(network::NetworkError::UnknownCertificate { host, port, fingerprint }));
    }
}

/// Show a certificate no known authority signed (a server's self-signed
/// one) by its fingerprint, for the user to accept or not.
#[allow(clippy::too_many_arguments)]
fn ask_trust_certificate(
    ui: &MainWindow,
    state: &Rc<RefCell<AppState>>,
    conn: network::Connection,
    secret: Secret,
    host: String,
    port: u16,
    fingerprint: String,
    done: MountDone,
) {
    // 95 characters without a space would not wrap: two lines of 16 bytes.
    let fp = fingerprint.split(':').collect::<Vec<_>>().chunks(16).map(|c| c.join(":")).collect::<Vec<_>>().join("\n");
    let message = SharedString::from(trf("{} sunucusunun sertifikası tanınmış bir yetkiliyle doğrulanamadı (sunucunun kendi sertifikası olabilir).\n\nSHA-256:\n{}\n\nYalnızca sunucunun yöneticisi bu parmak izini doğruluyorsa güvenin.", &[&host, &fp]));
    ask_confirm(
        ui,
        state,
        Confirm::TrustCertificate { conn, secret, host, port, fingerprint, done },
        SharedString::from(tr("Sertifika doğrulanamadı")),
        message,
        SharedString::from(tr("Güven ve bağlan")),
    );
}

fn load_trash(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    let items = trash::list().unwrap_or_default();
    let entries: Vec<Entry> = items
        .iter()
        .map(|t| Entry {
            path: t.original_path.clone(),
            name: t.name.clone(),
            is_dir: false,
            is_symlink: false,
            size: 0,
            modified: None,
            extension: String::new(),
        })
        .collect();
    let count = entries.len();
    {
        let mut s = state.borrow_mut();
        s.entries = entries;
        s.trash_items = items;
        s.in_trash_view = true;
        s.selected.clear();
        leave_listing(&mut s);
    }
    ui.set_current_path(SharedString::from("trash://"));
    ui.set_active_root_path(SharedString::from(""));
    ui.set_breadcrumbs(ModelRc::new(VecModel::from(vec![BreadcrumbModel {
        label: SharedString::from(tr("Çöp")),
        path: SharedString::from("trash://"),
    }])));
    ui.set_in_trash(true);
    ui.set_status_text(SharedString::from(trf("Çöp — {} öğe", &[&count])));
    refresh_view(ui, state);
}

// ---- View synchronisation ---------------------------------------------------

/// A sub-folder whose item count is not known yet: (row, path, cache key).
type PendingCount = (usize, PathBuf, Option<SystemTime>);

fn refresh_view(ui: &MainWindow, state: &Rc<RefCell<AppState>>) {
    ui.set_focused_idx(-1);
    // The preview pane describes an entry of the view on screen: another
    // folder or view (trash, search, …) closes it.
    let stale = {
        let s = state.borrow();
        s.preview_path.as_ref().is_some_and(|p| !s.entries.iter().any(|e| &e.path == p))
    };
    if stale {
        clear_preview(ui, state);
    }
    let s = state.borrow();
    let gen = s.view_gen.fetch_add(1, Ordering::SeqCst) + 1;
    // Counting a folder's items reads it: done off the UI thread (see
    // `spawn_child_counts`) so a slow mount or a huge listing can't freeze
    // the window. Rows show "…" until their count arrives.
    let mut pending: Vec<PendingCount> = Vec::new();
    let models: Vec<EntryModel> = s
        .entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let icon_name = icon_name_for(e);
            let icon = load_file_icon(icon_name);
            let size_text = if e.is_dir {
                // A symlink's own mtime says nothing about its target's
                // contents, so linked folders are always recounted.
                let key = e.modified.filter(|_| !e.is_symlink);
                match key.and_then(|m| s.child_counts.get(&e.path).filter(|(t, _)| *t == m)) {
                    Some((_, n)) => items_text(*n),
                    None => {
                        pending.push((i, e.path.clone(), key));
                        SharedString::from("…")
                    }
                }
            } else {
                SharedString::from(humansize::format_size(e.size, humansize::DECIMAL))
            };
            EntryModel {
                name: SharedString::from(e.name.clone()),
                path: SharedString::from(e.path.to_string_lossy().to_string()),
                is_dir: e.is_dir,
                is_archive: !e.is_dir && archive::Format::from_path(&e.path).is_some(),
                is_symlink: e.is_symlink,
                size_text,
                modified_text: SharedString::from(format_time(e.modified)),
                type_text: SharedString::from(type_text_for(e)),
                kind: SharedString::from(kind_for(e)),
                selected: s.selected.contains(&i),
                has_icon: icon.is_some(),
                icon: icon.unwrap_or_default(),
            }
        })
        .collect();
    ui.set_entries(ModelRc::new(VecModel::from(models)));
    let view_gen = s.view_gen.clone();
    drop(s);
    if !pending.is_empty() {
        spawn_child_counts(ui, view_gen, gen, pending);
    }
}

fn items_text(n: usize) -> SharedString {
    SharedString::from(trf("{} öğe", &[&n]))
}

/// Count the items of `dirs` on a background thread and patch them into the
/// view built as generation `gen`, in batches so a long listing fills in
/// progressively. Stops early once the view has been rebuilt.
fn spawn_child_counts(ui: &MainWindow, view_gen: Arc<AtomicU64>, gen: u64, dirs: Vec<PendingCount>) {
    const BATCH_EVERY: std::time::Duration = std::time::Duration::from_millis(50);
    let weak = ui.as_weak();
    std::thread::Builder::new()
        .name("child-count".into())
        .spawn(move || {
            let mut batch = Vec::new();
            let mut last = std::time::Instant::now();
            for (row, path, key) in dirs {
                if view_gen.load(Ordering::SeqCst) != gen {
                    break;
                }
                let n = filesystem::child_count(&path);
                batch.push((row, path, key, n));
                if last.elapsed() >= BATCH_EVERY {
                    post_child_counts(&weak, gen, std::mem::take(&mut batch));
                    last = std::time::Instant::now();
                }
            }
            post_child_counts(&weak, gen, batch);
        })
        .ok();
}

fn post_child_counts(weak: &slint::Weak<MainWindow>, gen: u64, batch: Vec<(usize, PathBuf, Option<SystemTime>, usize)>) {
    if batch.is_empty() {
        return;
    }
    let _ = weak.upgrade_in_event_loop(move |ui| {
        APP.with(|a| {
            if let Some(state) = a.borrow().as_ref() {
                apply_child_counts(&ui, state, gen, batch);
            }
        });
    });
}

/// Cache the counts, and write them into the rows if the view is still the
/// one they were computed for (rows are matched by path as well, to be safe).
fn apply_child_counts(
    ui: &MainWindow,
    state: &Rc<RefCell<AppState>>,
    gen: u64,
    batch: Vec<(usize, PathBuf, Option<SystemTime>, usize)>,
) {
    use slint::Model;
    let mut s = state.borrow_mut();
    // Bounded: an old entry is only a cache miss, never a wrong count.
    if s.child_counts.len() > 20_000 {
        s.child_counts.clear();
    }
    let current = s.view_gen.load(Ordering::SeqCst) == gen;
    let model = ui.get_entries();
    let rows = model.as_any().downcast_ref::<VecModel<EntryModel>>().filter(|_| current);
    for (row, path, key, n) in batch {
        if let Some(rows) = rows {
            if let Some(mut data) = rows.row_data(row) {
                if data.path.as_str() == path.to_string_lossy() {
                    data.size_text = items_text(n);
                    rows.set_row_data(row, data);
                }
            }
        }
        if let Some(m) = key {
            s.child_counts.insert(path, (m, n));
        }
    }
}

/// Rebuild the sandbox (re-scanning mount points) and refresh the sidebar.
/// Runs on the UI thread; reaches state via the `APP` thread-local.
/// Rescan the sandbox roots (which pick up new mount points) and the
/// sidebar's storage rows and volumes. See [`reload_roots_then`].
fn reload_roots(ui: &MainWindow) {
    reload_roots_then(ui, |_, _| {});
}

/// Run on the UI thread once a roots scan that started after the request
/// has been applied.
type RootsDone = Box<dyn FnOnce(&MainWindow, &Rc<RefCell<AppState>>)>;

/// What [`scan_roots`] gathered off the UI thread.
struct RootsScan {
    sandbox: Sandbox,
    /// (used, total) bytes per sandbox root, in `sandbox.roots()` order.
    root_usage: Vec<(u64, u64)>,
    volumes: Vec<(devices::Volume, (u64, u64))>,
    /// The folder on screen when the scan started, and whether it is gone.
    current: PathBuf,
    current_gone: bool,
}

/// Every piece of it can block: finding mount points stats each one, the
/// usage figures `statvfs` every mount (a dead NFS or gvfs mount hangs
/// there) and the volume list is a udisks2 D-Bus round trip.
fn scan_roots(current: PathBuf) -> RootsScan {
    let current_gone = !current.is_dir();
    let sandbox = Sandbox::from_env();
    let root_usage = sandbox
        .roots()
        .iter()
        .map(|r| if r.kind() == RootKind::Removable { (0, 0) } else { disk_usage_bytes(r.path()) })
        .collect();
    let volumes = devices::list_volumes()
        .into_iter()
        .map(|v| {
            let usage = v.mount_point.as_deref().map(disk_usage_bytes).unwrap_or((0, 0));
            (v, usage)
        })
        .collect();
    RootsScan { sandbox, root_usage, volumes, current, current_gone }
}

/// Rescan the roots off the UI thread, apply the result, then call `then` —
/// e.g. navigate into a share that was just mounted, which needs the sandbox
/// to trust it. One scan runs at a time; requests made meanwhile (hotplug
/// signals come in bursts) are served by a single follow-up scan, so an older
/// result never overwrites a newer one.
fn reload_roots_then(ui: &MainWindow, then: impl FnOnce(&MainWindow, &Rc<RefCell<AppState>>) + 'static) {
    let current = APP.with(|a| {
        let state = a.borrow().clone()?;
        let mut s = state.borrow_mut();
        if s.roots_busy {
            s.roots_next.get_or_insert_with(Vec::new).push(Box::new(then));
            return None;
        }
        s.roots_busy = true;
        s.roots_done.push(Box::new(then));
        Some(s.current.clone())
    });
    let Some(current) = current else { return };
    let weak = ui.as_weak();
    std::thread::Builder::new()
        .name("roots-scan".into())
        .spawn(move || {
            let scan = scan_roots(current);
            let _ = weak.upgrade_in_event_loop(move |ui| {
                APP.with(|a| {
                    if let Some(state) = a.borrow().clone() {
                        apply_roots(&ui, &state, scan);
                    }
                });
            });
        })
        .ok();
}

fn apply_roots(ui: &MainWindow, state: &Rc<RefCell<AppState>>, scan: RootsScan) {
    let RootsScan { sandbox, root_usage, volumes, current, current_gone } = scan;
    state.borrow_mut().sandbox = sandbox;
    if current_gone {
        leave_removed_dir(ui, state, &current);
    }
    populate_roots(ui, &state.borrow(), &root_usage);
    let active = active_root(&state.borrow(), &state.borrow().current.clone());
    ui.set_active_root_path(SharedString::from(active));
    sync_volumes(ui, volumes);
    let (done, next) = {
        let mut s = state.borrow_mut();
        s.roots_busy = false;
        (std::mem::take(&mut s.roots_done), s.roots_next.take())
    };
    for f in done {
        f(ui, state);
    }
    if let Some(waiting) = next {
        reload_roots_then(ui, move |ui, state| {
            for f in waiting {
                f(ui, state);
            }
        });
    }
}

/// The folder on screen, `gone`, was on a device or share that went away
/// (ejected here, by another app, or pulled out): go home instead of showing
/// a listing of a folder that no longer exists. An eject started here then
/// replaces the status line with its own result.
fn leave_removed_dir(ui: &MainWindow, state: &Rc<RefCell<AppState>>, gone: &std::path::Path) {
    {
        let mut s = state.borrow_mut();
        // The user moved on while the scan ran, or is in the trash view.
        if s.current != gone || s.in_trash_view {
            return;
        }
        log::info!("{} is gone; going home", gone.display());
        s.nav_req += 1; // a navigation into the gone folder must not land later
        s.current = s.sandbox.home().into_path_buf();
        s.archive_path = None;
        s.selected.clear();
    }
    ui.set_status_text(SharedString::from(tr("Klasörün bulunduğu aygıt kaldırıldı")));
    reload(ui, state);
}

/// Fill the sidebar's removable/external volume list from a udisks2 scan.
fn sync_volumes(ui: &MainWindow, volumes: Vec<(devices::Volume, (u64, u64))>) {
    let models: Vec<VolumeModel> = volumes
        .into_iter()
        .map(|(v, (used, total))| {
            let fraction = if total > 0 { (used as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
            let vol_label = if v.label.trim().is_empty() {
                SharedString::from(tr("USB Depolama")).to_string()
            } else {
                v.label.clone()
            };
            VolumeModel {
                object_path: SharedString::from(v.object_path),
                label: SharedString::from(vol_label),
                mounted: v.mount_point.is_some(),
                mount_point: SharedString::from(
                    v.mount_point.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
                ),
                used_text: SharedString::from(if total > 0 { humansize::format_size(used, humansize::DECIMAL) } else { String::new() }),
                total_text: SharedString::from(if total > 0 { humansize::format_size(total, humansize::DECIMAL) } else { String::new() }),
                fraction,
            }
        })
        .collect();
    ui.set_volumes(ModelRc::new(VecModel::from(models)));
}

/// Push the chosen language's strings into the Slint `L` global. Sets every key
/// for all languages so switching at runtime works in any direction.
fn apply_language(ui: &MainWindow) {
    let l = ui.global::<L>();
    l.set_system_language(tr("Sistem dili").into());
    l.set_files_suffix(tr(" dosya").into());
    let secili = bacak_sdk::dil::secili();
    ui.set_lang_index(bacak_sdk::dil::DILLER.iter().position(|(k, _)| *k == secili).map_or(0, |i| i as i32 + 1));
    ui.set_lang_active(bacak_sdk::dil::etkin_ad().into());
    l.set_connect(tr("Bağlan").into());
    l.set_import(tr("İçe Aktar…").into());
    l.set_preview(tr("Önizleme").into());
    l.set_preview_on(tr("Önizleme ✓").into());
    l.set_search_ph(tr("Ara…").into());
    l.set_search_files_ph(tr("Dosyalarda ara…").into());
    l.set_in_files(tr("Dosya içinde").into());
    l.set_places(tr("YERLER").into());
    l.set_devices(tr("AYGITLAR").into());
    l.set_usb_storage(tr("USB Depolama").into());
    l.set_network(tr("AĞ").into());
    l.set_trash_place(tr("Çöp").into());
    l.set_perms(tr("İzinler: ").into());
    l.set_toggle_exec(tr("Çalıştırma iznini değiştir").into());
    l.set_as_admin(tr("Yönetici olarak").into());
    l.set_transfers(tr("Aktarımlar").into());
    l.set_clear_finished(tr("Bitenleri temizle").into());
    l.set_connect_to_server(tr("Sunucuya bağlan").into());
    l.set_address(tr("Adres").into());
    l.set_password(tr("Parola").into());
    l.set_username_ph(tr("Kullanıcı adı (isteğe bağlı)").into());
    l.set_addr_ph(tr("smb://sunucu/paylaşım").into());
    l.set_path_ph(tr("Yol veya smb://sunucu/paylaşım").into());
    l.set_save_pw(tr("Parolayı anahtarlıkta sakla").into());
    l.set_cancel(tr("İptal").into());
    l.set_connect_btn(tr("Bağlan").into());
    l.set_open(tr("Aç").into());
    l.set_open_folder(tr("Klasörü aç").into());
    l.set_ctx_copy(tr("Kopyala").into());
    l.set_ctx_cut(tr("Kes").into());
    l.set_ctx_compress(tr("Sıkıştır").into());
    l.set_compress_skip_builds(tr("Derleme çıktılarını ve önbellekleri hariç tut").into());
    l.set_compress_exclude(tr("Ek olarak hariç tut").into());
    l.set_compress_exclude_ph(tr("örn. *.img, .git").into());
    l.set_compress_name(tr("Arşiv adı").into());
    l.set_rename_item(tr("Yeniden adlandır…").into());
    l.set_extract_here(tr("Buraya çıkar").into());
    l.set_move_to_trash(tr("Çöpe taşı").into());
    l.set_rename_title(tr("Yeniden adlandır").into());
    l.set_settings(tr("Ayarlar").into());
    l.set_about(tr("HAKKINDA").into());
    l.set_about_desc(tr("BacakOS dosya yöneticisi — GPL-3.0").into());
    l.set_show_hidden(tr("Gizli dosyaları göster").into());
    l.set_dark_mode(tr("Koyu tema").into());
    l.set_default_view(tr("Varsayılan görünüm").into());
    l.set_language(tr("Dil").into());
    l.set_close(tr("Kapat").into());
    l.set_open_with(tr("Birlikte Aç…").into());
    l.set_set_default(tr("Varsayılan yap").into());
    l.set_tip_paste(tr("Yapıştır").into());
    l.set_tip_select(tr("Seç").into());
    l.set_tip_up(tr("Üst").into());
    l.set_tip_home(tr("Ana dizin").into());
    l.set_tip_refresh(tr("Yenile").into());
    l.set_tip_zoom_in(tr("Yakınlaştır").into());
    l.set_tip_zoom_out(tr("Uzaklaştır").into());
    l.set_tip_pause(tr("Duraklat").into());
    l.set_tip_resume(tr("Devam et").into());
    l.set_tip_eject(tr("Çıkar").into());
    l.set_tip_edit(tr("Yolu düzenle").into());
    // Sidebar sections
    l.set_recent(tr("Son Dosyalar").into());
    l.set_categories(tr("KATEGORİLER").into());
    l.set_cat_images(tr("Görseller").into());
    l.set_cat_audio(tr("Ses").into());
    l.set_cat_videos(tr("Videolar").into());
    l.set_cat_docs(tr("Belgeler").into());
    l.set_cat_downloads(tr("İndirilenler").into());
    l.set_cat_archives(tr("Arşivler").into());
    // Column headers
    l.set_col_name(tr("Ad").into());
    l.set_col_size(tr("Boyut").into());
    l.set_col_type(tr("Tür").into());
    l.set_col_date(tr("Tarih").into());
    // Bottom action bar
    l.set_act_move(tr("Taşı").into());
    l.set_act_copy(tr("Kopyala").into());
    l.set_act_paste(tr("Yapıştır").into());
    l.set_act_delete(tr("Sil").into());
    l.set_act_more(tr("Daha Fazla").into());
    l.set_act_compress(tr("Sıkıştır").into());
    l.set_act_extract(tr("Çıkart").into());
    l.set_act_new_folder(tr("Yeni Klasör").into());
    l.set_act_restore(tr("Geri Yükle").into());
    l.set_act_empty_trash(tr("Çöpü Boşalt").into());
}

/// `usage` holds (used, total) bytes per sandbox root, as [`scan_roots`]
/// measured them.
fn populate_roots(ui: &MainWindow, state: &AppState, usage: &[(u64, u64)]) {
    let roots: Vec<RootModel> = state
        .sandbox
        .roots()
        .iter()
        .zip(usage)
        .filter(|(r, _)| match r.kind() {
            RootKind::Home | RootKind::Network => true,
            RootKind::Removable => false, // volumes section handles removable drives
        })
        .map(|(r, &(used, total))| {
            let fraction = if total > 0 { (used as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
            let label = match r.kind() {
                RootKind::Home      => SharedString::from(tr("Dahili Depolama")),
                RootKind::Removable => SharedString::from(tr("USB Depolama")),
                RootKind::Network   => SharedString::from(r.label()),
            };
            RootModel {
                label: SharedString::from(label),
                path: SharedString::from(r.path().to_string_lossy().to_string()),
                kind: match r.kind() {
                    RootKind::Home => 0,
                    RootKind::Removable => 1,
                    RootKind::Network => 2,
                },
                used_text: SharedString::from(if total > 0 { humansize::format_size(used, humansize::DECIMAL) } else { String::new() }),
                total_text: SharedString::from(if total > 0 { humansize::format_size(total, humansize::DECIMAL) } else { String::new() }),
                fraction,
            }
        })
        .collect();
    ui.set_roots(ModelRc::new(VecModel::from(roots)));
}

/// Build clickable breadcrumb segments from the active sandbox root down to
/// `dir` (ancestors above the root are outside the sandbox, so we start at the
/// root's friendly label, e.g. "Home › Documents › Work").
fn set_breadcrumbs(ui: &MainWindow, state: &Rc<RefCell<AppState>>, dir: &std::path::Path) {
    let home = state.borrow().sandbox.home().into_path_buf();
    let mut segs = breadcrumb_segments(&state.borrow().sandbox, dir);
    // The home root reads like its sidebar row, in the UI language.
    if let Some(first) = segs.first_mut().filter(|(_, p)| std::path::Path::new(p) == home) {
        first.0 = SharedString::from(tr("Dahili Depolama")).to_string();
    }
    let models: Vec<BreadcrumbModel> = segs
        .into_iter()
        .map(|(label, path)| BreadcrumbModel {
            label: SharedString::from(label),
            path: SharedString::from(path),
        })
        .collect();
    ui.set_breadcrumbs(ModelRc::new(VecModel::from(models)));
}

/// Compute `(label, cumulative-path)` breadcrumb segments from the active
/// sandbox root down to `dir`. Pure (no UI) so it can be unit-tested.
fn breadcrumb_segments(sandbox: &Sandbox, dir: &std::path::Path) -> Vec<(String, String)> {
    let root = sandbox
        .roots()
        .iter()
        .filter(|r| dir.starts_with(r.path()))
        .max_by_key(|r| r.path().as_os_str().len());
    let mut segs = Vec::new();
    match root {
        Some(r) => {
            segs.push((r.label().to_string(), r.path().to_string_lossy().to_string()));
            if let Ok(rel) = dir.strip_prefix(r.path()) {
                let mut acc = r.path().to_path_buf();
                for comp in rel.components() {
                    if let std::path::Component::Normal(c) = comp {
                        acc.push(c);
                        segs.push((c.to_string_lossy().to_string(), acc.to_string_lossy().to_string()));
                    }
                }
            }
        }
        None => {
            let label = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| dir.to_string_lossy().into_owned());
            segs.push((label, dir.to_string_lossy().to_string()));
        }
    }
    segs
}

/// Which sidebar root contains `dir` (for highlighting).
fn active_root(state: &AppState, dir: &PathBuf) -> String {
    state
        .sandbox
        .roots()
        .iter()
        .filter(|r| dir.starts_with(r.path()))
        // Prefer the most specific (longest) matching root.
        .max_by_key(|r| r.path().as_os_str().len())
        .map(|r| r.path().to_string_lossy().to_string())
        .unwrap_or_default()
}

fn format_time(t: Option<std::time::SystemTime>) -> String {
    match t {
        Some(st) => {
            let dt: chrono::DateTime<chrono::Local> = st.into();
            dt.format("%Y-%m-%d %H:%M").to_string()
        }
        None => String::new(),
    }
}

/// Coarse file kind for an entry; the UI picks the fallback badge colour and
/// symbolic icon from it when no themed icon is found.
fn kind_for(e: &Entry) -> &'static str {
    if e.is_dir {
        return "folder";
    }
    match e.extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "tiff" | "ico" | "avif" => "image",
        "pdf" => "pdf",
        "doc" | "docx" | "odt" | "rtf" => "document",
        "xls" | "xlsx" | "ods" | "csv" => "sheet",
        "ppt" | "pptx" => "slides",
        "txt" | "md" | "log" => "text",
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" => "video",
        "mp3" | "flac" | "wav" | "ogg" | "m4a" | "opus" => "audio",
        "zip" | "zipx" | "7z" | "rar" | "cbr" | "ace" | "alz" | "arj" | "lzh" | "lha" | "zoo"
        | "tar" | "gz" | "tgz" | "bz2" | "bz" | "xz" | "zst" | "lz" | "lzo" | "br" | "rz"
        | "tbz2" | "txz" | "tlz" | "tzo" | "taz" | "z" => "archive",
        "deb" | "rpm" | "appimage" | "apk" | "jar" | "war" | "ear" | "cab" | "iso" | "cpio" => "package",
        "sh" | "bin" | "run" => "exec",
        _ => "document",
    }
}

/// Map entry extension/type to a freedesktop icon name.
fn icon_name_for(e: &Entry) -> &'static str {
    if e.is_dir {
        return "folder";
    }
    match e.extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tiff" | "ico" | "avif" => "image-x-generic",
        "svg" => "image-x-generic",
        "mp3" | "flac" | "wav" | "ogg" | "m4a" | "opus" | "aac" => "audio-x-generic",
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" => "video-x-generic",
        "pdf" | "doc" | "docx" | "odt" | "rtf" => "x-office-document",
        "xls" | "xlsx" | "ods" | "csv" => "x-office-spreadsheet",
        "ppt" | "pptx" | "odp" => "x-office-presentation",
        "zip" | "zipx" | "7z" | "rar" | "cbr" | "ace" | "alz" | "arj" | "lzh" | "lha" | "zoo"
        | "tar" | "gz" | "tgz" | "bz2" | "bz" | "xz" | "zst" | "lz" | "lzo" | "br" | "rz"
        | "tbz2" | "txz" | "tlz" | "tzo" | "taz" | "z" => "package-x-generic",
        "deb" | "rpm" | "appimage" | "apk" | "jar" | "war" | "ear" | "cab" | "iso" | "cpio" => "package-x-generic",
        "sh" | "bash" | "zsh" | "fish" | "py" | "rb" | "js" | "ts" | "rs" | "c" | "cpp" | "h" => "text-x-script",
        "html" | "htm" => "text-html",
        "txt" | "md" | "log" | "conf" | "ini" | "toml" | "yaml" | "yml" | "json" => "text-x-generic",
        "bin" | "run" | "exe" => "application-x-executable",
        _ => "application-x-generic",
    }
}

/// Load (and cache) a system icon image by freedesktop icon name.
/// Uses thread-local storage because slint::Image is not Send+Sync.
fn load_file_icon(icon_name: &str) -> Option<slint::Image> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local! {
        static CACHE: RefCell<HashMap<String, Option<slint::Image>>> = RefCell::new(HashMap::new());
    }
    CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        if let Some(entry) = cache.get(icon_name) {
            return entry.clone();
        }
        let img = bacak_sdk::simge::bul(icon_name, 128)
            .and_then(|p| slint::Image::load_from_path(&p).ok());
        cache.insert(icon_name.to_string(), img.clone());
        img
    })
}

/// Short type label shown in the Type column / badge.
fn type_text_for(e: &Entry) -> String {
    if e.is_dir {
        return SharedString::from(tr("Klasör")).to_string();
    }
    if e.extension.is_empty() {
        return SharedString::from(tr("Dosya")).to_string();
    }
    match e.extension.as_str() {
        "mp3"  => tr("MP3 sesi").to_string(),
        "flac" => tr("FLAC sesi").to_string(),
        "ogg"  => tr("OGG sesi").to_string(),
        "wav"  => tr("WAV sesi").to_string(),
        "aac"  => tr("AAC sesi").to_string(),
        "m4a"  => tr("M4A sesi").to_string(),
        "opus" => tr("Opus sesi").to_string(),
        "mp4"  => tr("MP4 videosu").to_string(),
        "mkv"  => tr("MKV videosu").to_string(),
        "avi"  => tr("AVI videosu").to_string(),
        "mov"  => tr("MOV videosu").to_string(),
        "webm" => tr("WebM videosu").to_string(),
        "jpg" | "jpeg" => tr("JPEG görüntüsü").to_string(),
        "png"  => tr("PNG görüntüsü").to_string(),
        "gif"  => tr("GIF görüntüsü").to_string(),
        "webp" => tr("WebP görüntüsü").to_string(),
        "svg"  => tr("SVG görüntüsü").to_string(),
        "pdf"  => tr("PDF belgesi").to_string(),
        "doc"  => tr("Word belgesi").to_string(),
        "docx" => tr("Word belgesi").to_string(),
        "xls"  => tr("Excel çalışma sayfası").to_string(),
        "xlsx" => tr("Excel çalışma sayfası").to_string(),
        "ppt"  => tr("Sunum").to_string(),
        "pptx" => tr("Sunum").to_string(),
        "zip"  => tr("ZIP arşivi").to_string(),
        "gz" | "tar" | "bz2" | "xz" | "zst" =>
                   tr("Arşiv").to_string(),
        "7z"   => tr("7-Zip arşivi").to_string(),
        "rar"  => tr("RAR arşivi").to_string(),
        "deb"  => tr("Debian paketi").to_string(),
        "rpm"  => tr("RPM paketi").to_string(),
        "txt"  => tr("Metin dosyası").to_string(),
        "log"  => tr("Günlük dosyası").to_string(),
        "sh" | "bash" => tr("Kabuk betiği").to_string(),
        "rs"   => tr("Rust kaynağı").to_string(),
        "py"   => tr("Python betiği").to_string(),
        "js"   => tr("JavaScript").to_string(),
        "ts"   => tr("TypeScript").to_string(),
        "html" | "htm" => tr("HTML belgesi").to_string(),
        "css"  => tr("CSS dosyası").to_string(),
        "json" => tr("JSON verisi").to_string(),
        "xml"  => tr("XML belgesi").to_string(),
        "toml" | "yaml" | "yml" =>
                   tr("Yapılandırma dosyası").to_string(),
        _ => e.extension.to_uppercase(),
    }
}

/// Disk usage for the filesystem containing `path` via statvfs(2).
/// Returns (used_bytes, total_bytes). Returns (0, 0) on error.
fn disk_usage_bytes(path: &std::path::Path) -> (u64, u64) {
    use std::ffi::CString;
    let Ok(cpath) = CString::new(path.to_string_lossy().as_bytes()) else { return (0, 0); };
    unsafe {
        let mut st: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(cpath.as_ptr(), &mut st) != 0 { return (0, 0); }
        let bsize = st.f_frsize as u64;
        let total = st.f_blocks as u64 * bsize;
        let free  = st.f_bavail as u64 * bsize;
        (total.saturating_sub(free), total)
    }
}

/// Build a DiskUsageModel for the current home directory.
fn build_disk_usage(home: &std::path::Path) -> DiskUsageModel {
    let (used, total) = disk_usage_bytes(home);
    if total == 0 {
        return DiskUsageModel {
            label: SharedString::from(""),
            used_text: SharedString::from(""),
            total_text: SharedString::from(""),
            fraction: 0.0,
        };
    }
    DiskUsageModel {
        label: SharedString::from("Dahili Depolama"),
        used_text: SharedString::from(humansize::format_size(used, humansize::DECIMAL)),
        total_text: SharedString::from(humansize::format_size(total, humansize::DECIMAL)),
        fraction: (used as f32 / total as f32).clamp(0.0, 1.0),
    }
}

/// Navigate to the XDG directory that best represents a category.
/// Falls back to home if the directory does not exist.
fn xdg_dir_for_category(category: &str, home: &std::path::Path) -> std::path::PathBuf {
    let candidate = match category {
        "images"    => dirs::picture_dir(),
        "audio"     => dirs::audio_dir(),
        "videos"    => dirs::video_dir(),
        "docs"      => dirs::document_dir(),
        "downloads" => dirs::download_dir(),
        _           => None,
    };
    candidate
        .filter(|p| p.exists())
        .unwrap_or_else(|| home.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::{archive_file_name, breadcrumb_segments, copy_external, suggested_archive_stem};
    use crate::security::{AllowedRoot, Sandbox};

    #[test]
    fn archive_name_normalisation() {
        assert_eq!(archive_file_name(" bacakos ").as_deref(), Some("bacakos.zip"));
        assert_eq!(archive_file_name("yedek.zip").as_deref(), Some("yedek.zip"));
        assert_eq!(archive_file_name("Yedek.ZIP").as_deref(), Some("Yedek.ZIP"));
        assert_eq!(archive_file_name(".gizli").as_deref(), Some(".gizli.zip"));
        assert_eq!(archive_file_name("v1.2").as_deref(), Some("v1.2.zip"));
        for bad in ["", "  ", ".", "..", ".zip", "a/b", "../x"] {
            assert_eq!(archive_file_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn archive_name_suggestion() {
        let d = std::env::temp_dir().join(format!("altay-sugg-{}", std::process::id()));
        std::fs::create_dir_all(d.join("bacakos")).unwrap();
        std::fs::create_dir_all(d.join("v1.2")).unwrap();
        std::fs::write(d.join("rapor.pdf"), b"x").unwrap();
        // One folder keeps its whole name (dots included).
        assert_eq!(suggested_archive_stem(&d, &[d.join("bacakos")]), "bacakos");
        assert_eq!(suggested_archive_stem(&d, &[d.join("v1.2")]), "v1.2");
        // One file drops its extension.
        assert_eq!(suggested_archive_stem(&d, &[d.join("rapor.pdf")]), "rapor");
        // Several items: the folder they are in.
        let dir_name = d.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(suggested_archive_stem(&d, &[d.join("bacakos"), d.join("rapor.pdf")]), dir_name);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn breadcrumbs_start_at_root_label() {
        let home = std::env::temp_dir().join(format!("altay-bc-{}", std::process::id()));
        std::fs::create_dir_all(home.join("Documents/Work")).unwrap();
        let canon = std::fs::canonicalize(&home).unwrap();
        let sb = Sandbox::with_roots(vec![AllowedRoot::home(canon.clone())]);

        let segs = breadcrumb_segments(&sb, &canon.join("Documents/Work"));
        let labels: Vec<&str> = segs.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(labels, ["Home", "Documents", "Work"]);
        // Each segment's path is the cumulative ancestor.
        assert_eq!(segs[0].1, canon.to_string_lossy());
        assert_eq!(segs[2].1, canon.join("Documents/Work").to_string_lossy());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn copy_external_handles_nested_dirs() {
        let base = std::env::temp_dir().join(format!("altay-import-{}", std::process::id()));
        let src = base.join("src");
        std::fs::create_dir_all(src.join("inner")).unwrap();
        std::fs::write(src.join("a.txt"), b"alpha").unwrap();
        std::fs::write(src.join("inner/b.txt"), b"beta").unwrap();

        let dst = base.join("dst");
        copy_external(&src, &dst).unwrap();
        assert_eq!(std::fs::read(dst.join("a.txt")).unwrap(), b"alpha");
        assert_eq!(std::fs::read(dst.join("inner/b.txt")).unwrap(), b"beta");
        let _ = std::fs::remove_dir_all(&base);
    }
}
