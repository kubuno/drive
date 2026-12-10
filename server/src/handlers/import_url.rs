use axum::{
    extract::{Extension, State},
    http::StatusCode,
    Json,
};
use bytes::Bytes;
use futures::StreamExt;
use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::net::IpAddr;
use uuid::Uuid;

use crate::{
    errors::{FilesError, Result},
    middleware::FilesUser,
    services::files::{folder_virt_path, insert_or_update_record, resolve_for_write},
    state::AppState,
};

#[derive(Debug, Deserialize)]
pub struct ImportUrlDto {
    pub url:       String,
    pub folder_id: Option<Uuid>,
    /// Nom de fichier forcé (si absent, extrait de l'URL ou Content-Disposition)
    pub name:      Option<String>,
    #[serde(default)]
    pub overwrite: bool,
}

pub async fn import_from_url(
    State(state): State<AppState>,
    Extension(user): Extension<FilesUser>,
    Json(dto): Json<ImportUrlDto>,
) -> Result<(StatusCode, Json<Value>)> {
    // ── Politique d'instance ──────────────────────────────────────────────────
    // Importing by URL makes the SERVER reach out to an address a user chose.
    // An instance that must not initiate outbound traffic closes the feature
    // here, before a single byte leaves.
    if !state.instance().import_url_enabled {
        return Err(FilesError::PolicyDisabled(
            "L'import de fichier depuis une URL est désactivé sur cette instance".into(),
        ));
    }

    // ── Validation URL ────────────────────────────────────────────────────────

    let url = dto.url.trim().to_string();

    let parsed = url::Url::parse(&url)
        .map_err(|_| FilesError::Validation("URL invalide".into()))?;

    match parsed.scheme() {
        "http" | "https" => {}
        s => return Err(FilesError::Validation(format!("Schéma '{s}' non autorisé - http/https uniquement"))),
    }

    // SSRF guard: the host name is checked here, the RESOLVED addresses (and every
    // redirect hop) are checked again by `guarded_send` right before connecting.
    if let Some(host) = parsed.host_str() {
        block_private_host(host)?;
    }

    let max_bytes = state.max_upload_bytes();

    // ── HEAD pour obtenir taille + nom ────────────────────────────────────────

    let head = guarded_send(reqwest::Method::HEAD, &url).await
        .map_err(|e| match e {
            FilesError::Remote(m) => FilesError::Remote(format!("HEAD échoué: {m}")),
            other => other,
        })?;

    if !head.status().is_success() {
        return Err(FilesError::Remote(format!("Ressource inaccessible ({})", head.status())));
    }

    // Taille déclarée (si présente)
    let declared_size: Option<u64> = head.headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok());

    if let Some(size) = declared_size {
        if size > max_bytes {
            return Err(FilesError::FileTooLarge);
        }
    }

    // Vérification quota avant téléchargement
    #[derive(sqlx::FromRow)]
    struct QuotaRow {
        quota_bytes: i64,
        used_bytes: i64,
    }
    let user_row = state.db
        .fetch_optional_as::<QuotaRow>(
            "SELECT quota_bytes, used_bytes FROM core.users WHERE id = $1",
            kubuno_db::params![user.id],
        )
        .await?
        .ok_or_else(|| FilesError::Internal(anyhow::anyhow!("Utilisateur introuvable")))?;

    if let Some(size) = declared_size {
        if user_row.used_bytes + size as i64 > user_row.quota_bytes {
            return Err(FilesError::QuotaExceeded);
        }
    }

    // Nom de fichier : priorité → dto.name → Content-Disposition → path URL
    let filename = if let Some(n) = dto.name.filter(|n| !n.trim().is_empty()) {
        sanitize_filename::sanitize(&n)
    } else if let Some(name) = extract_content_disposition_filename(head.headers()) {
        sanitize_filename::sanitize(&name)
    } else {
        // Extraire depuis le path de l'URL
        let path = parsed.path();
        let raw = path.rsplit('/').next().unwrap_or("fichier");
        let decoded = urlencoding::decode(raw).unwrap_or_default();
        sanitize_filename::sanitize(decoded.as_ref())
    };

    let filename = if filename.is_empty() { "fichier".to_string() } else { filename };

    // Extension refusée par l'instance : on le sait avant de tirer le corps, donc
    // on refuse avant de le tirer.
    state.check_upload_name(&filename)?;

    // ── Téléchargement streaming ───────────────────────────────────────────────

    let resp = guarded_send(reqwest::Method::GET, &url).await
        .map_err(|e| match e {
            FilesError::Remote(m) => FilesError::Remote(format!("GET échoué: {m}")),
            other => other,
        })?;

    if !resp.status().is_success() {
        return Err(FilesError::Remote(format!("Téléchargement échoué ({})", resp.status())));
    }

    // Lire le flux en accumulant les bytes (avec limite de taille)
    let mut stream  = resp.bytes_stream();
    let mut chunks: Vec<Bytes> = Vec::new();
    let mut total: u64 = 0;
    let mut hasher = Sha256::new();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| FilesError::Remote(format!("Erreur lecture flux: {e}")))?;
        total += chunk.len() as u64;
        if total > max_bytes {
            return Err(FilesError::FileTooLarge);
        }
        hasher.update(&chunk);
        chunks.push(chunk);
    }

    let hash = hex::encode(hasher.finalize());
    let data: Bytes = chunks.into_iter().flatten().collect();
    let size = data.len() as i64;

    // Vérification quota avec taille réelle
    if user_row.used_bytes + size > user_row.quota_bytes {
        return Err(FilesError::QuotaExceeded);
    }

    // ── Stockage ──────────────────────────────────────────────────────────────

    use mime_guess::MimeGuess;

    let (safe_name, existing) = resolve_for_write(&state.db, user.id, dto.folder_id, &filename, dto.overwrite, false).await?;
    let mime        = MimeGuess::from_path(&safe_name).first_or_octet_stream().to_string();
    let virt_path   = folder_virt_path(&state.db, dto.folder_id, user.id).await?;
    let dest_str    = crate::services::files::write_location(
        &state.db, &state.storage, user.id, &virt_path, &safe_name, existing.as_ref(),
    ).await?;

    state.storage.put(&dest_str, data).await?;

    // ── Enregistrement DB (insert ou remplacement en place sur overwrite) ─────
    let file = insert_or_update_record(
        &state.db, &state.storage, user.id, dto.folder_id,
        &safe_name, &mime, size, &dest_str, Some(&hash), None, existing, dto.overwrite,
    ).await?;

    // No `update_used_bytes` here: `insert_or_update_record` already adjusted the
    // quota - by the full size on an insert, by the difference on an overwrite.
    // Adding the size again billed every imported file twice.

    tracing::info!(
        url = %url,
        name = %safe_name,
        size = size,
        owner = %user.id,
        "Fichier importé depuis URL"
    );

    Ok((StatusCode::CREATED, Json(json!({ "file": file }))))
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn block_private_host(host: &str) -> Result<()> {
    // Bloquer localhost et variantes
    if matches!(host, "localhost" | "127.0.0.1" | "::1" | "0.0.0.0") {
        return Err(FilesError::Validation("URL vers hôte local non autorisée".into()));
    }

    // Bloquer les IPs RFC1918 / link-local
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_private_ip(&ip) {
            return Err(FilesError::Validation("URL vers IP privée non autorisée".into()));
        }
    }

    // Bloquer les domaines .local et .internal
    if host.ends_with(".local") || host.ends_with(".internal") || host.ends_with(".lan") {
        return Err(FilesError::Validation("URL vers hôte local non autorisée".into()));
    }

    Ok(())
}

