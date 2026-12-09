//! Acting on items: the action sheet, creating a folder, renaming, moving, starring and trashing. Every change is a
//! Drive call run off the UI thread; its answer reloads the open folder (the server is the source of truth).

use kubuno_mobile_account::{spawn, ApiClient, ApiError};
use kubuno_mobile_render::{input_blur, input_focus, input_set_value, input_value, post_ui, Scope};

use crate::format::clean_name;
use crate::net::{self, Crumb};
use crate::{api, begin_sign_in, flag, load_folder, open_viewer, publish, session_expired, set_screen, Dialog, Screen, State, Target, STATE};

/// The name field of the name dialog.
const DIALOG_FIELD: &str = "dialog_name";

/// What the sheets and dialogs bind to.
pub fn extend(base: Scope, s: &State) -> Scope {
    let t = s.target.as_ref();
    let name = t.map(|t| t.name.clone()).unwrap_or_default();
    let (title, rename, create) = match s.dialog {
        Dialog::Rename => ("Renommer", true, false),
        Dialog::NewFolder => ("Nouveau dossier", false, true),
    };
    let move_where = std::iter::once(crate::ROOT_TITLE).chain(s.mover.path.iter().map(|c| c.name.as_str())).collect::<Vec<_>>().join(" › ");
    base.set("sheet_title", name.clone())
        .set("is_file", flag(t.is_some_and(|t| !t.is_folder)))
        .set("star_label", if t.is_some_and(|t| t.starred) { "Retirer des favoris" } else { "Ajouter aux favoris" })
        .set("dialog_title", title)
        .set("ok_rename", flag(rename))
        .set("ok_create", flag(create))
        .set("has_dialog_error", flag(!s.dialog_error.is_empty()))
        .set("dialog_error", s.dialog_error.clone())
        .set("confirm_title", if s.confirm_delete { "Supprimer définitivement ?" } else { "Mettre à la corbeille ?" })
        .set(
            "confirm_message",
            if s.confirm_delete {
                format!("« {name} » sera supprimé pour toujours. Cette action est irréversible.")
            } else {
                format!("« {name} » sera placé dans la corbeille. Vous pourrez le restaurer.")
            },
        )
        .set("ok_trash", flag(!s.confirm_delete))
        .set("ok_delete", flag(s.confirm_delete))
        .set("move_title", format!("Déplacer « {name} »"))
        .set("move_where", move_where)
        .set("has_move_parent", flag(!s.mover.path.is_empty()))
        .set("has_move_status", flag(!s.mover.status.is_empty()))
        .set("move_status", s.mover.status.clone())
        .set("move_can_here", flag(s.mover.status != "Chargement…"))
        .list("move_folders", s.mover.folders.iter().map(|f| Scope::new().set("name", f.name.clone())).collect())
}

/// Close whichever sheet or dialog is open and go back to the listing.
pub fn close_sheet() {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.dialog_error.clear();
        s.mover.gen = s.mover.gen.wrapping_add(1);
        s.confirm_delete = false;
        s.screen = s.base;
    });
    input_blur();
    publish();
}

/// The "more" button of a row: open the action sheet of that folder or file.
pub fn open_sheet(item: Option<usize>, is_folder: bool) {
    let found = STATE.with(|s| {
        let s = s.borrow();
        let i = item?;
        if is_folder {
            s.folders.get(i).map(|f| Target { id: f.id.clone(), name: f.name.clone(), is_folder: true, starred: f.is_starred, file: None })
        } else {
            s.files.get(i).map(|f| Target { id: f.id.clone(), name: f.name.clone(), is_folder: false, starred: f.is_starred, file: Some(f.clone()) })
        }
    });
    if let Some(t) = found {
        STATE.with(|s| s.borrow_mut().target = Some(t));
        set_screen(Screen::ItemSheet);
    }
}

