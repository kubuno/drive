//! The Drive server calls and the records the screens bind to.
//!
//! Every call goes through the signed-in session's [`ApiClient`] (fresh access token and one retry on 401 are the
//! client's job), to the Drive module the core proxies under `/api/v1/drive/`. The functions are `async` and free of
//! UI: an event handler runs one on the background runtime ([`kubuno_mobile_account::spawn`]) and posts the result
//! back to the UI thread with the renderer's `post_ui`. Responses are parsed into small records ([`Folder`],
//! [`File`]); the parsing and the request builders are unit-tested off-device against a mock server.

use kubuno_mobile_account::{ApiClient, ApiError, ApiRequest};
use serde::Deserialize;

/// The Drive endpoints, under the server base URL.
const DRIVE: &str = "/api/v1/drive";

/// How many items one listing asks for (the server caps a page; a folder of a phone user is rarely larger).
pub const PAGE_LIMIT: u32 = 500;

/// A folder, as the listings return it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Folder {
    pub id: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub is_starred: bool,
    #[serde(default)]
    pub is_trashed: bool,
    #[serde(default)]
    pub updated_at: String,
}

/// A file, as the listings return it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct File {
    pub id: String,
    #[serde(default)]
    pub folder_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub mime_type: String,
    #[serde(default)]
    pub size_bytes: i64,
    #[serde(default)]
    pub is_starred: bool,
    #[serde(default)]
    pub is_trashed: bool,
    #[serde(default)]
    pub has_thumbnail: bool,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    /// Only in search results: the matching passage and the folder holding the file.
    #[serde(default)]
    pub snippet: Option<String>,
    #[serde(default)]
    pub folder_path: Option<String>,
}

/// One step of a breadcrumb (root first).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Crumb {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize)]
struct FoldersResponse {
    #[serde(default)]
    folders: Vec<Folder>,
}

#[derive(Deserialize)]
struct FilesResponse {
    #[serde(default)]
    files: Vec<File>,
}

/// The sub-folders of `parent` (`None` = the drive root).
pub async fn list_folders(api: &ApiClient, parent: Option<&str>) -> Result<Vec<Folder>, ApiError> {
    let mut req = ApiRequest::get(format!("{DRIVE}/folders")).query("limit", PAGE_LIMIT);
    if let Some(p) = parent {
        req = req.query("parent_id", p);
    }
    let parsed: FoldersResponse = api.send(req).await?.json()?;
    Ok(parsed.folders)
}

/// The files directly in `folder` (`None` = the drive root).
pub async fn list_files(api: &ApiClient, folder: Option<&str>) -> Result<Vec<File>, ApiError> {
    let mut req = ApiRequest::get(format!("{DRIVE}/")).query("limit", PAGE_LIMIT);
    if let Some(f) = folder {
        req = req.query("folder_id", f);
    }
    let parsed: FilesResponse = api.send(req).await?.json()?;
    Ok(parsed.files)
}


/// The largest file the in-app viewer fetches whole (bigger ones are offered for download instead).
pub const VIEW_MAX_BYTES: i64 = 6 * 1024 * 1024;

/// The bytes of a file (`GET /{id}/download`).
pub async fn download(api: &ApiClient, id: &str) -> Result<Vec<u8>, ApiError> {
    let req = ApiRequest::get(format!("{DRIVE}/{id}/download")).timeout(std::time::Duration::from_secs(120));
    Ok(api.send(req).await?.body)
}

/// The server-made thumbnail of a file (`GET /{id}/thumbnail`, JPEG or PNG).
pub async fn thumbnail(api: &ApiClient, id: &str) -> Result<Vec<u8>, ApiError> {
    Ok(api.send(ApiRequest::get(format!("{DRIVE}/{id}/thumbnail"))).await?.body)
}

// ── Changes ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// The path of an item's endpoint: `/{id}/{action}` for a file, `/folders/{id}/{action}` for a folder.
fn item_path(id: &str, is_folder: bool, action: &str) -> String {
    if is_folder {
        format!("{DRIVE}/folders/{id}/{action}")
    } else {
        format!("{DRIVE}/{id}/{action}")
    }
}

/// A fresh key for one logical change: the server replays the first answer of a repeated key instead of applying the
/// change twice.
fn new_key() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// The request that creates a folder named `name` under `parent` (`None` = the root).
fn create_folder_request(name: &str, parent: Option<&str>) -> ApiRequest {
    ApiRequest::post(format!("{DRIVE}/folders"))
        .json(serde_json::json!({ "name": name, "parent_id": parent }))
        .idempotency_key(new_key())
}

/// Create a folder and return it.
pub async fn create_folder(api: &ApiClient, name: &str, parent: Option<&str>) -> Result<Folder, ApiError> {
    #[derive(Deserialize)]
    struct Out {
        folder: Folder,
    }
    let out: Out = api.send(create_folder_request(name, parent)).await?.json()?;
    Ok(out.folder)
}

/// The request that renames an item (the server may adjust the name on a clash: no `strict`, like the web).
fn rename_request(id: &str, is_folder: bool, name: &str) -> ApiRequest {
    ApiRequest::patch(item_path(id, is_folder, "rename")).json(serde_json::json!({ "name": name })).idempotency_key(new_key())
}

/// Rename a file or a folder.
pub async fn rename(api: &ApiClient, id: &str, is_folder: bool, name: &str) -> Result<(), ApiError> {
    api.send(rename_request(id, is_folder, name)).await?;
    Ok(())
}

