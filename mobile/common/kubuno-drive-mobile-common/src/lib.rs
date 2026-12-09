//! Kubuno Drive for mobile - the app, portable (no OS, no window system).
//!
//! The app is a set of `.kbview` screens (`views/`, edited in Visual Studio like every Kubuno view) rendered by the
//! shared Kubuno mobile renderer (`kubuno-mobile-render`, core repository). The account comes from the core: the
//! shared sign-in screens (`kubuno-mobile-signin`) and the session (`kubuno-mobile-account`). The Android and iOS
//! entry points (`../android`, `../ios`) hand [`APP`] to the shell of their OS.
//!
//! This module is the view-model: it holds the app state on the UI thread, runs the real Drive server calls off it
//! ([`net`]) and publishes the state to the data-bound screens. Wired so far: sign in (or restore the session), browse
//! the folders (list, breadcrumb, back, sort field and direction) and the account screen with sign-out. The rest of
//! the screens are still the converted static designs and are wired in the following passes.
// Clippy on the Android target wrongly reports the (already `const`) thread-local initializers as non-const.
#![allow(clippy::missing_const_for_thread_local)]

mod format;
mod actions;
mod lists;
mod net;
mod transfers;
mod platform;
mod upload;
mod viewer;
#[cfg(test)]
mod testing;

use std::cell::RefCell;

use kubuno_mobile_account::{platform_store, spawn, ApiClient, ApiError, ErrorClass, Session};
use kubuno_mobile_render::{post_ui, register_dynamic_image, set_data, unregister_dynamic_image, App, Scope, TapEvent};

use format::{date_text, size_text, sort_files, sort_folders, Kind, SortField};
use net::{Crumb, File, Folder};
use viewer::{Plan, Preview, Viewer};
use actions::{close_sheet, confirm_trash, dialog_ok, move_here, move_open, move_up, open_sheet, sheet_info, start_move, start_new_folder, start_rename, toggle_star};

pub use transfers::upload_files;
pub use upload::{set_picker, PickedFile, Reader};
pub use lists::set_clipboard_hook;
pub use viewer::set_save_hook;

/// The `browser.kbview` screen: the folder listing.
pub const BROWSER: &str = include_str!("views/browser.kbview");
/// The `account.kbview` screen.
pub const ACCOUNT: &str = include_str!("views/account.kbview");
/// The `browser_grid.kbview` screen.
pub const BROWSER_GRID: &str = include_str!("views/browser_grid.kbview");
/// The `device_accounts.kbview` screen.
pub const DEVICE_ACCOUNTS: &str = include_str!("views/device_accounts.kbview");
/// The `share_dialog.kbview` screen: the public link of a file.
pub const SHARE_DIALOG: &str = include_str!("views/share_dialog.kbview");
/// The `empty_folder.kbview` screen.
pub const EMPTY_FOLDER: &str = include_str!("views/empty_folder.kbview");
/// The `viewer.kbview` screen: a file preview with its details.
pub const VIEWER: &str = include_str!("views/viewer.kbview");
/// The `move_sheet.kbview` screen.
pub const MOVE_SHEET: &str = include_str!("views/move_sheet.kbview");
/// The `confirm_dialog.kbview` screen: confirming a destructive action.
pub const CONFIRM_DIALOG: &str = include_str!("views/confirm_dialog.kbview");
/// The `recent.kbview` screen.
pub const RECENT: &str = include_str!("views/recent.kbview");
/// The `name_dialog.kbview` screen: renaming an item or naming a new folder.
pub const NAME_DIALOG: &str = include_str!("views/name_dialog.kbview");
/// The `search.kbview` screen.
pub const SEARCH: &str = include_str!("views/search.kbview");
/// The `settings.kbview` screen.
pub const SETTINGS: &str = include_str!("views/settings.kbview");
/// The `sheet_actions.kbview` screen.
pub const SHEET_ACTIONS: &str = include_str!("views/sheet_actions.kbview");
/// The `sort_sheet.kbview` screen.
pub const SORT_SHEET: &str = include_str!("views/sort_sheet.kbview");
/// The `starred.kbview` screen.
pub const STARRED: &str = include_str!("views/starred.kbview");
/// The `transfers.kbview` screen.
pub const TRANSFERS: &str = include_str!("views/transfers.kbview");
/// The `trash.kbview` screen.
pub const TRASH: &str = include_str!("views/trash.kbview");

/// Where each wired screen sits in [`VIEWS`].
const IDX_BROWSER: usize = 0;
const IDX_ACCOUNT: usize = 1;
const IDX_VIEWER: usize = 6;
const IDX_MOVE_SHEET: usize = 7;
const IDX_TRANSFERS: usize = 16;
const IDX_SHARE: usize = 4;
const IDX_RECENT: usize = 9;
const IDX_SEARCH: usize = 11;
const IDX_STARRED: usize = 15;
const IDX_TRASH: usize = 17;
const IDX_CONFIRM: usize = 8;
const IDX_NAME_DIALOG: usize = 10;
const IDX_ITEM_SHEET: usize = 13;
const IDX_SORT_SHEET: usize = 14;
/// Where the shared sign-in screens start in [`VIEWS`].
const SIGNIN_FIRST: usize = 18;