/// "Ouvrir et informations": the viewer of the target file.
pub fn sheet_info() {
    let file = STATE.with(|s| {
        let s = s.borrow();
        s.target.as_ref().filter(|t| !t.is_folder)?.file.clone()
    });
    if let Some(file) = file {
        open_viewer(file);
    }
}

pub fn start_rename() {
    let Some(name) = STATE.with(|s| s.borrow().target.as_ref().map(|t| t.name.clone())) else { return };
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.dialog = Dialog::Rename;
        s.dialog_error.clear();
    });
    input_set_value(DIALOG_FIELD, &name);
    set_screen(Screen::NameDialog);
    input_focus(DIALOG_FIELD);
}

pub fn start_new_folder() {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.dialog = Dialog::NewFolder;
        s.dialog_error.clear();
    });
    input_set_value(DIALOG_FIELD, "");
    set_screen(Screen::NameDialog);
    input_focus(DIALOG_FIELD);
}

/// Run a change (outside a dialog) off the UI thread: [`run_change`].
pub fn run<F, Fut>(change: F)
where
    F: FnOnce(ApiClient) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Result<(), ApiError>> + Send + 'static,
{
    run_change(false, change);
}

/// Ask before deleting the target for good (the trash).
pub fn ask_delete() {
    STATE.with(|s| s.borrow_mut().confirm_delete = true);
    set_screen(Screen::Confirm);
}

/// Run a change off the UI thread. A rejected change in a dialog says why in the dialog; elsewhere the listing's status
/// line does. An expired session goes back to sign-in.
pub fn run_change<F, Fut>(in_dialog: bool, change: F)
where
    F: FnOnce(ApiClient) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Result<(), ApiError>> + Send + 'static,
{
    let Some(api) = api() else { return };
    spawn(async move {
        let result = change(api).await;
        post_ui(move || finish_change(result, in_dialog));
    });
}

fn finish_change(result: Result<(), ApiError>, in_dialog: bool) {
    match result {
        Ok(()) => {
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.screen = s.base;
                s.dialog_error.clear();
            });
            input_blur();
            reload_base();
        }
        Err(e) if session_expired(&e) => begin_sign_in(),
        Err(e) => {
            log::warn!("KUBUNO: change failed: {e}");
            let why = match e.status() {
                Some(409) => "Un élément porte déjà ce nom.".to_string(),
                Some(403) => "Vous n'avez pas le droit de faire cela.".to_string(),
                _ => "L'action a échoué. Réessayez.".to_string(),
            };
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                if in_dialog {
                    s.dialog_error = why;
                } else {
                    s.screen = s.base;
                    s.status = why;
                }
            });
            publish();
        }
    }
}

/// Confirm the name dialog: rename the target or create the folder.
pub fn dialog_ok() {
    let typed = input_value(DIALOG_FIELD).unwrap_or_default();
    let name = match clean_name(&typed) {
        Ok(n) => n,
        Err(why) => {
            STATE.with(|s| s.borrow_mut().dialog_error = why.to_string());
            publish();
            return;
        }
    };
    let (dialog, target, parent) = STATE.with(|s| {
        let s = s.borrow();
        (s.dialog, s.target.clone(), s.folder_id())
    });
    match (dialog, target) {
        (Dialog::Rename, Some(t)) => run_change(true, move |api| async move { net::rename(&api, &t.id, t.is_folder, &name).await }),
        (Dialog::NewFolder, _) => run_change(true, move |api| async move { net::create_folder(&api, &name, parent.as_deref()).await.map(|_| ()) }),
        _ => {}
    }
}

/// Toggle the star of the target.
pub fn toggle_star() {
    let Some(t) = STATE.with(|s| s.borrow().target.clone()) else { return };
    run_change(false, move |api| async move { net::toggle_star(&api, &t.id, t.is_folder).await });
}

