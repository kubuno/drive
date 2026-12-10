//! Demo mode (`KUBUNO_DEMO_MODE=1`, set by the core on a public demo instance).
//!
//! In the demo nothing may reach a third party and no URL chosen by a tester may
//! be fetched by the server:
//!
//! * import from a URL, remote storage connections (WebDAV, SFTP, FTP, SMB, NFS,
//!   cloud drives) and the SMB share listing are refused ([`is_blocked`],
//!   enforced by [`demo_guard`] on every request);
//! * semantic-search embeddings (text posted to an external endpoint) are off;
//! * every user finds a small folder of fictional sample files on first access
//!   ([`ensure_demo_content`], idempotent).

use axum::{
    body::Body,
    extract::{Extension, Request, State},
    http::{Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use bytes::Bytes;
use serde_json::json;
use uuid::Uuid;

use crate::{
    errors::Result,
    middleware::FilesUser,
    models::CreateFolderDto,
    services::{files, folders},
    state::AppState,
};

/// Message shown by every refusal.
pub const DEMO_DISABLED_MESSAGE: &str = "Disabled in the demo";

/// Name of the sample folder created for every user.
pub const DEMO_FOLDER: &str = "Demo files";

/// `true` when the demo forbids `method path`. `path` is as the module routes
/// it (`/remotes/...`); a leading `/api/v1/drive` or `/drive` is tolerated.
pub fn is_blocked(method: &Method, path: &str) -> bool {
    let p = path
        .strip_prefix("/api/v1/drive")
        .or_else(|| path.strip_prefix("/drive").filter(|r| r.starts_with('/')))
        .unwrap_or(path);
    let under = |prefix: &str| {
        p == prefix || p.strip_prefix(prefix).is_some_and(|r| r.starts_with('/'))
    };
    // The server would download from an address a tester typed.
    if under("/import-url") {
        return true;
    }
    // Reaches a third-party server (the SMB share listing does too).
    if under("/smb") {
        return true;
    }
    // Remote storages: only reading the (empty) list and forgetting a leftover
    // connection stay possible.
    if under("/remotes") {
        return !(*method == Method::GET && p == "/remotes" || *method == Method::DELETE);
    }
    false
}

/// Layer refusing the requests of [`is_blocked`] with a 403. A no-op unless the
/// demo mode is on.
pub async fn demo_guard(State(state): State<AppState>, req: Request<Body>, next: Next) -> Response {
    if state.settings.demo_mode && is_blocked(req.method(), req.uri().path()) {
        tracing::info!(method = %req.method(), path = %req.uri().path(), "Demo mode: request refused");
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": "DEMO_DISABLED",
                "message": DEMO_DISABLED_MESSAGE,
                "demo": true,
            })),
        )
            .into_response();
    }
    next.run(req).await
}

/// Inner layer (after authentication): prepares the sample files of the caller.
pub async fn demo_seed(
    State(state): State<AppState>,
    Extension(user): Extension<FilesUser>,
    req: Request<Body>,
    next: Next,
) -> Response {
    if state.settings.demo_mode {
        if let Err(e) = ensure_demo_content(&state, user.id).await {
            tracing::error!(error = %e, user_id = %user.id, "Demo sample files could not be prepared");
        }
    }
    next.run(req).await
}

/// Public `GET /demo` answer, read by the web UI to hide the external controls.
pub async fn info(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(json!({ "module": "drive", "demo": state.settings.demo_mode }))
}

