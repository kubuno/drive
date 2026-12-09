//! The list tabs beside the folder browser - search, recent files, starred files, the trash - and the public link of a
//! file. They share one state and one row shape: the rows are the folders then the files the server answered.

use kubuno_mobile_account::spawn;
use kubuno_mobile_render::{input_set_value, input_value, post_ui, Scope};

use crate::format::{date_text, size_text, Kind};
use crate::net::{self, File, Folder};
use crate::{api, begin_sign_in, flag, load_folder, publish, session_expired, set_screen, Screen, State, Target, STATE};

/// The search field of `search.kbview`.
const SEARCH_FIELD: &str = "search_query";

/// The state of the list tab on screen.
#[derive(Clone, Debug)]
pub struct ListState {
    pub folders: Vec<Folder>,
    pub files: Vec<File>,
    pub status: String,
    /// Bumped on every load, so a late answer for a superseded load (or another tab) is ignored.
    pub gen: u64,
    /// The text last searched for.
    pub query: String,
    /// The public link of the file being shared, and what the share dialog says.
    pub share_link: String,
    pub share_status: String,
}

impl ListState {
    pub const fn new() -> Self {
        ListState {
            folders: Vec::new(),
            files: Vec::new(),
            status: String::new(),
            gen: 0,
            query: String::new(),
            share_link: String::new(),
            share_status: String::new(),
        }
    }

    pub fn clear(&mut self) {
        let gen = self.gen.wrapping_add(1);
        *self = ListState { gen, ..ListState::new() };
    }
}

fn kind_flags(scope: Scope, kind: Option<Kind>) -> Scope {
    let is = |k: Kind| flag(kind == Some(k));
    scope
        .set("k_folder", flag(kind.is_none()))
        .set("k_image", is(Kind::Image))
        .set("k_video", is(Kind::Video))
        .set("k_audio", is(Kind::Audio))
        .set("k_pdf", is(Kind::Pdf))
        .set("k_sheet", is(Kind::Sheet))
        .set("k_archive", is(Kind::Archive))
        .set("k_text", is(Kind::Text))
        .set("k_other", is(Kind::Other))
}

/// The rows of the list: the folders, then the files, each with its meta line.
fn rows(l: &ListState, screen: Screen) -> Vec<Scope> {
    let folders = l.folders.iter().map(|f| {
        let date = date_text(&f.updated_at);
        kind_flags(Scope::new().set("name", f.name.clone()).set("meta", if date.is_empty() { "Dossier".to_string() } else { format!("Dossier · {date}") }).set("is_starred", flag(f.is_starred)), None)
    });
    let files = l.files.iter().map(|f| {
        let meta = match (&f.folder_path, screen) {
            (Some(p), Screen::Search) if !p.is_empty() => format!("{p} · {}", size_text(f.size_bytes)),
            _ => {
                let date = date_text(&f.updated_at);
                if date.is_empty() { size_text(f.size_bytes) } else { format!("Modifié {date} · {}", size_text(f.size_bytes)) }
            }
        };
        kind_flags(Scope::new().set("name", f.name.clone()).set("meta", meta).set("is_starred", flag(f.is_starred)), Some(Kind::of(&f.mime_type, &f.name)))
    });
    folders.chain(files).collect()
}

/// What the list screens and the share dialog bind to.
pub fn extend(base: Scope, s: &State) -> Scope {
    base.set("has_list_status", flag(!s.list.status.is_empty()))
        .set("list_status", s.list.status.clone())
        .set("list_has_rows", flag(!s.list.folders.is_empty() || !s.list.files.is_empty()))
        .list("list_rows", rows(&s.list, s.screen))
        .set("share_link", s.list.share_link.clone())
        .set("has_share_link", flag(!s.list.share_link.is_empty()))
        .set("share_status", s.list.share_status.clone())
        .set("has_share_status", flag(!s.list.share_status.is_empty()))
}

