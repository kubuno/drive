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
