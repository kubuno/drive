//! The uploads of this session: queueing the files the shell picked, sending them off the UI thread, showing their
//! progress and retrying a failed one.

use kubuno_mobile_account::spawn;
use kubuno_mobile_render::{post_ui, Scope};

use crate::format::size_text;
use crate::upload::{self, PickedFile, UploadError};
use crate::{api, begin_sign_in, flag, load_folder, publish, session_expired, set_screen, Screen, State, STATE};

/// Where a transfer stands.
#[derive(Clone, Debug, PartialEq)]
pub enum TState {
    Running,
    Done,
    Failed(String),
}

/// One upload.
#[derive(Clone, Debug)]
pub struct Transfer {
    pub id: u64,
    pub file: PickedFile,
    /// The folder it goes to (`None` = the root).
    pub folder: Option<String>,
    pub sent: u64,
    pub state: TState,
}

/// What the transfers screen binds to.
pub fn extend(base: Scope, s: &State) -> Scope {
    let status = if !s.transfers_note.is_empty() {
        s.transfers_note.clone()
    } else if s.transfers.is_empty() {
        "Aucun transfert pour le moment.".to_string()
    } else {
        String::new()
    };
    let rows = s
        .transfers
        .iter()
        .map(|t| {
            let (line, running, done, failed) = match &t.state {
                TState::Running => (format!("Envoi · {} / {}", size_text(t.sent as i64), size_text(t.file.size as i64)), true, false, false),
                TState::Done => ("Terminé".to_string(), false, true, false),
                TState::Failed(why) => (format!("{why} Touchez pour réessayer."), false, false, true),
            };
            Scope::new()
                .set("name", t.file.name.clone())
                .set("line", line)
                .set("is_running", flag(running))
                .set("is_done", flag(done))
                .set("is_failed", flag(failed))
        })
        .collect();
    base.set("has_transfers_status", flag(!status.is_empty())).set("transfers_status", status).list("transfers", rows)
}

/// Queue the files the shell picked for upload into the folder on screen (callable from any thread: the shell's
/// picker callback). Shows the transfers screen.
pub fn upload_files(files: Vec<PickedFile>) {
    post_ui(move || enqueue(files));
}

fn enqueue(files: Vec<PickedFile>) {
    if files.is_empty() || api().is_none() {
        return;
    }
    let ids: Vec<u64> = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let folder = s.folder_id();
        s.transfers_note.clear();
        files
            .into_iter()
            .map(|file| {
                s.next_transfer += 1;
                let id = s.next_transfer;
                s.transfers.push(Transfer { id, file, folder: folder.clone(), sent: 0, state: TState::Running });
                id
            })
            .collect()
    });
    set_screen(Screen::Transfers);
    for id in ids {
        start(id);
    }
}

/// Run (or re-run) the upload of transfer `id`.
fn start(id: u64) {
    let Some(api) = api() else { return };
    let Some(t) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let t = s.transfers.iter_mut().find(|t| t.id == id)?;
        t.state = TState::Running;
        t.sent = 0;
        Some(t.clone())
    }) else {
        return;
    };
    publish();
    spawn(async move {
        let progress = move |sent: u64| post_ui(move || on_progress(id, sent));
        let result = upload::send(&api, t.folder.as_deref(), &t.file, &progress).await;
        post_ui(move || finish(id, result));
    });
}

fn on_progress(id: u64, sent: u64) {
    STATE.with(|s| {
        if let Some(t) = s.borrow_mut().transfers.iter_mut().find(|t| t.id == id) {
            t.sent = sent;
        }
    });
    publish();
}