/// Switch to a list tab and load it.
pub fn show(screen: Screen) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.base = screen;
        s.screen = screen;
        s.list.clear();
    });
    if screen == Screen::Search {
        input_set_value(SEARCH_FIELD, "");
        STATE.with(|s| s.borrow_mut().list.status = "Saisissez un terme à rechercher.".into());
        publish();
        return;
    }
    load();
}

/// Back to the folder browser (the first tab).
pub fn show_files() {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.base = Screen::Browser;
        s.screen = Screen::Browser;
        s.list.clear();
    });
    load_folder();
}

/// (Re)load whichever list is the base screen.
pub fn load() {
    let Some(api) = api() else { return };
    let (screen, gen, query) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.list.gen = s.list.gen.wrapping_add(1);
        s.list.status = "Chargement…".into();
        (s.base, s.list.gen, s.list.query.clone())
    });
    publish();
    spawn(async move {
        let result: Result<(Vec<Folder>, Vec<File>), kubuno_mobile_account::ApiError> = match screen {
            Screen::Recent => net::recent(&api).await.map(|f| (Vec::new(), f)),
            Screen::Starred => net::starred_files(&api).await.map(|f| (Vec::new(), f)),
            Screen::Trash => net::trashed(&api).await,
            Screen::Search => net::search(&api, &query).await.map(|f| (Vec::new(), f)),
            _ => return,
        };
        post_ui(move || finish(gen, screen, result));
    });
}

fn finish(gen: u64, screen: Screen, result: Result<(Vec<Folder>, Vec<File>), kubuno_mobile_account::ApiError>) {
    if STATE.with(|s| s.borrow().list.gen) != gen {
        return;
    }
    match result {
        Ok((folders, files)) => STATE.with(|s| {
            let mut s = s.borrow_mut();
            // The trash holds trashed items; every other list hides them.
            let keep_trashed = screen == Screen::Trash;
            s.list.folders = folders.into_iter().filter(|f| f.is_trashed == keep_trashed).collect();
            s.list.files = files.into_iter().filter(|f| f.is_trashed == keep_trashed).collect();
            s.list.status = if s.list.folders.is_empty() && s.list.files.is_empty() {
                match screen {
                    Screen::Recent => "Aucun fichier récent.",
                    Screen::Starred => "Aucun favori pour le moment.",
                    Screen::Trash => "La corbeille est vide.",
                    _ => "Aucun résultat.",
                }
                .to_string()
            } else {
                String::new()
            };
        }),
        Err(e) if session_expired(&e) => return begin_sign_in(),
        Err(e) => {
            log::warn!("KUBUNO: list failed: {e}");
            STATE.with(|s| s.borrow_mut().list.status = "Impossible de charger la liste. Touchez pour réessayer.".into());
        }
    }
    publish();
}

/// Enter (or the search button) in the search field: search for what was typed.
pub fn search_submit() {
    let query = input_value(SEARCH_FIELD).unwrap_or_default().trim().to_string();
    if query.chars().count() < 2 {
        STATE.with(|s| s.borrow_mut().list.status = "Saisissez au moins deux caractères.".into());
        publish();
        return;
    }
    STATE.with(|s| s.borrow_mut().list.query = query);
    load();
}

/// The row `item` of the list: the folders come first.
fn row_at(s: &State, item: Option<usize>) -> Option<Target> {
    let i = item?;
    match s.list.folders.get(i) {
        Some(f) => Some(Target { id: f.id.clone(), name: f.name.clone(), is_folder: true, starred: f.is_starred, file: None }),
        None => {
            let f = s.list.files.get(i - s.list.folders.len())?;
            Some(Target { id: f.id.clone(), name: f.name.clone(), is_folder: false, starred: f.is_starred, file: Some(f.clone()) })
        }
    }
}