/// Every screen: the app's own, then the shared sign-in screens of the core.
pub const VIEWS: &[&str] = &[
    BROWSER,
    ACCOUNT,
    BROWSER_GRID,
    DEVICE_ACCOUNTS,
    SHARE_DIALOG,
    EMPTY_FOLDER,
    VIEWER,
    MOVE_SHEET,
    CONFIRM_DIALOG,
    RECENT,
    NAME_DIALOG,
    SEARCH,
    SETTINGS,
    SHEET_ACTIONS,
    SORT_SHEET,
    STARRED,
    TRANSFERS,
    TRASH,
    kubuno_mobile_signin::SERVER,
    kubuno_mobile_signin::LOGIN,
    kubuno_mobile_signin::TOTP,
];

/// The name of the drive root in the title and the breadcrumb.
const ROOT_TITLE: &str = "Mon Drive";

/// Which full-screen view is shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Screen {
    SignIn,
    Browser,
    Account,
    SortSheet,
    Viewer,
    ItemSheet,
    NameDialog,
    Confirm,
    MoveSheet,
    Transfers,
    /// The lists that sit beside the folder browser (the bottom tabs).
    Search,
    Recent,
    Starred,
    Trash,
    /// The public link of a file.
    Share,
}

/// The app state, on the UI thread (the shell runs `setup`, the events and the rendering on one thread).
struct State {
    screen: Screen,
    session: Option<Session>,
    account_label: String,
    account_email: String,
    account_username: String,
    account_server: String,

    /// The folders opened from the root to the one on screen (empty = the drive root).
    path: Vec<Crumb>,
    folders: Vec<Folder>,
    files: Vec<File>,
    /// The loading / empty / error line of the listing.
    status: String,
    /// Bumped on every listing load, so a late answer for a superseded load is ignored.
    gen: u64,
    sort: SortField,
    descending: bool,
    /// The file open in the viewer.
    viewer: Option<Viewer>,
    /// Bumped on every viewer open or close, so a late preview for a closed viewer is ignored.
    viewer_gen: u64,
    /// The item the action sheet, the rename, the confirmation and the move are about.
    target: Option<Target>,
    /// What the name dialog is for.
    dialog: Dialog,
    dialog_error: String,
    /// The destination picker of a move.
    mover: Mover,
    /// The uploads of this session, and the line the transfers screen shows when there is something to say.
    transfers: Vec<transfers::Transfer>,
    transfers_note: String,
    next_transfer: u64,
    /// The screen the sheets, dialogs and the viewer go back to (the browser, or one of the list tabs).
    base: Screen,
    /// The list tab on screen.
    list: lists::ListState,
    /// The confirmation on screen is for deleting for good (the trash), not for trashing.
    confirm_delete: bool,
}

/// An item (file or folder) picked from the listing.
#[derive(Clone, Debug, PartialEq)]
struct Target {
    id: String,
    name: String,
    is_folder: bool,
    starred: bool,
    /// The file itself, for a file (the viewer opens from it).
    file: Option<File>,
}

/// What the name dialog asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dialog {
    Rename,
    NewFolder,
}

/// The destination picker: the folders of one level, and the way down from the root.
#[derive(Clone, Debug, Default)]
struct Mover {
    path: Vec<Crumb>,
    folders: Vec<Folder>,
    status: String,
    gen: u64,
}

impl State {
    const fn new() -> Self {
        State {
            screen: Screen::SignIn,
            session: None,
            account_label: String::new(),
            account_email: String::new(),
            account_username: String::new(),
            account_server: String::new(),
            path: Vec::new(),
            folders: Vec::new(),
            files: Vec::new(),
            status: String::new(),
            gen: 0,
            sort: SortField::Name,
            descending: false,
            viewer: None,
            viewer_gen: 0,
            target: None,
            dialog: Dialog::Rename,
            dialog_error: String::new(),
            mover: Mover { path: Vec::new(), folders: Vec::new(), status: String::new(), gen: 0 },
            transfers: Vec::new(),
            transfers_note: String::new(),
            next_transfer: 0,
            base: Screen::Browser,
            list: lists::ListState::new(),
            confirm_delete: false,
        }
    }

    /// The id of the open folder (`None` = the root).
    fn folder_id(&self) -> Option<String> {
        self.path.last().map(|c| c.id.clone())
    }
}

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State::new()) };
}

fn screen() -> Screen {
    STATE.with(|s| s.borrow().screen)
}

/// The authenticated API client of the current session, if signed in (cheap to clone, `Send`).
fn api() -> Option<ApiClient> {
    STATE.with(|s| s.borrow().session.as_ref().map(|x| x.api.clone()))
}

/// Whether a transport error means the session is over: the user must sign in again.
fn session_expired(e: &ApiError) -> bool {
    e.class() == ErrorClass::SessionExpired
}

// ── What the screens bind to ──────────────────────────────────────────────────────────────────────────────────────

/// The text of a boolean a view tests with `Visible="{Bind …}"`: `1` when on, empty when off.
fn flag(on: bool) -> &'static str {
    if on {
        "1"
    } else {
        ""
    }
}