fn finish(id: u64, result: Result<(), UploadError>) {
    let state = match result {
        Ok(()) => TState::Done,
        Err(UploadError::Api(e)) if session_expired(&e) => return begin_sign_in(),
        Err(UploadError::Api(e)) => {
            log::warn!("KUBUNO: upload failed: {e}");
            TState::Failed(match e.status() {
                Some(413) => "Fichier trop volumineux.".to_string(),
                Some(507) => "Espace insuffisant.".to_string(),
                Some(422) => "Fichier refusé par le serveur.".to_string(),
                _ => "Envoi interrompu.".to_string(),
            })
        }
        Err(UploadError::Read(why)) => {
            log::warn!("KUBUNO: cannot read the picked file: {why}");
            TState::Failed("Lecture du fichier impossible.".to_string())
        }
    };
    let reload = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let current = s.folder_id();
        match s.transfers.iter_mut().find(|t| t.id == id) {
            Some(t) => {
                t.state = state.clone();
                state == TState::Done && t.folder == current
            }
            None => false,
        }
    });
    publish();
    if reload {
        load_folder();
    }
}

/// A tap on a failed transfer: send it again.
pub fn retry(item: Option<usize>) {
    let id = STATE.with(|s| {
        let s = s.borrow();
        let t = item.and_then(|i| s.transfers.get(i))?;
        matches!(t.state, TState::Failed(_)).then_some(t.id)
    });
    if let Some(id) = id {
        start(id);
    }
}

/// Forget the finished transfers.
pub fn clear_done() {
    STATE.with(|s| s.borrow_mut().transfers.retain(|t| t.state != TState::Done));
    publish();
}