/// A tap on a row: a file opens in the viewer, a folder opens in the browser (the trash opens neither).
pub fn row_open(item: Option<usize>) {
    let Some(t) = STATE.with(|s| row_at(&s.borrow(), item)) else { return };
    if STATE.with(|s| s.borrow().base) == Screen::Trash {
        return;
    }
    match (&t.file, t.is_folder) {
        (Some(file), _) => crate::open_viewer(file.clone()),
        (None, true) => crate::open_folder_by_id(t.id, t.name),
        _ => {}
    }
}

/// The "more" button of a row: the action sheet of that item.
pub fn row_more(item: Option<usize>) {
    if let Some(t) = STATE.with(|s| row_at(&s.borrow(), item)) {
        STATE.with(|s| s.borrow_mut().target = Some(t));
        set_screen(Screen::ItemSheet);
    }
}

/// The trash's restore button.
pub fn row_restore(item: Option<usize>) {
    let Some(t) = STATE.with(|s| row_at(&s.borrow(), item)) else { return };
    crate::actions::run(move |api| async move { net::restore(&api, &t.id, t.is_folder).await });
}

/// The trash's delete button: ask first.
pub fn row_delete(item: Option<usize>) {
    let Some(t) = STATE.with(|s| row_at(&s.borrow(), item)) else { return };
    STATE.with(|s| s.borrow_mut().target = Some(t));
    crate::actions::ask_delete();
}

// ── Sharing ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// What the shell offers to put text on the clipboard.
pub type ClipboardHook = fn(&str) -> bool;

static CLIPBOARD: std::sync::Mutex<Option<ClipboardHook>> = std::sync::Mutex::new(None);

/// Install the OS-specific clipboard writer (the shell's, once it has one).
pub fn set_clipboard_hook(hook: ClipboardHook) {
    if let Ok(mut c) = CLIPBOARD.lock() {
        *c = Some(hook);
    }
}

/// "Partager par lien": create the link of the target file and show it.
pub fn start_share() {
    let Some(api) = api() else { return };
    let Some(t) = STATE.with(|s| s.borrow().target.clone()).filter(|t| !t.is_folder) else { return };
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.list.share_link.clear();
        s.list.share_status = "Création du lien…".into();
    });
    set_screen(Screen::Share);
    let gen = STATE.with(|s| s.borrow().list.gen);
    spawn(async move {
        let result = net::share_link(&api, &t.id).await;
        post_ui(move || finish_share(gen, result));
    });
}

fn finish_share(gen: u64, result: Result<String, kubuno_mobile_account::ApiError>) {
    if STATE.with(|s| s.borrow().list.gen) != gen || STATE.with(|s| s.borrow().screen) != Screen::Share {
        return;
    }
    match result {
        Ok(link) => STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.list.share_link = link;
            s.list.share_status = "Toute personne disposant de ce lien peut télécharger le fichier.".into();
        }),
        Err(e) if session_expired(&e) => return begin_sign_in(),
        Err(e) => {
            log::warn!("KUBUNO: share failed: {e}");
            let why = match e.status() {
                Some(403) => "Le partage par lien est désactivé sur ce serveur.",
                _ => "Impossible de créer le lien. Réessayez.",
            };
            STATE.with(|s| s.borrow_mut().list.share_status = why.into());
        }
    }
    publish();
}