/// Sample files: (name, mime type, content). Tiny, generated, fictional.
fn sample_files() -> Vec<(&'static str, &'static str, Vec<u8>)> {
    let readme = "Welcome to the Kubuno demo drive.\n\n\
        Everything in this folder is fictional sample content. Feel free to rename,\n\
        move, share (with other demo users) or delete it. Remote storages and\n\
        importing from a URL are disabled in the demo.\n";
    let budget = "Item,Quantity,Unit price (EUR)\n\
        Laptop stand,4,29.90\nUSB-C cable,10,7.50\nDesk lamp,2,34.00\nNotebook,25,3.20\n";
    let notes = "# Meeting notes - example.org project kickoff\n\n\
        - Attendees: Alex Martin (alex@example.org), Sam Rivera (sam@example.com)\n\
        - Goal: ship the first prototype by the end of the quarter\n\
        - Next step: share the budget sheet with the team\n";
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"320\" height=\"200\" viewBox=\"0 0 320 200\">\
        <rect width=\"320\" height=\"200\" fill=\"#e8f0fe\"/>\
        <circle cx=\"90\" cy=\"100\" r=\"50\" fill=\"#4f8ef7\"/>\
        <rect x=\"170\" y=\"60\" width=\"90\" height=\"80\" rx=\"10\" fill=\"#f7b24f\"/>\
        <text x=\"160\" y=\"182\" font-size=\"16\" text-anchor=\"middle\" fill=\"#333\">Kubuno demo picture</text></svg>";
    vec![
        ("README.txt", "text/plain", readme.as_bytes().to_vec()),
        ("budget.csv", "text/csv", budget.as_bytes().to_vec()),
        ("meeting-notes.md", "text/markdown", notes.as_bytes().to_vec()),
        ("picture.svg", "image/svg+xml", svg.as_bytes().to_vec()),
    ]
}

/// Creates the user's sample folder and files once. Idempotent: it does nothing
/// when a folder of that name already exists at the root (even if the user
/// emptied it), and the files are never overwritten.
pub async fn ensure_demo_content(state: &AppState, user_id: Uuid) -> Result<()> {
    #[derive(sqlx::FromRow)]
    struct IdRow {
        #[allow(dead_code)]
        id: Uuid,
    }
    let existing: Option<IdRow> = state
        .db
        .fetch_optional_as::<IdRow>(
            "SELECT id FROM drive.folders WHERE owner_id = $1 AND parent_id IS NULL AND name = $2",
            kubuno_db::params![user_id, DEMO_FOLDER],
        )
        .await?;
    if existing.is_some() {
        return Ok(());
    }
    let folder = match folders::create_folder(
        &state.db,
        &state.storage,
        user_id,
        CreateFolderDto { name: DEMO_FOLDER.to_string(), parent_id: None, id: None },
    )
    .await
    {
        Ok(f) => f,
        // A concurrent first request created it between the check and the insert.
        Err(crate::errors::FilesError::Conflict(_)) => return Ok(()),
        Err(e) => return Err(e),
    };
    for (name, mime, content) in sample_files() {
        files::create_with_bytes(
            &state.db,
            &state.storage,
            user_id,
            Some(folder.id),
            name,
            mime,
            Bytes::from(content),
            None,
            false,
        )
        .await?;
    }
    tracing::info!(user_id = %user_id, "Demo sample files created");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_operations_are_refused() {
        for (m, p) in [
            (Method::POST, "/import-url"),
            (Method::POST, "/remotes"),
            (Method::PATCH, "/remotes/abc"),
            (Method::POST, "/remotes/abc/test"),
            (Method::GET, "/remotes/abc/browse"),
            (Method::GET, "/remotes/abc/file/x.txt"),
            (Method::POST, "/smb/shares"),
            (Method::POST, "/api/v1/drive/import-url"),
            (Method::POST, "/drive/remotes"),
        ] {
            assert!(is_blocked(&m, p), "{m} {p} should be refused");
        }
    }

    #[test]
    fn everyday_drive_stays_open() {
        for (m, p) in [
            (Method::GET, "/"),
            (Method::GET, "/remotes"),
            (Method::DELETE, "/remotes/abc"),
            (Method::POST, "/upload"),
            (Method::POST, "/shares"),
            (Method::GET, "/abc/download"),
            (Method::GET, "/resolve/browse"),
            (Method::GET, "/import-urls-are-not-a-file"),
        ] {
            assert!(!is_blocked(&m, p), "{m} {p} should stay open");
        }
    }

    #[test]
    fn sample_files_are_tiny_and_fictional() {
        let files = sample_files();
        assert!(files.len() >= 3);
        for (name, _, content) in files {
            assert!(!name.is_empty());
            assert!(content.len() < 4096);
        }
    }
}