/// The confirmation was accepted: put the target in the trash.
pub fn confirm_trash() {
    let Some(t) = STATE.with(|s| s.borrow().target.clone()) else { return };
    if STATE.with(|s| s.borrow().confirm_delete) {
        run_change(false, move |api| async move { net::delete_forever(&api, &t.id, t.is_folder).await });
    } else {
        run_change(false, move |api| async move { net::trash(&api, &t.id, t.is_folder).await });
    }
}

/// Reload what the base screen shows (the folder, or the list tab).
fn reload_base() {
    if STATE.with(|s| s.borrow().base) == Screen::Browser {
        load_folder();
    } else {
        crate::lists::load();
    }
}

// ── Moving ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Open the destination picker at the drive root.
pub fn start_move() {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.mover.path.clear();
        s.mover.folders.clear();
    });
    set_screen(Screen::MoveSheet);
    load_level();
}

/// Load the folders of the picker's current level.
fn load_level() {
    let Some(api) = api() else { return };
    let (parent, gen) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.mover.gen = s.mover.gen.wrapping_add(1);
        s.mover.status = "Chargement…".into();
        (s.mover.path.last().map(|c| c.id.clone()), s.mover.gen)
    });
    publish();
    spawn(async move {
        let result = net::list_folders(&api, parent.as_deref()).await;
        post_ui(move || finish_level(gen, result));
    });
}

fn finish_level(gen: u64, result: Result<Vec<net::Folder>, ApiError>) {
    if STATE.with(|s| s.borrow().mover.gen) != gen {
        return;
    }
    match result {
        Ok(folders) => STATE.with(|s| {
            let mut s = s.borrow_mut();
            // A folder cannot go into itself, and the trash is not a destination.
            let me = s.target.as_ref().filter(|t| t.is_folder).map(|t| t.id.clone());
            s.mover.folders = folders.into_iter().filter(|f| !f.is_trashed && Some(&f.id) != me.as_ref()).collect();
            s.mover.status = if s.mover.folders.is_empty() { "Aucun sous-dossier ici.".into() } else { String::new() };
        }),
        Err(e) if session_expired(&e) => return begin_sign_in(),
        Err(e) => {
            log::warn!("KUBUNO: move picker failed: {e}");
            STATE.with(|s| s.borrow_mut().mover.status = "Impossible de charger les dossiers.".into());
        }
    }
    publish();
}

pub fn move_open(item: Option<usize>) {
    let moved = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let f = item.and_then(|i| s.mover.folders.get(i))?.clone();
        s.mover.path.push(Crumb { id: f.id, name: f.name });
        s.mover.folders.clear();
        Some(())
    });
    if moved.is_some() {
        load_level();
    }
}

pub fn move_up() {
    let moved = STATE.with(|s| s.borrow_mut().mover.path.pop().is_some());
    if moved {
        STATE.with(|s| s.borrow_mut().mover.folders.clear());
        load_level();
    }
}