/// The one or two letters an avatar shows (first letter of the first two words).
fn initials(name: &str) -> String {
    let letters: String = name
        .split(|c: char| c.is_whitespace() || c == '@' || c == '.')
        .filter(|p| !p.is_empty())
        .take(2)
        .filter_map(|p| p.chars().next())
        .flat_map(char::to_uppercase)
        .collect();
    if letters.is_empty() {
        "?".to_string()
    } else {
        letters
    }
}

/// The scope of a folder row.
fn folder_scope(f: &Folder) -> Scope {
    Scope::new().set("name", f.name.clone()).set("is_starred", flag(f.is_starred))
}

/// The scope of a file row: its two-part meta line, its icon kind and its star.
fn file_scope(f: &File) -> Scope {
    let kind = Kind::of(&f.mime_type, &f.name);
    let date = date_text(&f.updated_at);
    let meta = if date.is_empty() { size_text(f.size_bytes) } else { format!("Modifié {date} · {}", size_text(f.size_bytes)) };
    Scope::new()
        .set("name", f.name.clone())
        .set("meta", meta)
        .set("is_starred", flag(f.is_starred))
        .set("thumb", "")
        .set("k_image", flag(kind == Kind::Image))
        .set("k_video", flag(kind == Kind::Video))
        .set("k_audio", flag(kind == Kind::Audio))
        .set("k_pdf", flag(kind == Kind::Pdf))
        .set("k_sheet", flag(kind == Kind::Sheet))
        .set("k_archive", flag(kind == Kind::Archive))
        .set("k_text", flag(kind == Kind::Text))
        .set("k_other", flag(kind == Kind::Other))
}

/// The data the screens bind to, built from the state (pure, so it is unit-tested).
fn build_scope(s: &State) -> Scope {
    let title = s.path.last().map_or(ROOT_TITLE, |c| c.name.as_str());
    let crumbs = std::iter::once(ROOT_TITLE).chain(s.path.iter().map(|c| c.name.as_str())).collect::<Vec<_>>().join(" › ");
    let handle = match (s.account_username.is_empty(), s.account_server.is_empty()) {
        (false, false) => format!("@{} · {}", s.account_username, s.account_server),
        (false, true) => format!("@{}", s.account_username),
        _ => s.account_server.clone(),
    };
    let base = Scope::new()
        .set("title", title)
        .set("crumbs", crumbs)
        .set("has_parent", flag(!s.path.is_empty()))
        .set("at_root", flag(s.path.is_empty()))
        .set("avatar_initials", initials(&s.account_label))
        .set("sort_label", s.sort.label())
        .set("dir_asc", flag(!s.descending))
        .set("dir_desc", flag(s.descending))
        .set("on_name", flag(s.sort == SortField::Name))
        .set("on_date", flag(s.sort == SortField::Date))
        .set("on_size", flag(s.sort == SortField::Size))
        .set("on_type", flag(s.sort == SortField::Type))
        .set("on_asc", flag(!s.descending))
        .set("on_desc", flag(s.descending))
        .set("has_status", flag(!s.status.is_empty()))
        .set("status", s.status.clone())
        .set("has_folders", flag(!s.folders.is_empty()))
        .set("has_files", flag(!s.files.is_empty()))
        .list("folders", s.folders.iter().map(folder_scope).collect())
        .list("files", s.files.iter().map(file_scope).collect())
        .set("account_name", s.account_label.clone())
        .set("account_initials", initials(&s.account_label))
        .set("account_handle", handle)
        .set("account_email", s.account_email.clone())
        .set("account_server", s.account_server.clone());
    let base = lists::extend(transfers::extend(actions::extend(base, s), s), s);
    match &s.viewer {
        Some(v) => viewer::extend(base, v),
        None => base,
    }
}

/// Publish the app state to the views. While signing in, the shared sign-in publishes its own data instead.
fn publish() {
    if screen() == Screen::SignIn {
        return;
    }
    let scope = STATE.with(|s| build_scope(&s.borrow()));
    set_data(scope);
}

/// The index into [`VIEWS`] the current screen maps to (the shell renders this).
fn view_index() -> usize {
    match screen() {
        Screen::SignIn => SIGNIN_FIRST + kubuno_mobile_signin::view_index(),
        Screen::Browser => IDX_BROWSER,
        Screen::Account => IDX_ACCOUNT,
        Screen::SortSheet => IDX_SORT_SHEET,
        Screen::Viewer => IDX_VIEWER,
        Screen::ItemSheet => IDX_ITEM_SHEET,
        Screen::NameDialog => IDX_NAME_DIALOG,
        Screen::Confirm => IDX_CONFIRM,
        Screen::MoveSheet => IDX_MOVE_SHEET,
        Screen::Transfers => IDX_TRANSFERS,
        Screen::Search => IDX_SEARCH,
        Screen::Recent => IDX_RECENT,
        Screen::Starred => IDX_STARRED,
        Screen::Trash => IDX_TRASH,
        Screen::Share => IDX_SHARE,
    }
}

