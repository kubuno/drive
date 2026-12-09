//! Uploading files from the device. The OS shells own the file picker (and the permission to read what it returns);
//! they hand the picked files to [`crate::upload_files`] as [`PickedFile`]s. The app reads a file through the
//! shell's reader a piece at a time, so a large video never sits whole in memory: a small file goes in one
//! multipart request, a large one through the server's resumable chunked upload.

use std::sync::{Arc, Mutex};

use kubuno_mobile_account::{ApiClient, ApiError, ApiRequest};
use serde::Deserialize;

/// Files up to this size are sent in a single request.
pub const SIMPLE_MAX: u64 = 8 * 1024 * 1024;

/// Reads `len` bytes of a picked file starting at `offset` (fewer at the end of the file).
pub type Reader = Arc<dyn Fn(u64, usize) -> Result<Vec<u8>, String> + Send + Sync>;

/// A file the user picked on the device.
#[derive(Clone)]
pub struct PickedFile {
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub read: Reader,
}

impl std::fmt::Debug for PickedFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PickedFile").field("name", &self.name).field("size", &self.size).finish_non_exhaustive()
    }
}

/// What the shell offers to let the user pick files: called when "Envoyer un fichier" is tapped; the shell then calls
/// [`crate::upload_files`] with what was picked.
pub type PickerHook = fn();

static PICKER: Mutex<Option<PickerHook>> = Mutex::new(None);

/// Install the OS-specific file picker (the shell's, once it has one).
pub fn set_picker(hook: PickerHook) {
    if let Ok(mut p) = PICKER.lock() {
        *p = Some(hook);
    }
}

/// Open the picker if the shell installed one; `false` otherwise.
pub fn open_picker() -> bool {
    let hook = PICKER.lock().ok().and_then(|p| *p);
    match hook {
        Some(h) => {
            h();
            true
        }
        None => false,
    }
}

/// A `multipart/form-data` body: the text `fields` then the file part named `file_field`. Returns the body and the
/// `Content-Type` header (with its boundary).
pub fn multipart(fields: &[(&str, &str)], file_field: &str, filename: &str, mime: &str, data: &[u8]) -> (Vec<u8>, String) {
    let boundary = format!("kubuno{}", uuid::Uuid::new_v4().simple());
    let mut body = Vec::with_capacity(data.len() + 512);
    for (k, v) in fields {
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes());
    }
    let safe = filename.replace(['"', '\r', '\n'], "_");
    body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{file_field}\"; filename=\"{safe}\"\r\nContent-Type: {mime}\r\n\r\n").as_bytes(),
    );
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (body, format!("multipart/form-data; boundary={boundary}"))
}

/// Why an upload failed.
#[derive(Debug)]
pub enum UploadError {
    /// The device could not read the file.
    Read(String),
    /// The server refused or the network failed.
    Api(ApiError),
}

impl From<ApiError> for UploadError {
    fn from(e: ApiError) -> Self {
        UploadError::Api(e)
    }
}

#[derive(Deserialize)]
struct SessionResponse {
    upload: Session,
}

#[derive(Deserialize)]
struct Session {
    id: String,
    chunk_size: u64,
}

fn key() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Send `file` into `folder` (`None` = the root), reporting the bytes sent so far through `progress`.
pub async fn send(api: &ApiClient, folder: Option<&str>, file: &PickedFile, progress: &(dyn Fn(u64) + Sync)) -> Result<(), UploadError> {
    let mime = if file.mime.is_empty() { "application/octet-stream" } else { file.mime.as_str() };
    if file.size <= SIMPLE_MAX {
        let data = (file.read)(0, file.size as usize).map_err(UploadError::Read)?;
        let mut fields: Vec<(&str, &str)> = Vec::new();
        if let Some(f) = folder {
            fields.push(("folder_id", f));
        }
        let (body, content_type) = multipart(&fields, "file", &file.name, mime, &data);
        let req = ApiRequest::post("/api/v1/drive/upload")
            .bytes(body, content_type)
            .idempotency_key(key())
            .timeout(std::time::Duration::from_secs(300));
        api.send(req).await?;
        progress(file.size);
        return Ok(());
    }
    // A large file: a resumable session, then the chunks in order, then the completion.
    let init = serde_json::json!({
        "filename": file.name,
        "total_size": file.size,
        "chunk_size": SIMPLE_MAX,
        "folder_id": folder,
        "mime_type": mime,
    });
    let session: SessionResponse = api.send(ApiRequest::post("/api/v1/drive/uploads").json(init).idempotency_key(key())).await?.json()?;
    let session = session.upload;
    let chunk = session.chunk_size.max(1);
    let mut offset = 0u64;
    let mut index = 0u32;
    while offset < file.size {
        let len = chunk.min(file.size - offset) as usize;
        let data = (file.read)(offset, len).map_err(UploadError::Read)?;
        let (body, content_type) = multipart(&[], "chunk", "chunk", "application/octet-stream", &data);
        let req = ApiRequest::post(format!("/api/v1/drive/uploads/{}/chunks/{index}", session.id))
            .bytes(body, content_type)
            .timeout(std::time::Duration::from_secs(300));
        api.send(req).await?;
        offset += len as u64;
        index += 1;
        progress(offset);
    }
    api.send(ApiRequest::post(format!("/api/v1/drive/uploads/{}/complete", session.id)).idempotency_key(key())).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_multipart_body_carries_fields_then_the_file() {
        let (body, ct) = multipart(&[("folder_id", "d1")], "file", "a\"b.txt", "text/plain", b"hello");
        let text = String::from_utf8_lossy(&body).into_owned();
        let boundary = ct.split("boundary=").nth(1).expect("boundary");
        assert!(text.starts_with(&format!("--{boundary}\r\n")));
        assert!(text.contains("name=\"folder_id\"\r\n\r\nd1\r\n"));
        assert!(text.contains("filename=\"a_b.txt\""), "a quote in a name cannot break the header");
        assert!(text.contains("Content-Type: text/plain\r\n\r\nhello\r\n"));
        assert!(text.ends_with(&format!("--{boundary}--\r\n")));
    }
}