/// `true` for every address a user-chosen URL must never reach: loopback,
/// private (RFC 1918), link-local, carrier-grade NAT (100.64.0.0/10), unique
/// local IPv6, multicast, reserved and unspecified ranges. IPv4-mapped IPv6
/// addresses are judged as the IPv4 address they carry.
fn is_private_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            o[0] == 0                                   // 0.0.0.0/8
                || o[0] == 10                           // 10.0.0.0/8
                || (o[0] == 100 && (64..=127).contains(&o[1])) // 100.64.0.0/10 CGNAT
                || o[0] == 127                          // loopback
                || (o[0] == 169 && o[1] == 254)         // link-local
                || (o[0] == 172 && (16..=31).contains(&o[1])) // 172.16.0.0/12
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)    // 192.0.0.0/24
                || (o[0] == 192 && o[1] == 168)         // 192.168.0.0/16
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) // benchmarking
                || o[0] >= 224                          // multicast + reserved
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_private_ip(&IpAddr::V4(v4));
            }
            let s = v6.segments();
            // NAT64 (64:ff9b::/96) carries an IPv4 address in its last 32 bits.
            if s[0] == 0x64 && s[1] == 0xff9b && s[2..6].iter().all(|x| *x == 0) {
                let v4 = std::net::Ipv4Addr::new((s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8);
                return is_private_ip(&IpAddr::V4(v4));
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00            // fc00::/7 unique local
                || (s[0] & 0xffc0) == 0xfe80            // fe80::/10 link-local
        }
    }
}