/// Handle an event of the view on screen. While signing in, the shared sign-in handles it.
fn on_event(ev: &TapEvent) {
    if screen() == Screen::SignIn {
        kubuno_mobile_signin::handle(ev);
        return;
    }
    match ev.handler.as_str() {
        "open_folder" => open_folder(ev.item),
        "go_up" => go_up(),
        "refresh" => load_folder(),
        "open_sort" => set_screen(Screen::SortSheet),
        "close_sheet" => close_sheet(),
        "sort_by_name" => set_sort(Some(SortField::Name), None),
        "sort_by_date" => set_sort(Some(SortField::Date), None),
        "sort_by_size" => set_sort(Some(SortField::Size), None),
        "sort_by_type" => set_sort(Some(SortField::Type), None),
        "sort_asc" => set_sort(None, Some(false)),
        "sort_desc" => set_sort(None, Some(true)),
        "toggle_sort_dir" => {
            let next = !STATE.with(|s| s.borrow().descending);
            set_sort(None, Some(next));
        }
        "open_file" => open_file(ev.item),
        "folder_menu" => open_sheet(ev.item, true),
        "file_menu" => open_sheet(ev.item, false),
        "sheet_info" => sheet_info(),
        "sheet_download" => {
            sheet_info();
            download_file();
        }
        "sheet_rename" => start_rename(),
        "new_folder" => start_new_folder(),
        "dialog_ok" => dialog_ok(),
        "sheet_star" => toggle_star(),
        "sheet_trash" => set_screen(Screen::Confirm),
        "confirm_yes" => confirm_trash(),
        "sheet_move" => start_move(),
        "move_open" => move_open(ev.item),
        "move_up" => move_up(),
        "move_here" => move_here(),
        "close_viewer" => close_viewer(),
        "download_file" => download_file(),
        "start_upload" => transfers::start_upload(),
        "close_transfers" => close_sheet(),
        "clear_done" => transfers::clear_done(),
        "retry_transfer" => transfers::retry(ev.item),
        "show_files" => lists::show_files(),
        "show_recent" => lists::show(Screen::Recent),
        "show_starred" => lists::show(Screen::Starred),
        "show_trash" => lists::show(Screen::Trash),
        "open_search" => lists::show(Screen::Search),
        "search_submit" => lists::search_submit(),
        "refresh_list" => lists::load(),
        "row_open" => lists::row_open(ev.item),
        "row_more" => lists::row_more(ev.item),
        "row_restore" => lists::row_restore(ev.item),
        "row_delete" => lists::row_delete(ev.item),
        "sheet_share" => lists::start_share(),
        "copy_link" => lists::copy_link(),
        "open_account" => set_screen(Screen::Account),
        "close_account" => close_sheet(),
        "sign_out" => sign_out(),
        _ => {}
    }
}

fn set_screen(next: Screen) {
    STATE.with(|s| s.borrow_mut().screen = next);
    publish();
}

// ── Browsing ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// The result of one listing: the folders and the files of the open folder.
type Listing = Result<(Vec<Folder>, Vec<File>), ApiError>;

/// Load the open folder: the loading line shows now (only while there is nothing to show, so a reload does not blank
/// the list); the two calls run on a worker and the result is posted back.
fn load_folder() {
    let Some(api) = api() else { return };
    let (folder, gen) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.gen = s.gen.wrapping_add(1);
        s.status = if s.folders.is_empty() && s.files.is_empty() { "Chargement…".into() } else { String::new() };
        (s.folder_id(), s.gen)
    });
    publish();
    spawn(async move {
        let result = async {
            let folders = net::list_folders(&api, folder.as_deref()).await?;
            let files = net::list_files(&api, folder.as_deref()).await?;
            Ok((folders, files))
        }
        .await;
        post_ui(move || finish_load(gen, result));
    });
}

fn finish_load(gen: u64, result: Listing) {
    if STATE.with(|s| s.borrow().gen) != gen {
        return; // a newer load (or a sign-out) superseded this one
    }
    match result {
        Ok((folders, files)) => STATE.with(|s| {
            let mut s = s.borrow_mut();
            log::info!("KUBUNO: folder loaded: {} folders, {} files", folders.len(), files.len());
            s.folders = folders.into_iter().filter(|f| !f.is_trashed).collect();
            s.files = files.into_iter().filter(|f| !f.is_trashed).collect();
            sort_in_place(&mut s);
            s.status = if s.folders.is_empty() && s.files.is_empty() { "Ce dossier est vide.".into() } else { String::new() };
        }),
        Err(e) if session_expired(&e) => return begin_sign_in(),
        Err(e) => {
            log::warn!("KUBUNO: folder failed: {e}");
            STATE.with(|s| s.borrow_mut().status = "Impossible de charger ce dossier. Touchez pour réessayer.".into());
        }
    }
    publish();
}

fn sort_in_place(s: &mut State) {
    let (field, desc) = (s.sort, s.descending);
    sort_folders(&mut s.folders, field, desc);
    sort_files(&mut s.files, field, desc);
}

/// Change the sort field and / or the direction; the sheet closes on a field choice.
fn set_sort(field: Option<SortField>, descending: Option<bool>) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if let Some(f) = field {
            s.sort = f;
            s.screen = s.base;
        }
        if let Some(d) = descending {
            s.descending = d;
        }
        sort_in_place(&mut s);
    });
    publish();
}

/// A folder row was tapped: step into it.
fn open_folder(item: Option<usize>) {
    let opened = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let f = item.and_then(|i| s.folders.get(i))?.clone();
        s.path.push(Crumb { id: f.id, name: f.name });
        s.folders.clear();
        s.files.clear();
        Some(())
    });
    if opened.is_some() {
        load_folder();
    }
}