/// "Envoyer un fichier": the shell's picker, or a note saying there is none yet.
pub fn start_upload() {
    if !upload::open_picker() {
        STATE.with(|s| {
            s.borrow_mut().transfers_note = "Le sélecteur de fichiers de l'appareil n'est pas encore disponible dans cette version.".into();
        });
    }
    set_screen(Screen::Transfers);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{on_event, testing, view_index, IDX_BROWSER, IDX_TRANSFERS};
    use kubuno_mobile_render::TapEvent;
    use std::sync::Arc;

    fn tap(handler: &str, item: Option<usize>) -> TapEvent {
        TapEvent { name: None, handler: handler.into(), x: 0.0, y: 0.0, text: None, key: None, item }
    }

    fn picked(name: &str, size: u64) -> PickedFile {
        PickedFile {
            name: name.into(),
            mime: "text/plain".into(),
            size,
            read: Arc::new(move |offset, len| {
                let end = (offset as usize + len).min(size as usize);
                Ok(vec![b'x'; end - offset as usize])
            }),
        }
    }

    fn begin(mock: &testing::Mock) {
        STATE.with(|s| *s.borrow_mut() = State::new());
        crate::signed_in(testing::test_session(&mock.base));
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.gen = s.gen.wrapping_add(1);
            s.path = vec![crate::Crumb { id: "d1".into(), name: "Docs".into() }];
        });
    }

    #[test]
    fn a_small_file_goes_in_one_multipart_request_to_the_open_folder() {
        let _ui = testing::ui_lock();
        let mock = testing::serve(|_, path, _| match path {
            "/api/v1/me" => (200, r#"{"user":{"id":"u-test"}}"#.into()),
            "/api/v1/drive/folders" => (200, r#"{"folders":[]}"#.into()),
            "/api/v1/drive/" => (200, r#"{"files":[]}"#.into()),
            _ => (200, r#"{"file":{"id":"n","name":"a.txt"}}"#.into()),
        });
        begin(&mock);
        upload_files(vec![picked("a.txt", 5)]);
        testing::wait_until(|| STATE.with(|s| s.borrow().transfers.first().is_some_and(|t| t.state == TState::Done)));
        assert_eq!(view_index(), IDX_TRANSFERS);
        let req = mock.seen().into_iter().find(|r| r.target == "/api/v1/drive/upload").expect("an upload");
        assert!(req.body.contains("name=\"folder_id\"\r\n\r\nd1") && req.body.contains("filename=\"a.txt\""));
        assert!(req.idempotency_key.is_some());
        let scope = STATE.with(|s| crate::build_scope(&s.borrow()));
        assert_eq!(scope.items("transfers").expect("rows")[0].text("line"), Some("Terminé"));
        on_event(&tap("clear_done", None));
        assert!(STATE.with(|s| s.borrow().transfers.is_empty()));
        on_event(&tap("close_transfers", None));
        assert_eq!(view_index(), IDX_BROWSER);
    }

    #[test]
    fn a_large_file_uses_the_chunked_session() {
        let _ui = testing::ui_lock();
        let size = upload::SIMPLE_MAX + 10;
        let mock = testing::serve(|method, path, _| match (method, path) {
            ("GET", "/api/v1/me") => (200, r#"{"user":{"id":"u-test"}}"#.into()),
            ("GET", "/api/v1/drive/folders") => (200, r#"{"folders":[]}"#.into()),
            ("GET", "/api/v1/drive/") => (200, r#"{"files":[]}"#.into()),
            ("POST", "/api/v1/drive/uploads") => (200, format!(r#"{{"upload":{{"id":"s1","chunk_size":{}}}}}"#, upload::SIMPLE_MAX)),
            _ => (200, r#"{"upload":{"id":"s1","chunk_size":1},"file":{"id":"n","name":"big"}}"#.into()),
        });
        begin(&mock);
        upload_files(vec![picked("big.bin", size)]);
        testing::wait_until(|| STATE.with(|s| s.borrow().transfers.first().is_some_and(|t| t.state == TState::Done)));
        let targets: Vec<String> = mock.seen().into_iter().filter(|r| r.method == "POST").map(|r| r.target).collect();
        assert_eq!(targets, ["/api/v1/drive/uploads", "/api/v1/drive/uploads/s1/chunks/0", "/api/v1/drive/uploads/s1/chunks/1", "/api/v1/drive/uploads/s1/complete"]);
        let init = mock.seen().into_iter().find(|r| r.target == "/api/v1/drive/uploads").expect("init");
        assert_eq!(init.json()["total_size"], size);
        assert_eq!(init.json()["folder_id"], "d1");
    }

    #[test]
    fn a_failed_upload_can_be_retried_and_an_unreadable_file_says_so() {
        let _ui = testing::ui_lock();
        let mock = testing::serve(|_, path, _| match path {
            "/api/v1/me" => (200, r#"{"user":{"id":"u-test"}}"#.into()),
            "/api/v1/drive/folders" => (200, r#"{"folders":[]}"#.into()),
            "/api/v1/drive/" => (200, r#"{"files":[]}"#.into()),
            _ => (507, r#"{"error":"QUOTA"}"#.into()),
        });
        begin(&mock);
        upload_files(vec![picked("a.txt", 5)]);
        testing::wait_until(|| STATE.with(|s| matches!(s.borrow().transfers.first().map(|t| t.state.clone()), Some(TState::Failed(_)))));
        let scope = STATE.with(|s| crate::build_scope(&s.borrow()));
        assert!(scope.items("transfers").expect("rows")[0].text("line").is_some_and(|l| l.starts_with("Espace insuffisant.")));
        on_event(&tap("retry_transfer", Some(0)));
        assert_eq!(STATE.with(|s| s.borrow().transfers[0].state.clone()), TState::Running);
        testing::wait_until(|| STATE.with(|s| matches!(s.borrow().transfers[0].state, TState::Failed(_))));

        let broken = PickedFile { name: "x".into(), mime: String::new(), size: 3, read: Arc::new(|_, _| Err("permission refusée".into())) };
        upload_files(vec![broken]);
        testing::wait_until(|| STATE.with(|s| s.borrow().transfers.get(1).is_some_and(|t| matches!(&t.state, TState::Failed(m) if m.contains("Lecture")))));
    }

    #[test]
    fn without_a_picker_the_screen_says_so() {
        STATE.with(|s| *s.borrow_mut() = State::new());
        STATE.with(|s| s.borrow_mut().screen = Screen::Browser);
        on_event(&tap("start_upload", None));
        assert_eq!(view_index(), IDX_TRANSFERS);
        assert!(STATE.with(|s| s.borrow().transfers_note.contains("pas encore disponible")));
    }
}
