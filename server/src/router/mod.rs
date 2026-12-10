use axum::{
    extract::DefaultBodyLimit,
    middleware,
    routing::{delete, get, patch, post, put},
    Router,
};
use tower_http::{
    cors::CorsLayer,
    trace::TraceLayer,
};

use crate::{
    handlers::{access, activity, archive, comments, files, folders, fonts, health, import_url, insights, ipc, locks, maintenance, public, remotes, resolve, saved_searches, scan, search, shares, sync, system, tags, transform, uploads, versions, webdav},
    middleware::{require_auth, require_ipc_secret},
    state::AppState,
};

pub fn build(state: AppState) -> Router {
    let demo_state = state.clone();
    // Routes authentifiées
    let authed = Router::new()
        // Dossiers
        .route("/folders",                      get(folders::list).post(folders::create))
        .route("/folders-by-size",              get(folders::list_by_size))
        .route("/folders/:id",                  get(folders::get).delete(folders::delete))
        .route("/folders/:id/rename",           patch(folders::rename))
        .route("/folders/:id/move",             patch(folders::move_folder))
        .route("/folders/:id/star",             post(folders::star))
        .route("/folders/:id/color",            patch(folders::set_color))
        .route("/folders/:id/trash",            post(folders::trash))
        .route("/folders/:id/restore",          post(folders::restore))
        .route("/trash/purge",                  post(folders::purge_trash))
        .route("/trash/stats",                  get(maintenance::trash_stats))
        .route("/folders/:id/versioning",       patch(versions::set_folder_versioning))
        .route("/folders/:id/activity",         get(activity::folder_activity))
        // Flux d'activité du compte (onglet « Activité » de l'accueil Drive)
        .route("/activity",                     get(activity::user_activity))
        .route("/folders/:id/info-extra",       get(activity::folder_info_extra))
        // Recherche (plein-texte + sémantique optionnel)
        .route("/search",                       get(search::search_files))
        .route("/search/similar",               post(search::search_similar))
        .route("/search/reindex",               post(search::reindex))
        // Fichiers
        .route("/",                             get(files::list))
        .route("/import-url",                   post(import_url::import_from_url))
        .route("/upload",                       post(files::upload)
                                                    .layer(DefaultBodyLimit::max(state.settings.files.max_upload_bytes as usize)))
        .route("/:id",                          get(files::get).delete(files::delete))
        .route("/:id/download",                 get(files::download))
        .route("/:id/thumbnail",                get(files::thumbnail))
        .route("/:id/rename",                   patch(files::rename))
        .route("/:id/move",                     patch(files::move_file))
        .route("/:id/trash",                    post(files::trash))
        .route("/:id/restore",                  post(files::restore))
        .route("/:id/star",                     post(files::star))
        .route("/:id/open-with",                patch(files::set_open_with))
        .route("/:id/user-metadata",            patch(files::update_user_metadata))
        .route("/:id/copy",                     post(files::copy_file))
        .route("/compress",                     post(files::compress))
        .route("/archive/compress-save",        post(archive::compress_save))
        .route("/:id/decompress",               post(archive::decompress))
        .route("/:id/archive/list",             get(archive::list_archive))
        .route("/:id/archive/file",             get(archive::get_archive_file))
        .route("/:id/content",                  put(files::replace_content)
                                                    .layer(DefaultBodyLimit::max(state.settings.files.max_upload_bytes as usize)))
        .route("/:id/transform",                post(transform::transform))
        .route("/:id/versioning",               patch(versions::set_file_versioning))
        .route("/:id/activity",                 get(activity::file_activity))
        .route("/:id/info-extra",               get(activity::file_info_extra))
        // Versions
        .route("/versions/summary",             get(versions::summary))
        .route("/:id/versions",                 get(versions::list)
                                                    .post(versions::create)
                                                    .delete(versions::purge))
        .route("/:id/versions/:vid/restore",    post(versions::restore))
        .route("/:id/versions/:vid",            delete(versions::delete))
        // Partages
        .route("/shares",                       get(shares::list).post(shares::create))
        .route("/shares/recipients",            get(shares::search_recipients))
        .route("/shares/received",              get(shares::received))
        .route("/shares/received-items",        get(shares::received_items))
        .route("/shares/:id",                   delete(shares::revoke))
        // Étiquettes (tags) colorées - organisation transversale
        .route("/tags",                         get(tags::list).post(tags::create))
        .route("/tags/assignments",             get(tags::assignments))
        .route("/tags/:id",                     patch(tags::update).delete(tags::delete))
        .route("/tags/:id/items",               get(tags::tag_items))
        .route("/:id/tags",                     post(tags::assign_file))
        .route("/:id/tags/:tag_id",             delete(tags::unassign_file))
        .route("/folders/:id/tags",             post(tags::assign_folder))
        .route("/folders/:id/tags/:tag_id",     delete(tags::unassign_folder))
        // Verrous de fichiers (locks coopératifs)
        .route("/locks",                        get(locks::list))
        .route("/:id/lock",                     get(locks::get).post(locks::lock).delete(locks::unlock))
        // Commentaires ancrés sur les documents (aperçu PDF)
        .route("/comments/:cid",                delete(comments::delete))
        .route("/comments/:cid/resolve",        patch(comments::resolve))
        .route("/:id/comments",                 get(comments::list).post(comments::create))
        // Recherches sauvegardées (smart folders)
        .route("/saved-searches",               get(saved_searches::list).post(saved_searches::create))
        .route("/saved-searches/:id",           patch(saved_searches::update).delete(saved_searches::delete))
        // Statistiques d'accès (vues / téléchargements)
        .route("/access/frequent",              get(access::frequent))
        // Récents centralisés : quelle app a ouvert quel fichier et quand (30 max)
        .route("/recent",                       get(access::list_recent).post(access::record_open).delete(access::clear_recent))
        .route("/recent/:id",                   delete(access::remove_recent))
        .route("/:id/view",                     post(access::record_view))
        .route("/:id/access",                   get(access::get_access))
        // Intelligence : métadonnées EXIF, doublons, vue d'ensemble du stockage
        .route("/:id/metadata-extra",           get(insights::metadata_extra))
        .route("/duplicates",                   get(insights::duplicates))
        .route("/stats/overview",               get(insights::overview))
        // Connexions distantes (remote storage)
        .route("/remotes",                           get(remotes::list_connections).post(remotes::create_connection))
        .route("/smb/shares",                        post(remotes::smb_shares))
        .route("/remotes/:id",                       patch(remotes::update_connection).delete(remotes::delete_connection))
        .route("/remotes/:id/config",                get(remotes::get_connection_config))
        .route("/remotes/:id/test",                  post(remotes::test_connection))
        .route("/remotes/:id/browse",                get(remotes::list_remote_root))
        .route("/remotes/:id/browse/*path",          get(remotes::list_remote_dir))
        .route("/remotes/:id/file/*path",            get(remotes::get_remote_file))
        .route("/remotes/:id/upload/*path",          post(remotes::upload_remote))
        .route("/remotes/:id/mkdir/*path",           post(remotes::create_remote_dir))
        .route("/remotes/:id/entry/*path",           delete(remotes::delete_remote_entry))
        .route("/remotes/:id/rename/*path",          post(remotes::rename_remote_entry))
        // Résolveur de chemin canonique « [stockage]/chemin » (local ou montage distant).
        // Point d'entrée unique des autres modules : ils envoient un chemin, drive route.
        .route("/resolve/browse",                    get(resolve::browse))
        .route("/resolve/file",                      get(resolve::file))
        // Répertoire SYSTÈME (partagé) : lecture pour tous, écriture admins (gardée dans les handlers)
        .route("/system/folders",               get(system::list_folders).post(system::create_folder))
        .route("/system/folders/:id",           get(system::get_folder).delete(system::delete_folder))
        .route("/system/files",                 get(system::list_files))
        .route("/system/files/:id/download",    get(system::download))
        .route("/system/files/:id",             delete(system::delete_file))
        .route("/system/upload",                post(system::upload)
                                                    .layer(DefaultBodyLimit::max(state.settings.files.max_upload_bytes as usize)))
        // Synchro delta + écriture conflit-safe (clients offline-first natifs/desktop)
        .route("/sync/delta",                   get(sync::delta))
        .route("/sync/file/:id/content",        put(sync::put_content)
                                                    .layer(DefaultBodyLimit::max(state.settings.files.max_upload_bytes as usize)))
        // WebDAV token management
        .route("/webdav-token",                 get(webdav::get_webdav_token))
        .route("/webdav-token/regenerate",      post(webdav::regenerate_webdav_token))
        // Uploads multipart
        .route("/uploads",                      post(uploads::init))
        .route("/uploads/:id",                  get(uploads::status))
        .route("/uploads/:id/complete",         post(uploads::complete))
        .route("/uploads/:id/abort",            post(uploads::abort))
        .route("/uploads/:session_id/chunks/:chunk_index", post(uploads::upload_chunk)
                                                            .layer(DefaultBodyLimit::max(state.settings.files.chunk_size as usize)))
        // Demo mode: prepare the caller's sample files (runs after authentication).
        .layer(middleware::from_fn_with_state(state.clone(), crate::services::demo::demo_seed))
        .layer(middleware::from_fn_with_state(state.clone(), require_auth))
        // Idempotence des écritures (rejeu offline sans duplication).
        .layer(middleware::from_fn_with_state(state.clone(), crate::middleware::idempotency::idempotency))
        .with_state(state.clone());

    // WebDAV protocol (Basic Auth inside the handler, no JWT middleware)
    let webdav_routes = Router::new()
        .route("/webdav",       axum::routing::any(webdav::webdav_dispatch))
        .route("/webdav/",      axum::routing::any(webdav::webdav_dispatch))
        .route("/webdav/*path", axum::routing::any(webdav::webdav_dispatch))
        .with_state(state.clone());

    // Routes publiques (partages par token + polices de la plateforme)
    let public = Router::new()
        .route("/share/:token",          get(public::get_share_info))
        .route("/share/:token/download", get(public::download_shared))
        .route("/fonts/css2",            get(fonts::css2))
        .route("/fonts/files/:id",       get(fonts::file))
        .with_state(state.clone());

    // IPC - accès inter-modules (protégé par X-Internal-Secret)
    let ipc_routes = Router::new()
        .route("/ipc/folders",                   post(ipc::create_folder))
        .route("/ipc/folders/ensure-path",        post(ipc::ensure_folder_path))
        .route("/ipc/folders/:uid/:id",           get(ipc::get_folder).delete(ipc::delete_folder))
        .route("/ipc/files",                      post(ipc::create_file).get(ipc::list_files))
        .route("/ipc/files/with-content",         post(ipc::create_file_with_content))
        .route("/ipc/files/:uid/:id",             get(ipc::get_file))
        .route("/ipc/files/:uid/:id/content",    get(ipc::get_file_content))
        .route("/ipc/files/:id",                  delete(ipc::delete_file))
        .route("/ipc/files/:id/move",             patch(ipc::move_file))
        .route("/ipc/files/:id/rename",           patch(ipc::rename_file))
        .route("/ipc/files/names",                post(ipc::file_names))
        .route("/ipc/files/:id/content",          put(ipc::update_file_content))
        .route("/ipc/files/:id/protect",          patch(ipc::set_file_protected))
        .route("/ipc/folders/:id/protect",        patch(ipc::set_folder_protected))
        // Résolveur canonique interne (sans session) pour les modules / jobs de fond.
        .route("/ipc/resolve/:uid/browse",        get(resolve::ipc_browse))
        .route("/ipc/resolve/:uid/file",          get(resolve::ipc_file))
        // Disk / database reconciliation (walks the whole storage tree, adds and removes
        // rows): an operator or core action, never a client one. It lives under `/ipc`
        // because the core proxy forwards every client request WITH this module's
        // internal secret: only the `/ipc` and `/internal` prefixes are refused to
        // clients by the proxy, so the secret alone would not have protected `/scan`.
        .route("/ipc/scan",                      post(scan::scan))
        .layer(middleware::from_fn_with_state(state.clone(), require_ipc_secret))
        .with_state(state.clone());

    // Health check (sans auth)
    let system = Router::new()
        .route("/health", get(health::health))
        .route("/demo",   get(crate::services::demo::info))
        .with_state(state);

    Router::new()
        .merge(system)
        .merge(public)
        .merge(webdav_routes)
        .merge(ipc_routes)
        .nest("/", authed)
        // Désactiver la limite globale de 2 Mo imposée par axum,
        // remplacée par des limites par route (upload, chunks).
        .layer(DefaultBodyLimit::disable())
        // Demo mode: refuse import-from-URL and remote storages. No-op otherwise.
        .layer(middleware::from_fn_with_state(demo_state, crate::services::demo::demo_guard))
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
}