/// Back to the parent folder.
fn go_up() {
    let moved = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.path.pop().is_some().then(|| {
            s.folders.clear();
            s.files.clear();
        })
    });
    if moved.is_some() {
        load_folder();
    }
}

/// Open the folder `id` from elsewhere than the browser (a list row): show it in the browser at once, then learn its
/// ancestors for the breadcrumb and the way back up.
fn open_folder_by_id(id: String, name: String) {
    let Some(api) = api() else { return };
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.base = Screen::Browser;
        s.screen = Screen::Browser;
        s.list.clear();
        s.path = vec![Crumb { id: id.clone(), name }];
        s.folders.clear();
        s.files.clear();
    });
    load_folder();
    spawn(async move {
        let result = net::folder_path(&api, &id).await;
        post_ui(move || {
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                if let (Ok(path), Some(last)) = (result, s.path.last()) {
                    if path.last().is_some_and(|c| c.id == last.id) {
                        s.path = path;
                    }
                }
            });
            publish();
        });
    });
}

// ── The viewer ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// The renderer key of a file's preview image.
fn image_key(id: &str) -> String {
    format!("drive-{id}")
}

/// A file row was tapped: open it in the viewer and fetch what it needs to show.
fn open_file(item: Option<usize>) {
    let file = STATE.with(|s| item.and_then(|i| s.borrow().files.get(i).cloned()));
    if let Some(file) = file {
        open_viewer(file);
    }
}

/// Show `file` in the viewer and fetch its preview.
fn open_viewer(file: File) {
    let Some(api) = api() else { return };
    let opened = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.viewer_gen = s.viewer_gen.wrapping_add(1);
        let gen = s.viewer_gen;
        let plan = viewer::plan(&file);
        let preview = match plan {
            Plan::Nothing(why) => Preview::Message(why.to_string()),
            _ => Preview::Loading,
        };
        s.viewer = Some(Viewer { file: file.clone(), preview, save_status: String::new() });
        s.screen = Screen::Viewer;
        Some((file, plan, gen))
    });
    let Some((file, plan, gen)) = opened else { return };
    publish();
    if matches!(plan, Plan::Nothing(_)) {
        return;
    }
    spawn(async move {
        let bytes = match plan {
            Plan::ImageThumbnail => net::thumbnail(&api, &file.id).await,
            _ => net::download(&api, &file.id).await,
        };
        post_ui(move || finish_preview(gen, plan, bytes));
    });
}

fn finish_preview(gen: u64, plan: Plan, bytes: Result<Vec<u8>, ApiError>) {
    if STATE.with(|s| s.borrow().viewer_gen) != gen {
        return; // the viewer was closed or reopened meanwhile
    }
    let preview = match bytes {
        Err(e) if session_expired(&e) => return begin_sign_in(),
        Err(e) => {
            log::warn!("KUBUNO: preview failed: {e}");
            Preview::Message("Impossible de charger l'aperçu.".into())
        }
        Ok(bytes) => match plan {
            Plan::Text => match viewer::text_of(&bytes) {
                Some(t) if !t.trim().is_empty() => Preview::Text(t),
                Some(_) => Preview::Message("Ce fichier est vide.".into()),
                None => Preview::Message("Ce fichier n'est pas du texte. Téléchargez-le pour l'ouvrir.".into()),
            },
            _ => STATE.with(|s| {
                let id = s.borrow().viewer.as_ref().map(|v| v.file.id.clone()).unwrap_or_default();
                let key = image_key(&id);
                register_dynamic_image(&key, &bytes);
                Preview::Image(key)
            }),
        },
    };
    STATE.with(|s| {
        if let Some(v) = s.borrow_mut().viewer.as_mut() {
            v.preview = preview;
        }
    });
    publish();
}

fn close_viewer() {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.viewer_gen = s.viewer_gen.wrapping_add(1);
        if let Some(v) = s.viewer.take() {
            unregister_dynamic_image(&image_key(&v.file.id));
        }
        s.screen = s.base;
    });
    publish();
}

/// Download the open file and hand it to the shell's save hook.
fn download_file() {
    let Some(api) = api() else { return };
    let Some((file, gen)) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let gen = s.viewer_gen;
        let v = s.viewer.as_mut()?;
        v.save_status = "Téléchargement…".into();
        Some((v.file.clone(), gen))
    }) else { return };
    publish();
    spawn(async move {
        let bytes = net::download(&api, &file.id).await;
        post_ui(move || finish_download(gen, file, bytes));
    });
}

fn finish_download(gen: u64, file: File, bytes: Result<Vec<u8>, ApiError>) {
    if STATE.with(|s| s.borrow().viewer_gen) != gen {
        return;
    }
    let line = match bytes {
        Err(e) if session_expired(&e) => return begin_sign_in(),
        Err(e) => {
            log::warn!("KUBUNO: download failed: {e}");
            "Téléchargement impossible. Réessayez.".to_string()
        }
        Ok(bytes) => viewer::save(&file.name, &file.mime_type, &bytes),
    };
    STATE.with(|s| {
        if let Some(v) = s.borrow_mut().viewer.as_mut() {
            v.save_status = line;
        }
    });
    publish();
}