/// The request that moves an item into `dest` (`None` = the root): files carry `folder_id`, folders `parent_id`.
fn move_request(id: &str, is_folder: bool, dest: Option<&str>) -> ApiRequest {
    let key = if is_folder { "parent_id" } else { "folder_id" };
    ApiRequest::patch(item_path(id, is_folder, "move")).json(serde_json::json!({ key: dest })).idempotency_key(new_key())
}

/// Move a file or a folder.
pub async fn move_item(api: &ApiClient, id: &str, is_folder: bool, dest: Option<&str>) -> Result<(), ApiError> {
    api.send(move_request(id, is_folder, dest)).await?;
    Ok(())
}

/// Put an item in the trash (it can be restored from there).
pub async fn trash(api: &ApiClient, id: &str, is_folder: bool) -> Result<(), ApiError> {
    api.send(ApiRequest::post(item_path(id, is_folder, "trash")).idempotency_key(new_key())).await?;
    Ok(())
}

/// Toggle the star of an item (there is no separate un-star endpoint).
pub async fn toggle_star(api: &ApiClient, id: &str, is_folder: bool) -> Result<(), ApiError> {
    api.send(ApiRequest::post(item_path(id, is_folder, "star")).idempotency_key(new_key())).await?;
    Ok(())
}

// ── Lists ────────────────────────────────────────────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct SearchResponse {
    #[serde(default)]
    results: Vec<File>,
}

#[derive(Deserialize)]
struct RecentResponse {
    #[serde(default)]
    recent: Vec<File>,
}

/// Full-text search of the user's files (`GET /search`).
pub async fn search(api: &ApiClient, query: &str) -> Result<Vec<File>, ApiError> {
    let req = ApiRequest::get(format!("{DRIVE}/search")).query("q", query).query("limit", 50);
    let parsed: SearchResponse = api.send(req).await?.json()?;
    Ok(parsed.results)
}

/// The files opened lately, newest first (`GET /recent`).
pub async fn recent(api: &ApiClient) -> Result<Vec<File>, ApiError> {
    let parsed: RecentResponse = api.send(ApiRequest::get(format!("{DRIVE}/recent")).query("limit", 50)).await?.json()?;
    Ok(parsed.recent)
}

/// The starred files (`GET /?starred=true`).
pub async fn starred_files(api: &ApiClient) -> Result<Vec<File>, ApiError> {
    let req = ApiRequest::get(format!("{DRIVE}/")).query("starred", "true").query("limit", PAGE_LIMIT);
    let parsed: FilesResponse = api.send(req).await?.json()?;
    Ok(parsed.files)
}

/// The trashed files and folders.
pub async fn trashed(api: &ApiClient) -> Result<(Vec<Folder>, Vec<File>), ApiError> {
    let folders = ApiRequest::get(format!("{DRIVE}/folders")).query("trashed", "true").query("limit", PAGE_LIMIT);
    let files = ApiRequest::get(format!("{DRIVE}/")).query("trashed", "true").query("limit", PAGE_LIMIT);
    let folders: FoldersResponse = api.send(folders).await?.json()?;
    let files: FilesResponse = api.send(files).await?.json()?;
    Ok((folders.folders, files.files))
}

/// The ancestors of a folder, root first, the folder itself last (`GET /folders/{id}`).
pub async fn folder_path(api: &ApiClient, id: &str) -> Result<Vec<Crumb>, ApiError> {
    #[derive(Deserialize)]
    struct Detail {
        #[serde(default)]
        ancestors: Vec<Crumb>,
        folder: Folder,
    }
    let detail: Detail = api.send(ApiRequest::get(format!("{DRIVE}/folders/{id}"))).await?.json()?;
    let mut path = detail.ancestors;
    path.push(Crumb { id: detail.folder.id, name: detail.folder.name });
    Ok(path)
}

/// Take an item out of the trash.
pub async fn restore(api: &ApiClient, id: &str, is_folder: bool) -> Result<(), ApiError> {
    api.send(ApiRequest::post(item_path(id, is_folder, "restore")).idempotency_key(new_key())).await?;
    Ok(())
}

/// Delete an item for good (it must be confirmed by the user first).
pub async fn delete_forever(api: &ApiClient, id: &str, is_folder: bool) -> Result<(), ApiError> {
    let path = if is_folder { format!("{DRIVE}/folders/{id}") } else { format!("{DRIVE}/{id}") };
    api.send(ApiRequest::delete(path)).await?;
    Ok(())
}

/// Create a public link to a file (`POST /shares`) and return its address on `server`.
pub async fn share_link(api: &ApiClient, file_id: &str) -> Result<String, ApiError> {
    #[derive(Deserialize)]
    struct Out {
        share: Share,
    }
    #[derive(Deserialize)]
    struct Share {
        token: Option<String>,
    }
    let body = serde_json::json!({ "file_id": file_id, "can_download": true });
    let out: Out = api.send(ApiRequest::post(format!("{DRIVE}/shares")).json(body).idempotency_key(new_key())).await?.json()?;
    let token = out.share.token.filter(|t| !t.is_empty()).ok_or_else(|| ApiError::Decode("the share has no link".into()))?;
    Ok(format!("{}{DRIVE}/share/{token}", api.base_url().trim_end_matches('/')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_target_files_and_folders_differently() {
        assert_eq!(item_path("a", false, "trash"), "/api/v1/drive/a/trash");
        assert_eq!(item_path("a", true, "trash"), "/api/v1/drive/folders/a/trash");
        let m = move_request("a", true, Some("p"));
        assert_eq!(m.path, "/api/v1/drive/folders/a/move");
        let m = move_request("a", false, None);
        assert!(m.idempotency_key.is_some());
    }
}
