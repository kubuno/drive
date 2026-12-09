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
mod net;
#[cfg(test)]
mod testing;

use std::cell::RefCell;

use kubuno_mobile_account::{platform_store, spawn, ApiClient, ApiError, ErrorClass, Session};
use kubuno_mobile_render::{post_ui, set_data, App, Scope, TapEvent};

use format::{date_text, size_text, sort_files, sort_folders, Kind, SortField};
use net::{Crumb, File, Folder};

/// The `browser.kbview` screen: the folder listing.
pub const BROWSER: &str = include_str!("views/browser.kbview");
/// The `account.kbview` screen.
pub const ACCOUNT: &str = include_str!("views/account.kbview");
/// The `browser_grid.kbview` screen.
pub const BROWSER_GRID: &str = include_str!("views/browser_grid.kbview");
/// The `device_accounts.kbview` screen.
pub const DEVICE_ACCOUNTS: &str = include_str!("views/device_accounts.kbview");
/// The `drawer.kbview` screen.
pub const DRAWER: &str = include_str!("views/drawer.kbview");
/// The `empty_folder.kbview` screen.
pub const EMPTY_FOLDER: &str = include_str!("views/empty_folder.kbview");
/// The `info_sheet.kbview` screen.
pub const INFO_SHEET: &str = include_str!("views/info_sheet.kbview");
/// The `move_sheet.kbview` screen.
pub const MOVE_SHEET: &str = include_str!("views/move_sheet.kbview");
/// The `newfolder_dialog.kbview` screen.
pub const NEWFOLDER_DIALOG: &str = include_str!("views/newfolder_dialog.kbview");
/// The `recent.kbview` screen.
pub const RECENT: &str = include_str!("views/recent.kbview");
/// The `rename_dialog.kbview` screen.
pub const RENAME_DIALOG: &str = include_str!("views/rename_dialog.kbview");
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
const IDX_SORT_SHEET: usize = 14;
/// Where the shared sign-in screens start in [`VIEWS`].
const SIGNIN_FIRST: usize = 18;

/// Every screen: the app's own, then the shared sign-in screens of the core.
pub const VIEWS: &[&str] = &[
    BROWSER,
    ACCOUNT,
    BROWSER_GRID,
    DEVICE_ACCOUNTS,
    DRAWER,
    EMPTY_FOLDER,
    INFO_SHEET,
    MOVE_SHEET,
    NEWFOLDER_DIALOG,
    RECENT,
    RENAME_DIALOG,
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
    Scope::new()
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
        .set("account_server", s.account_server.clone())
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
        "close_sheet" => set_screen(Screen::Browser),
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
        "open_account" => set_screen(Screen::Account),
        "close_account" => set_screen(Screen::Browser),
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
            s.screen = Screen::Browser;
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
}