// ── Account ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// Show the shared sign-in screens; the session comes back to [`signed_in`]. Whatever the previous account had on
/// screen is dropped.
fn begin_sign_in() {
    STATE.with(|s| {
        let gen = s.borrow().gen.wrapping_add(1);
        *s.borrow_mut() = State { gen, ..State::new() };
    });
    kubuno_mobile_signin::start("Kubuno Drive", signed_in);
}

/// A session is open (just signed in, or restored at launch): show the drive root and load it.
fn signed_in(session: Session) {
    log::info!("KUBUNO: Drive session for {} on {}", session.account.label, session.account.server);
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.account_label = session.account.label.clone();
        s.account_server = session.account.server.split_once("://").map_or(session.account.server.clone(), |(_, h)| h.into());
        s.session = Some(session);
        s.screen = Screen::Browser;
        s.base = Screen::Browser;
        s.list.clear();
        s.path.clear();
        s.folders.clear();
        s.files.clear();
    });
    load_folder();
    refresh_profile();
}

/// Fetch the user's profile through the session (`GET /api/v1/me`): keeps the account name current and proves the
/// session works. An expired session sends the user back to sign in.
fn refresh_profile() {
    let Some(session) = STATE.with(|s| s.borrow().session.clone()) else { return };
    spawn(async move {
        let result = session.me().await;
        post_ui(move || match result {
            Ok(user) => {
                STATE.with(|s| {
                    let mut s = s.borrow_mut();
                    s.account_label = user.label();
                    s.account_email = user.email.clone().unwrap_or_default();
                    s.account_username = user.username.clone().unwrap_or_default();
                });
                publish();
            }
            Err(e) if e.is_session_expired() => {
                log::warn!("KUBUNO: the session has expired: sign in again");
                begin_sign_in();
            }
            Err(e) => log::warn!("KUBUNO: profile not refreshed: {e}"),
        });
    });
}

/// Sign out: close the server session (best effort), forget the account here, back to the sign-in screens.
fn sign_out() {
    let Some(session) = STATE.with(|s| s.borrow_mut().session.take()) else { return begin_sign_in() };
    spawn(async move {
        let result = session.sign_out(platform_store()).await;
        post_ui(move || {
            if let Err(e) = result {
                log::warn!("KUBUNO: sign-out: {e}");
            }
            begin_sign_in();
        });
    });
}

/// Reopen the last session (or start the sign-in). The shell calls it once, on its UI thread, after installing the OS
/// secret store and before the first frame (through [`APP`]).
pub fn setup() {
    platform::install_hooks();
    match Session::restore_last(platform_store()) {
        Ok(Some(session)) => signed_in(session),
        Ok(None) => begin_sign_in(),
        Err(e) => {
            log::error!("KUBUNO: cannot restore the session: {e}");
            begin_sign_in();
        }
    }
}

/// The Kubuno Drive app, as the shells run it.
pub const APP: App =
    App { id: "drive", label: "Kubuno Drive", views: VIEWS, setup, on_event: Some(on_event), view_index: Some(view_index) };

/// Fill the data context with a sample drive, for tools that render the screens off-device (the `render_views`
/// example): nothing here talks to a server or touches the real state of a running app.
#[doc(hidden)]
pub fn preview_data() {
    let file = |id: &str, name: &str, mime: &str, size: i64, starred: bool| File {
        id: id.into(),
        name: name.into(),
        mime_type: mime.into(),
        size_bytes: size,
        is_starred: starred,
        updated_at: "2026-06-30T09:00:00Z".into(),
        created_at: "2026-06-01T09:00:00Z".into(),
        ..File::default()
    };
    let mut s = State::new();
    s.account_label = "Camille Martin".into();
    s.account_email = "camille@kubuno.com".into();
    s.account_username = "camille".into();
    s.account_server = "dev.kubuno.com".into();
    s.path = vec![Crumb { id: "d1".into(), name: "Documents".into() }];
    s.folders = vec![
        Folder { id: "f1".into(), name: "Comptabilité".into(), ..Folder::default() },
        Folder { id: "f2".into(), name: "Photos".into(), is_starred: true, ..Folder::default() },
    ];
    s.files = vec![
        file("a", "Rapport annuel.pdf", "application/pdf", 2_516_582, true),
        file("b", "Plage.jpg", "image/jpeg", 5_347_737, false),
        file("c", "Budget 2026.xlsx", "application/vnd.ms-excel", 188_416, false),
        file("d", "Notes de réunion.txt", "text/plain", 3_200, false),
    ];
    s.target = s.files.first().map(|f| Target { id: f.id.clone(), name: f.name.clone(), is_folder: false, starred: true, file: Some(f.clone()) });
    s.viewer = Some(Viewer {
        file: s.files[3].clone(),
        preview: Preview::Text("Réunion du 30 juin\n- Valider le budget\n- Préparer le rapport annuel\n- Planifier la migration".into()),
        save_status: String::new(),
    });
    s.list.folders = vec![Folder { id: "t".into(), name: "Ancien dossier".into(), ..Folder::default() }];
    s.list.files = s.files.clone();
    s.list.share_link = "https://dev.kubuno.com/api/v1/drive/share/Zk3pQ8xW1a".into();
    s.list.share_status = "Toute personne disposant de ce lien peut télécharger le fichier.".into();
    s.mover.path = vec![Crumb { id: "d1".into(), name: "Documents".into() }];
    s.mover.folders = s.folders.clone();
    s.confirm_delete = false;
    let pick = |name: &str, size: u64, sent: u64, state: transfers::TState| transfers::Transfer {
        id: size,
        file: PickedFile { name: name.into(), mime: String::new(), size, read: std::sync::Arc::new(|_, _| Ok(Vec::new())) },
        folder: None,
        sent,
        state,
    };
    s.transfers = vec![
        pick("Vacances 2026.zip", 120_000_000, 42_000_000, transfers::TState::Running),
        pick("Facture.pdf", 90_000, 90_000, transfers::TState::Done),
        pick("Video.mp4", 900_000_000, 0, transfers::TState::Failed("Espace insuffisant.".into())),
    ];
    set_data(build_scope(&s));
}