/// Resolves `host:port` and returns the addresses, refusing the request when ANY
/// of them is private (a name can resolve to several, and a public name can
/// point at a private address).
async fn resolve_public(host: &str, port: u16) -> Result<Vec<std::net::SocketAddr>> {
    if let Ok(ip) = host.trim_matches(|c| c == '[' || c == ']').parse::<IpAddr>() {
        if is_private_ip(&ip) {
            return Err(FilesError::Validation("URL vers IP privée non autorisée".into()));
        }
        return Ok(vec![std::net::SocketAddr::new(ip, port)]);
    }
    let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| FilesError::Remote(format!("résolution DNS impossible: {e}")))?
        .collect();
    if addrs.is_empty() || addrs.iter().any(|a| is_private_ip(&a.ip())) {
        return Err(FilesError::Validation("URL vers hôte local ou privé non autorisée".into()));
    }
    Ok(addrs)
}

/// Sends a request following up to 5 redirects by hand: every hop is validated
/// (scheme, host name, resolved addresses) and the connection is pinned to the
/// addresses that were validated, so DNS cannot change between check and use.
async fn guarded_send(method: reqwest::Method, url: &str) -> Result<reqwest::Response> {
    let mut current = url::Url::parse(url).map_err(|_| FilesError::Validation("URL invalide".into()))?;
    for _ in 0..=5 {
        match current.scheme() {
            "http" | "https" => {}
            s => return Err(FilesError::Validation(format!("Schéma '{s}' non autorisé - http/https uniquement"))),
        }
        let host = current.host_str().ok_or_else(|| FilesError::Validation("URL invalide".into()))?.to_string();
        block_private_host(&host)?;
        let port = current.port_or_known_default().unwrap_or(80);
        let addrs = resolve_public(&host, port).await?;
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(30))
            .resolve_to_addrs(&host, &addrs)
            .build()
            .map_err(|e| FilesError::Internal(anyhow::anyhow!(e)))?;
        let resp = client.request(method.clone(), current.clone()).send().await
            .map_err(|e| FilesError::Remote(e.to_string()))?;
        if resp.status().is_redirection() {
            let next = resp.headers().get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|l| current.join(l).ok());
            match next {
                Some(n) => { current = n; continue; }
                None => return Err(FilesError::Remote("redirection invalide".into())),
            }
        }
        return Ok(resp);
    }
    Err(FilesError::Remote("trop de redirections".into()))
}

fn extract_content_disposition_filename(headers: &reqwest::header::HeaderMap) -> Option<String> {
    let cd = headers.get(reqwest::header::CONTENT_DISPOSITION)?.to_str().ok()?;
    // Cherche filename="..." ou filename*=UTF-8''...
    for part in cd.split(';') {
        let p = part.trim();
        if let Some(rest) = p.strip_prefix("filename=") {
            let name = rest.trim_matches('"').to_string();
            if !name.is_empty() { return Some(name); }
        }
        if let Some(rest) = p.strip_prefix("filename*=") {
            // Format: charset''encoded-name
            if let Some(encoded) = rest.splitn(3, '\'').nth(2) {
                if let Ok(decoded) = urlencoding::decode(encoded) {
                    return Some(decoded.into_owned());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr { s.parse().unwrap() }

    #[test]
    fn private_ranges_are_rejected() {
        for a in [
            "0.0.0.0", "10.1.2.3", "100.64.0.1", "100.127.255.254", "127.0.0.1", "169.254.169.254",
            "172.16.0.1", "172.31.255.255", "192.168.1.1", "198.18.0.1", "224.0.0.1", "255.255.255.255",
            "::1", "::", "fc00::1", "fd12::1", "fe80::1", "ff02::1", "::ffff:127.0.0.1", "::ffff:10.0.0.1",
            "64:ff9b::7f00:1",
        ] {
            assert!(is_private_ip(&ip(a)), "{a} should be refused");
        }
    }

    #[test]
    fn public_addresses_are_accepted() {
        for a in ["93.184.216.34", "8.8.8.8", "100.63.255.255", "172.32.0.1", "2606:4700:4700::1111", "::ffff:8.8.8.8"] {
            assert!(!is_private_ip(&ip(a)), "{a} should be accepted");
        }
    }

    #[test]
    fn local_names_are_rejected() {
        for h in ["localhost", "printer.local", "db.internal", "nas.lan", "127.0.0.1", "10.0.0.5"] {
            assert!(block_private_host(h).is_err(), "{h} should be refused");
        }
        assert!(block_private_host("example.com").is_ok());
    }

    #[tokio::test]
    async fn literal_private_ips_are_refused_before_dns() {
        assert!(resolve_public("192.168.0.10", 80).await.is_err());
        assert!(resolve_public("[::1]", 80).await.is_err());
        assert!(resolve_public("localhost", 80).await.is_err());
    }
}
