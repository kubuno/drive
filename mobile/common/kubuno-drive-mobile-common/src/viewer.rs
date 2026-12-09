//! The file viewer: what a file shows (an image, the start of a text file, or nothing the app can draw), its details
//! and the hook through which the OS shell saves a downloaded file.

use std::sync::Mutex;

use kubuno_mobile_render::Scope;

use crate::format::{date_text, size_text, Kind};
use crate::net::{File, VIEW_MAX_BYTES};

/// The most text shown from a text file (bytes): the rest is cut, the full file is for the download.
pub const TEXT_MAX_BYTES: usize = 64 * 1024;

/// What the viewer shows of the file.
#[derive(Clone, Debug, PartialEq)]
pub enum Preview {
    /// The bytes are on their way.
    Loading,
    /// An image, registered with the renderer under this key.
    Image(String),
    /// The start of a text file.
    Text(String),
    /// A line saying why nothing is shown (not a previewable kind, too big, an error).
    Message(String),
}

/// The file on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Viewer {
    pub file: File,
    pub preview: Preview,
    /// The outcome of the last download, shown under the details.
    pub save_status: String,
}

/// How the viewer gets the preview of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Fetch the file itself and show it as an image.
    ImageFile,
    /// Fetch the server thumbnail and show it as an image.
    ImageThumbnail,
    /// Fetch the file and show its text.
    Text,
    /// Nothing to fetch: the preview is this message.
    Nothing(&'static str),
}

/// What to do to preview `f`.
pub fn plan(f: &File) -> Plan {
    match Kind::of(&f.mime_type, &f.name) {
        Kind::Image => {
            let decodable = matches!(f.mime_type.as_str(), "image/jpeg" | "image/png");
            if decodable && f.size_bytes <= VIEW_MAX_BYTES {
                Plan::ImageFile
            } else if f.has_thumbnail {
                Plan::ImageThumbnail
            } else {
                Plan::Nothing("Aperçu indisponible pour cette image. Téléchargez-la pour l'ouvrir.")
            }
        }
        Kind::Text if f.size_bytes <= VIEW_MAX_BYTES && !f.name.to_lowercase().ends_with(".doc") && !f.name.to_lowercase().ends_with(".docx") && !f.name.to_lowercase().ends_with(".odt") => Plan::Text,
        _ => Plan::Nothing("Aucun aperçu pour ce type de fichier. Téléchargez-le pour l'ouvrir."),
    }
}

/// The text of `bytes` for the viewer: lossy UTF-8, cut at [`TEXT_MAX_BYTES`] on a character boundary. `None` for a
/// binary file (a NUL byte in the first bytes).
pub fn text_of(bytes: &[u8]) -> Option<String> {
    let head = &bytes[..bytes.len().min(4096)];
    if head.contains(&0) {
        return None;
    }
    let cut = &bytes[..bytes.len().min(TEXT_MAX_BYTES)];
    let mut text = String::from_utf8_lossy(cut).into_owned();
    if bytes.len() > TEXT_MAX_BYTES {
        text.push_str("\n…");
    }
    Some(text)
}

fn flag(on: bool) -> &'static str {
    if on {
        "1"
    } else {
        ""
    }
}

/// The type line of the details: the MIME type, else the kind.
fn type_line(f: &File) -> String {
    if f.mime_type.is_empty() {
        "Fichier".to_string()
    } else {
        f.mime_type.clone()
    }
}

/// `base` plus the data the viewer screen binds to.
pub fn extend(base: Scope, v: &Viewer) -> Scope {
    let f = &v.file;
    let (status, image, text) = match &v.preview {
        Preview::Loading => ("Chargement…".to_string(), String::new(), String::new()),
        Preview::Message(m) => (m.clone(), String::new(), String::new()),
        Preview::Image(key) => (String::new(), key.clone(), String::new()),
        Preview::Text(t) => (String::new(), String::new(), t.clone()),
    };
    base
        .set("viewer_name", f.name.clone())
        .set("viewer_meta", size_text(f.size_bytes))
        .set("has_viewer_status", flag(!status.is_empty()))
        .set("viewer_status", status)
        .set("has_viewer_image", flag(!image.is_empty()))
        .set("viewer_image", image)
        .set("has_viewer_text", flag(!text.is_empty()))
        .set("viewer_text", text)
        .set("detail_type", type_line(f))
        .set("detail_size", format!("{} ({} octets)", size_text(f.size_bytes), f.size_bytes))
        .set("detail_modified", date_text(&f.updated_at))
        .set("detail_created", date_text(&f.created_at))
        .set("has_save_status", flag(!v.save_status.is_empty()))
        .set("save_status", v.save_status.clone())
}