#[cfg(test)]
mod tests {
    use super::*;
    use kubuno_mobile_render::{render_view, run_ui_tasks};

    fn reset() {
        STATE.with(|s| *s.borrow_mut() = State::new());
    }

    fn on(scope: &Scope, key: &str) -> bool {
        scope.text(key).is_some_and(|t| !t.trim().is_empty())
    }

    fn folder(id: &str, name: &str) -> Folder {
        Folder { id: id.into(), name: name.into(), updated_at: "2026-06-30T08:00:00Z".into(), ..Folder::default() }
    }

    fn file(id: &str, name: &str, mime: &str, size: i64) -> File {
        File { id: id.into(), name: name.into(), mime_type: mime.into(), size_bytes: size, updated_at: "2026-06-30T08:00:00Z".into(), ..File::default() }
    }

    fn tap(handler: &str, item: Option<usize>) -> TapEvent {
        TapEvent { name: None, handler: handler.into(), x: 0.0, y: 0.0, text: None, key: None, item }
    }

    #[test]
    fn every_screen_renders() {
        for src in VIEWS {
            assert!(render_view(src, 1080, 2340, None, None).is_some());
        }
    }

    #[test]
    fn the_screen_indexes_point_at_their_views() {
        assert_eq!(VIEWS[IDX_BROWSER], BROWSER);
        assert_eq!(VIEWS[IDX_ACCOUNT], ACCOUNT);
        assert_eq!(VIEWS[IDX_SORT_SHEET], SORT_SHEET);
        assert_eq!(VIEWS[IDX_VIEWER], VIEWER);
        assert_eq!(VIEWS[IDX_TRANSFERS], TRANSFERS);
        assert_eq!(VIEWS[IDX_SHARE], SHARE_DIALOG);
        assert_eq!(VIEWS[IDX_RECENT], RECENT);
        assert_eq!(VIEWS[IDX_SEARCH], SEARCH);
        assert_eq!(VIEWS[IDX_STARRED], STARRED);
        assert_eq!(VIEWS[IDX_TRASH], TRASH);
        assert_eq!(VIEWS[SIGNIN_FIRST], kubuno_mobile_signin::SERVER);
        assert_eq!(VIEWS.len(), SIGNIN_FIRST + 3);
    }

    #[test]
    fn a_launch_without_an_account_opens_the_sign_in() {
        reset();
        assert_eq!(view_index(), SIGNIN_FIRST);
    }