/// Copy the link through the shell's clipboard hook.
pub fn copy_link() {
    let link = STATE.with(|s| s.borrow().list.share_link.clone());
    if link.is_empty() {
        return;
    }
    let hook = CLIPBOARD.lock().ok().and_then(|c| *c);
    let note = match hook {
        Some(h) if h(&link) => "Lien copié.",
        Some(_) => "Impossible de copier le lien.",
        None => "La copie n'est pas encore disponible : recopiez le lien ci-dessus.",
    };
    STATE.with(|s| s.borrow_mut().list.share_status = note.into());
    publish();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{on_event, testing, view_index, IDX_BROWSER, IDX_CONFIRM, IDX_RECENT, IDX_SEARCH, IDX_SHARE, IDX_STARRED, IDX_TRASH, IDX_VIEWER};
    use kubuno_mobile_render::TapEvent;

    fn tap(handler: &str, item: Option<usize>) -> TapEvent {
        TapEvent { name: None, handler: handler.into(), x: 0.0, y: 0.0, text: None, key: None, item }
    }

    fn mock() -> testing::Mock {
        testing::serve(|method, path, query| match (method, path) {
            ("GET", "/api/v1/me") => (200, r#"{"user":{"id":"u-test"}}"#.into()),
            ("GET", "/api/v1/drive/search") => {
                assert!(query.contains("q=plage"));
                (200, r#"{"results":[{"id":"s1","name":"Plage.jpg","mime_type":"image/jpeg","size_bytes":2048,"folder_path":"/Photos","snippet":"x"}],"total":1}"#.into())
            }
            ("GET", "/api/v1/drive/recent") => (200, r#"{"recent":[{"id":"r1","name":"Note.txt","mime_type":"text/plain","size_bytes":10,"updated_at":"2026-06-30T10:00:00Z"}]}"#.into()),
            ("GET", "/api/v1/drive/") if query.contains("starred=true") => (200, r#"{"files":[{"id":"st1","name":"Fav.pdf","mime_type":"application/pdf","size_bytes":99,"is_starred":true}]}"#.into()),
            ("GET", "/api/v1/drive/") if query.contains("trashed=true") => (200, r#"{"files":[{"id":"t1","name":"Vieux.txt","is_trashed":true}]}"#.into()),
            ("GET", "/api/v1/drive/folders") if query.contains("trashed=true") => (200, r#"{"folders":[{"id":"tf","name":"Ancien","is_trashed":true}]}"#.into()),
            ("GET", "/api/v1/drive/folders/d7") => (200, r#"{"folder":{"id":"d7","name":"Photos"},"ancestors":[{"id":"d1","name":"Docs"}]}"#.into()),
            ("GET", "/api/v1/drive/folders") => (200, r#"{"folders":[]}"#.into()),
            ("GET", "/api/v1/drive/") => (200, r#"{"files":[]}"#.into()),
            ("POST", "/api/v1/drive/shares") => (200, r#"{"share":{"id":"sh","token":"abc123"}}"#.into()),
            (_, _) => (200, r#"{"ok":true}"#.into()),
        })
    }

    fn begin(mock: &testing::Mock) {
        STATE.with(|s| *s.borrow_mut() = State::new());
        crate::signed_in(testing::test_session(&mock.base));
    }

    fn names() -> Vec<String> {
        STATE.with(|s| {
            let scope = crate::build_scope(&s.borrow());
            scope.items("list_rows").expect("rows").iter().map(|r| r.text("name").unwrap_or_default().to_string()).collect()
        })
    }

    #[test]
    fn search_asks_the_server_and_lists_the_hits_with_their_folder() {
        let _ui = testing::ui_lock();
        let mock = mock();
        begin(&mock);
        on_event(&tap("open_search", None));
        assert_eq!(view_index(), IDX_SEARCH);
        input_set_value(SEARCH_FIELD, "p");
        on_event(&tap("search_submit", None));
        assert_eq!(STATE.with(|s| s.borrow().list.status.clone()), "Saisissez au moins deux caractères.");
        input_set_value(SEARCH_FIELD, " plage ");
        on_event(&tap("search_submit", None));
        testing::wait_until(|| STATE.with(|s| !s.borrow().list.files.is_empty()));
        assert_eq!(names(), ["Plage.jpg"]);
        let scope = STATE.with(|s| crate::build_scope(&s.borrow()));
        assert_eq!(scope.items("list_rows").expect("rows")[0].text("meta"), Some("/Photos · 2,0 Ko"));
        // A hit opens in the viewer, and the viewer goes back to the search.
        on_event(&tap("row_open", Some(0)));
        assert_eq!(view_index(), IDX_VIEWER);
        on_event(&tap("close_viewer", None));
        assert_eq!(view_index(), IDX_SEARCH);
    }

    #[test]
    fn the_recent_and_starred_tabs_list_their_files() {
        let _ui = testing::ui_lock();
        let mock = mock();
        begin(&mock);
        on_event(&tap("show_recent", None));
        assert_eq!(view_index(), IDX_RECENT);
        testing::wait_until(|| names() == ["Note.txt"]);
        on_event(&tap("show_starred", None));
        assert_eq!(view_index(), IDX_STARRED);
        testing::wait_until(|| names() == ["Fav.pdf"]);
        on_event(&tap("show_files", None));
        assert_eq!(view_index(), IDX_BROWSER);
    }

    #[test]
    fn the_trash_restores_and_deletes_for_good_only_after_a_confirmation() {
        let _ui = testing::ui_lock();
        let mock = mock();
        begin(&mock);
        on_event(&tap("show_trash", None));
        assert_eq!(view_index(), IDX_TRASH);
        testing::wait_until(|| names() == ["Ancien", "Vieux.txt"]);
        // A tap on a trashed row opens nothing.
        on_event(&tap("row_open", Some(1)));
        assert_eq!(view_index(), IDX_TRASH);

        on_event(&tap("row_restore", Some(0)));
        testing::wait_until(|| mock.seen().iter().any(|r| r.method == "POST" && r.target == "/api/v1/drive/folders/tf/restore"));

        on_event(&tap("row_delete", Some(1)));
        assert_eq!(view_index(), IDX_CONFIRM);
        let scope = STATE.with(|s| crate::build_scope(&s.borrow()));
        assert_eq!(scope.text("ok_delete"), Some("1"));
        assert!(scope.text("confirm_message").is_some_and(|m| m.contains("Vieux.txt") && m.contains("irréversible")));
        assert!(!mock.seen().iter().any(|r| r.method == "DELETE"), "nothing is deleted before the confirmation");
        on_event(&tap("confirm_yes", None));
        testing::wait_until(|| mock.seen().iter().any(|r| r.method == "DELETE" && r.target == "/api/v1/drive/t1"));
        testing::wait_until(|| view_index() == IDX_TRASH);
    }

    #[test]
    fn a_file_is_shared_by_link_and_the_link_is_the_servers_public_address() {
        let _ui = testing::ui_lock();
        let mock = mock();
        begin(&mock);
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.gen = s.gen.wrapping_add(1);
            s.files = vec![File { id: "f1".into(), name: "a.txt".into(), ..File::default() }];
        });
        on_event(&tap("file_menu", Some(0)));
        on_event(&tap("sheet_share", None));
        assert_eq!(view_index(), IDX_SHARE);
        testing::wait_until(|| STATE.with(|s| !s.borrow().list.share_link.is_empty()));
        assert_eq!(STATE.with(|s| s.borrow().list.share_link.clone()), format!("{}/api/v1/drive/share/abc123", mock.base));
        let req = mock.seen().into_iter().find(|r| r.target == "/api/v1/drive/shares").expect("a share");
        assert_eq!(req.json()["file_id"], "f1");
        on_event(&tap("copy_link", None));
        assert!(STATE.with(|s| s.borrow().list.share_status.contains("pas encore disponible")));
        on_event(&tap("close_sheet", None));
        assert_eq!(view_index(), IDX_BROWSER);
    }

    #[test]
    fn a_folder_row_opens_the_browser_with_its_breadcrumb() {
        let _ui = testing::ui_lock();
        let mock = mock();
        begin(&mock);
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.base = Screen::Starred;
            s.screen = Screen::Starred;
            s.list.folders = vec![Folder { id: "d7".into(), name: "Photos".into(), ..Folder::default() }];
        });
        on_event(&tap("row_open", Some(0)));
        assert_eq!(view_index(), IDX_BROWSER);
        testing::wait_until(|| STATE.with(|s| s.borrow().path.len() == 2));
        assert_eq!(STATE.with(|s| s.borrow().path.iter().map(|c| c.name.clone()).collect::<Vec<_>>()), ["Docs", "Photos"]);
    }
}