/// What the shell offers to save a downloaded file on the device: `(name, mime type, bytes)`, returning where it
/// went or why it failed. The Android / iOS shells do not expose a file picker or the media store yet; until they do,
/// the app tells the user that saving is unavailable (see [`set_save_hook`]).
pub type SaveHook = fn(&str, &str, &[u8]) -> Result<String, String>;

static SAVE_HOOK: Mutex<Option<SaveHook>> = Mutex::new(None);

/// Install the OS-specific saver (the shell's, once it has one). Documented hook: nothing in this crate touches the
/// file system.
pub fn set_save_hook(hook: SaveHook) {
    if let Ok(mut h) = SAVE_HOOK.lock() {
        *h = Some(hook);
    }
}

/// Save a downloaded file through the installed hook, as the line the viewer shows.
pub fn save(name: &str, mime: &str, bytes: &[u8]) -> String {
    let hook = SAVE_HOOK.lock().ok().and_then(|h| *h);
    match hook {
        Some(h) => match h(name, mime, bytes) {
            Ok(place) => format!("Enregistré : {place}"),
            Err(why) => format!("Enregistrement impossible : {why}"),
        },
        None => "L'enregistrement sur l'appareil n'est pas encore disponible dans cette version.".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, mime: &str, size: i64, thumb: bool) -> File {
        File { id: "f".into(), name: name.into(), mime_type: mime.into(), size_bytes: size, has_thumbnail: thumb, ..File::default() }
    }

    #[test]
    fn the_plan_follows_the_kind_and_the_size() {
        assert_eq!(plan(&file("a.jpg", "image/jpeg", 1000, true)), Plan::ImageFile);
        assert_eq!(plan(&file("a.jpg", "image/jpeg", 50_000_000, true)), Plan::ImageThumbnail);
        assert_eq!(plan(&file("a.webp", "image/webp", 1000, true)), Plan::ImageThumbnail);
        assert!(matches!(plan(&file("a.webp", "image/webp", 1000, false)), Plan::Nothing(_)));
        assert_eq!(plan(&file("n.txt", "text/plain", 10, false)), Plan::Text);
        assert!(matches!(plan(&file("n.docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", 10, false)), Plan::Nothing(_)));
        assert!(matches!(plan(&file("v.mp4", "video/mp4", 10, false)), Plan::Nothing(_)));
    }

    #[test]
    fn text_is_cut_and_binary_is_refused() {
        assert_eq!(text_of(b"bonjour").as_deref(), Some("bonjour"));
        assert!(text_of(&[b'a', 0, b'b']).is_none());
        let long = vec![b'x'; TEXT_MAX_BYTES + 10];
        assert!(text_of(&long).is_some_and(|t| t.ends_with('…') && t.len() < TEXT_MAX_BYTES + 8));
    }

    #[test]
    fn the_scope_carries_the_preview_and_the_details() {
        let v = Viewer { file: file("a.txt", "text/plain", 2048, false), preview: Preview::Text("salut".into()), save_status: String::new() };
        let s = extend(Scope::new(), &v);
        assert_eq!(s.text("viewer_text"), Some("salut"));
        assert_eq!(s.text("has_viewer_image"), Some(""));
        assert_eq!(s.text("detail_size"), Some("2,0 Ko (2048 octets)"));
    }

    #[test]
    fn saving_without_a_hook_says_so() {
        assert!(save("a", "text/plain", b"x").contains("pas encore disponible"));
    }
}