    #[test]
    fn the_scope_describes_the_open_folder() {
        reset();
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.screen = Screen::Browser;
            s.account_label = "Zoé Test".into();
            s.path = vec![Crumb { id: "a".into(), name: "Docs".into() }, Crumb { id: "b".into(), name: "2026".into() }];
            s.folders = vec![folder("f1", "Rapports")];
            s.files = vec![file("x", "Plage.jpg", "image/jpeg", 2_516_582)];
        });
        let scope = STATE.with(|s| build_scope(&s.borrow()));
        assert_eq!(scope.text("title"), Some("2026"));
        assert_eq!(scope.text("crumbs"), Some("Mon Drive › Docs › 2026"));
        assert!(on(&scope, "has_parent") && !on(&scope, "at_root"));
        assert_eq!(scope.text("avatar_initials"), Some("ZT"));
        let files = scope.items("files").expect("files");
        assert_eq!(files[0].text("meta"), Some("Modifié 30 juin 2026 · 2,4 Mo"));
        assert!(on(&files[0], "k_image") && !on(&files[0], "k_pdf"));
        assert_eq!(scope.items("folders").expect("folders")[0].text("name"), Some("Rapports"));
    }

    #[test]
    fn sorting_reorders_the_listing_and_marks_the_choice() {
        reset();
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.screen = Screen::Browser;
            s.files = vec![file("1", "b.txt", "text/plain", 1), file("2", "a.txt", "text/plain", 9)];
        });
        on_event(&tap("sort_by_size", None));
        on_event(&tap("sort_desc", None));
        let scope = STATE.with(|s| build_scope(&s.borrow()));
        assert_eq!(scope.items("files").expect("files")[0].text("name"), Some("a.txt"));
        assert!(on(&scope, "on_size") && on(&scope, "on_desc") && on(&scope, "dir_desc") && !on(&scope, "on_name"));
        assert_eq!(scope.text("sort_label"), Some("Taille"));
        on_event(&tap("toggle_sort_dir", None));
        assert!(on(&STATE.with(|s| build_scope(&s.borrow())), "dir_asc"));
    }

    #[test]
    fn a_stale_answer_changes_nothing_and_an_empty_folder_says_so() {
        reset();
        STATE.with(|s| s.borrow_mut().gen = 3);
        finish_load(2, Ok((vec![folder("f", "Stale")], Vec::new())));
        assert!(STATE.with(|s| s.borrow().folders.is_empty()));
        finish_load(3, Ok((Vec::new(), Vec::new())));
        assert_eq!(STATE.with(|s| s.borrow().status.clone()), "Ce dossier est vide.");
    }

    #[test]
    fn browsing_loads_each_folder_from_the_server() {
        let _ui = testing::ui_lock();
        let mock = testing::serve(|_, path, query| match (path, query.contains("=f1")) {
            ("/api/v1/drive/folders", false) => (200, r#"{"folders":[{"id":"f1","name":"Docs","updated_at":"2026-06-01T00:00:00Z"},{"id":"f9","name":"Corbeille","is_trashed":true}]}"#.into()),
            ("/api/v1/drive/", false) => (200, r#"{"files":[{"id":"x","name":"b.pdf","mime_type":"application/pdf","size_bytes":2048}]}"#.into()),
            ("/api/v1/drive/folders", true) => (200, r#"{"folders":[]}"#.into()),
            ("/api/v1/drive/", true) => (200, r#"{"files":[{"id":"y","name":"a.txt","mime_type":"text/plain","size_bytes":5}]}"#.into()),
            ("/api/v1/me", _) => (200, r#"{"user":{"id":"u-test","email":"zoe@kubuno.test","username":"zoe"}}"#.into()),
            _ => (404, "{}".into()),
        });
        reset();
        signed_in(testing::test_session(&mock.base));
        testing::wait_until(|| STATE.with(|s| s.borrow().files.len() == 1 && !s.borrow().account_email.is_empty()));
        assert_eq!(STATE.with(|s| s.borrow().folders.len()), 1, "a trashed folder is not listed");
        assert_eq!(view_index(), IDX_BROWSER);

        on_event(&tap("open_folder", Some(0)));
        assert!(STATE.with(|s| s.borrow().folders.is_empty()), "the old listing is dropped at once");
        testing::wait_until(|| STATE.with(|s| s.borrow().files.first().is_some_and(|f| f.name == "a.txt")));
        assert!(mock.seen().iter().any(|r| r.target.contains("folder_id=f1") && r.bearer));
        assert_eq!(STATE.with(|s| s.borrow().path.len()), 1);

        on_event(&tap("go_up", None));
        testing::wait_until(|| STATE.with(|s| s.borrow().files.first().is_some_and(|f| f.name == "b.pdf")));
        assert!(STATE.with(|s| s.borrow().path.is_empty()));
        run_ui_tasks();
    }

    #[test]
    fn a_failed_load_offers_to_retry() {
        let _ui = testing::ui_lock();
        let mock = testing::serve(|_, _, _| (500, r#"{"error":"boom"}"#.into()));
        reset();
        signed_in(testing::test_session(&mock.base));
        testing::wait_until(|| STATE.with(|s| s.borrow().status.contains("réessayer")));
    }

    #[test]
    fn opening_a_text_file_shows_its_text_and_a_pdf_says_no_preview() {
        let _ui = testing::ui_lock();
        let mock = testing::serve(|_, path, _| match path {
            "/api/v1/drive/t1/download" => (200, "ligne un
ligne deux".into()),
            _ => (404, "{}".into()),
        });
        reset();
        signed_in(testing::test_session(&mock.base));
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.gen = s.gen.wrapping_add(1);
            s.files = vec![file("t1", "notes.txt", "text/plain", 20), file("p1", "doc.pdf", "application/pdf", 99)];
        });
        on_event(&tap("open_file", Some(0)));
        assert_eq!(view_index(), IDX_VIEWER);
        testing::wait_until(|| STATE.with(|s| matches!(s.borrow().viewer.as_ref().map(|v| v.preview.clone()), Some(Preview::Text(_)))));
        let scope = STATE.with(|s| build_scope(&s.borrow()));
        assert_eq!(scope.text("viewer_text"), Some("ligne un
ligne deux"));
        assert_eq!(scope.text("viewer_name"), Some("notes.txt"));

        on_event(&tap("download_file", None));
        testing::wait_until(|| STATE.with(|s| s.borrow().viewer.as_ref().is_some_and(|v| v.save_status.contains("pas encore disponible"))));

        on_event(&tap("close_viewer", None));
        assert_eq!(view_index(), IDX_BROWSER);
        on_event(&tap("open_file", Some(1)));
        let scope = STATE.with(|s| build_scope(&s.borrow()));
        assert!(scope.text("viewer_status").is_some_and(|t| t.contains("Aucun aperçu")));
    }

    #[test]
    fn a_preview_for_a_closed_viewer_is_dropped() {
        reset();
        STATE.with(|s| s.borrow_mut().viewer_gen = 5);
        finish_preview(4, Plan::Text, Ok(b"x".to_vec()));
        assert!(STATE.with(|s| s.borrow().viewer.is_none()));
    }
}