/// Move the target into the level the picker shows.
pub fn move_here() {
    let Some((t, dest)) = STATE.with(|s| {
        let s = s.borrow();
        Some((s.target.clone()?, s.mover.path.last().map(|c| c.id.clone())))
    }) else {
        return;
    };
    run_change(false, move |api| async move { net::move_item(&api, &t.id, t.is_folder, dest.as_deref()).await });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::{File, Folder};
    use crate::{on_event, testing, view_index, IDX_CONFIRM, IDX_ITEM_SHEET, IDX_MOVE_SHEET, IDX_NAME_DIALOG};
    use kubuno_mobile_render::TapEvent;

    fn tap(handler: &str, item: Option<usize>) -> TapEvent {
        TapEvent { name: None, handler: handler.into(), x: 0.0, y: 0.0, text: None, key: None, item }
    }

    /// A signed-in state on the root of a mock server holding one folder `d1` and one file `f1`.
    fn signed_in_on(mock: &testing::Mock) {
        crate::STATE.with(|s| *s.borrow_mut() = State::new());
        crate::signed_in(testing::test_session(&mock.base));
        crate::STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.gen = s.gen.wrapping_add(1);
            s.folders = vec![Folder { id: "d1".into(), name: "Docs".into(), ..Folder::default() }];
            s.files = vec![File { id: "f1".into(), name: "a.txt".into(), mime_type: "text/plain".into(), ..File::default() }];
        });
    }

    fn mock_ok() -> testing::Mock {
        testing::serve(|method, path, query| match (method, path) {
            ("GET", "/api/v1/me") => (200, r#"{"user":{"id":"u-test"}}"#.into()),
            ("GET", "/api/v1/drive/folders") if query.contains("parent_id=d1") => (200, r#"{"folders":[{"id":"d2","name":"Sous"}]}"#.into()),
            ("GET", "/api/v1/drive/folders") => (200, r#"{"folders":[{"id":"d1","name":"Docs"},{"id":"d9","name":"Moi"}]}"#.into()),
            ("GET", "/api/v1/drive/") => (200, r#"{"files":[]}"#.into()),
            ("PATCH", p) if p.ends_with("/rename") && p.contains("f1") => (409, r#"{"error":"CONFLICT"}"#.into()),
            (_, _) => (200, r#"{"ok":true,"folder":{"id":"n1","name":"Neuf"}}"#.into()),
        })
    }

    #[test]
    fn the_more_button_opens_the_sheet_of_that_row() {
        let _ui = testing::ui_lock();
        let mock = mock_ok();
        signed_in_on(&mock);
        on_event(&tap("file_menu", Some(0)));
        assert_eq!(view_index(), IDX_ITEM_SHEET);
        let scope = STATE.with(|s| crate::build_scope(&s.borrow()));
        assert_eq!(scope.text("sheet_title"), Some("a.txt"));
        assert_eq!(scope.text("is_file"), Some("1"));
        assert_eq!(scope.text("star_label"), Some("Ajouter aux favoris"));
        on_event(&tap("close_sheet", None));
        on_event(&tap("folder_menu", Some(0)));
        assert_eq!(STATE.with(|s| crate::build_scope(&s.borrow()).text("is_file").map(str::to_string)), Some(String::new()));
    }

    #[test]
    fn renaming_sends_the_cleaned_name_and_a_clash_stays_in_the_dialog() {
        let _ui = testing::ui_lock();
        let mock = mock_ok();
        signed_in_on(&mock);
        on_event(&tap("folder_menu", Some(0)));
        on_event(&tap("sheet_rename", None));
        assert_eq!(view_index(), IDX_NAME_DIALOG);
        assert_eq!(input_value(DIALOG_FIELD).as_deref(), Some("Docs"));
        input_set_value(DIALOG_FIELD, "  ");
        on_event(&tap("dialog_ok", None));
        assert_eq!(STATE.with(|s| s.borrow().dialog_error.clone()), "Saisissez un nom.");
        input_set_value(DIALOG_FIELD, " Archives ");
        on_event(&tap("dialog_ok", None));
        testing::wait_until(|| mock.seen().iter().any(|r| r.method == "PATCH"));
        let req = mock.seen().into_iter().find(|r| r.method == "PATCH").expect("a rename");
        assert_eq!(req.target, "/api/v1/drive/folders/d1/rename");
        assert_eq!(req.json()["name"], "Archives");
        assert!(req.idempotency_key.is_some());
        testing::wait_until(|| view_index() == crate::IDX_BROWSER);

        // A file whose rename clashes keeps the dialog open and says so.
        on_event(&tap("file_menu", Some(0)));
        on_event(&tap("sheet_rename", None));
        input_set_value(DIALOG_FIELD, "b.txt");
        on_event(&tap("dialog_ok", None));
        testing::wait_until(|| STATE.with(|s| !s.borrow().dialog_error.is_empty()));
        assert_eq!(view_index(), IDX_NAME_DIALOG);
        assert_eq!(STATE.with(|s| s.borrow().dialog_error.clone()), "Un élément porte déjà ce nom.");
    }

    #[test]
    fn a_new_folder_is_created_under_the_open_folder() {
        let _ui = testing::ui_lock();
        let mock = mock_ok();
        signed_in_on(&mock);
        STATE.with(|s| s.borrow_mut().path = vec![Crumb { id: "d1".into(), name: "Docs".into() }]);
        on_event(&tap("new_folder", None));
        input_set_value(DIALOG_FIELD, "Neuf");
        on_event(&tap("dialog_ok", None));
        testing::wait_until(|| mock.seen().iter().any(|r| r.method == "POST" && r.target == "/api/v1/drive/folders"));
        let req = mock.seen().into_iter().find(|r| r.method == "POST").expect("a create");
        assert_eq!(req.json()["name"], "Neuf");
        assert_eq!(req.json()["parent_id"], "d1");
        testing::wait_until(|| view_index() == crate::IDX_BROWSER);
    }

    #[test]
    fn trashing_asks_first() {
        let _ui = testing::ui_lock();
        let mock = mock_ok();
        signed_in_on(&mock);
        on_event(&tap("file_menu", Some(0)));
        on_event(&tap("sheet_trash", None));
        assert_eq!(view_index(), IDX_CONFIRM);
        assert!(!mock.seen().iter().any(|r| r.target.ends_with("/trash")), "nothing is sent before the confirmation");
        let scope = STATE.with(|s| crate::build_scope(&s.borrow()));
        assert!(scope.text("confirm_message").is_some_and(|m| m.contains("a.txt")));
        on_event(&tap("close_sheet", None));
        assert!(!mock.seen().iter().any(|r| r.target.ends_with("/trash")), "cancelling sends nothing");

        on_event(&tap("file_menu", Some(0)));
        on_event(&tap("sheet_trash", None));
        on_event(&tap("confirm_yes", None));
        testing::wait_until(|| mock.seen().iter().any(|r| r.target == "/api/v1/drive/f1/trash"));
        testing::wait_until(|| view_index() == crate::IDX_BROWSER);
    }

    #[test]
    fn starring_toggles_through_the_server() {
        let _ui = testing::ui_lock();
        let mock = mock_ok();
        signed_in_on(&mock);
        on_event(&tap("folder_menu", Some(0)));
        on_event(&tap("sheet_star", None));
        testing::wait_until(|| mock.seen().iter().any(|r| r.method == "POST" && r.target == "/api/v1/drive/folders/d1/star"));
    }

    #[test]
    fn moving_walks_the_folders_and_hides_the_item_itself() {
        let _ui = testing::ui_lock();
        let mock = mock_ok();
        signed_in_on(&mock);
        // The root holds Docs (d1) and Moi (d9); the target is the folder d9, which cannot go into itself.
        STATE.with(|s| s.borrow_mut().folders = vec![Folder { id: "d9".into(), name: "Moi".into(), ..Folder::default() }]);
        on_event(&tap("folder_menu", Some(0)));
        on_event(&tap("sheet_move", None));
        assert_eq!(view_index(), IDX_MOVE_SHEET);
        testing::wait_until(|| STATE.with(|s| !s.borrow().mover.folders.is_empty()));
        assert_eq!(STATE.with(|s| s.borrow().mover.folders.iter().map(|f| f.name.clone()).collect::<Vec<_>>()), ["Docs"]);

        on_event(&tap("move_open", Some(0)));
        testing::wait_until(|| STATE.with(|s| s.borrow().mover.folders.first().is_some_and(|f| f.name == "Sous")));
        assert_eq!(STATE.with(|s| crate::build_scope(&s.borrow()).text("move_where").map(str::to_string)), Some("Mon Drive › Docs".to_string()));
        on_event(&tap("move_here", None));
        testing::wait_until(|| mock.seen().iter().any(|r| r.target == "/api/v1/drive/folders/d9/move"));
        let req = mock.seen().into_iter().find(|r| r.target.ends_with("/move")).expect("a move");
        assert_eq!(req.json()["parent_id"], "d1");
    }
}
