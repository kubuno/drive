# Changelog

All notable changes to **kubuno-drive** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this
project adheres to [Semantic Versioning](https://semver.org/). Entries are added under
`[Unreleased]` **as the change is made**; `_tools/release.sh` stamps them under the version
number at release time, and CI publishes that section as the GitHub Release notes.

## [Unreleased]

## [0.1.14] - 2026-12-10

### Added
- **Demo mode** (`KUBUNO_DEMO_MODE=1`, set by the core on a public demo). Importing a file from a URL, remote storage connections (WebDAV, SFTP, FTP, SMB, NFS, cloud drives) and the SMB share listing are refused with HTTP 403 ("Disabled in the demo"), semantic-search embeddings are switched off, the matching menu entries and the remote storage panel are hidden or replaced by a notice, and every user finds a small folder of fictional sample files (`Demo files`) on first access.

### Security
- Import from a URL now resolves the host name and refuses private, loopback, link-local, carrier-grade NAT and unique-local addresses (IPv4 and IPv6, including IPv4-mapped), checks every redirect hop the same way and connects only to the addresses it validated, so DNS rebinding or a public name pointing at a private address no longer bypasses the guard.

### Fixed
- `build_kbpkg.sh` no longer fails on Windows (Git Bash) with "Système non pris en charge : Windows_NT": the `OS` environment variable that Windows sets is now recognised (as are MINGW/MSYS/Cygwin `uname` values) and maps to the `windows` target.

## [0.1.13] - 2026-12-10

### Changed
- Visual Studio web projects (`.esproj`) now reference `Kubuno.Web.Sdk` 1.0.2, the version shipped with the Kubuno Visual Studio extension, which removes the MSB4240 conflicting-version warning when building a solution.
- Rust projects now build with `Kubuno.Rust.Sdk` 1.1.2, which fixes the workspace build arguments being passed to cargo as a single argument.
- Mobile app built on the Kubuno mobile crates 0.1.5-alpha.

### Added
- Mobile app: "Envoyer un fichier" opens the system file picker (several files), the viewer's save writes to the device (Downloads on Android, the Files sheet on iOS) and "copy link" uses the system clipboard, through the shared platform services. On Android the picker needs the Java glue (built by `mobile/android/build-apk.sh`).
- Mobile app (Rust): sign in with the shared Kubuno sign-in screens (or reopen the last session), browse your
  folders (list, breadcrumb, back, sort by name / date / size / type in either direction) and sign out from the
  account screen. The former Kotlin screens are being ported one feature at a time.

### Fixed
- Desktop: Building a desktop `.rsproj` with MSBuild / Visual Studio on Windows no longer fails with an output filename collision: a `desktop/Directory.Build.props` passes `--exclude` to the workspace-wide cargo build so the Linux and macOS entry points, which share the Windows binary name, are not compiled there.
- Mobile app: the lock file follows the shared mobile crates (builds and tests verified on host and Android).

- **Desktop: details pane dates and byte sizes.** The relative time is now parenthesised after the modified date ("… 14:34 (Il y a 14 secondes)") instead of running into it, and sizes use proper singular/plural ("1 octet", "2 octets") instead of "octet(s)".


### Changed
- Mobile app built on the Kubuno mobile crates 0.1.3-alpha: on Android the file / photo picker, the camera and notification taps now work.
- Desktop app built on kubuno-desktop 0.1.10-alpha: the ribbon's inline galleries now shrink before groups fold, and colour glyphs are drawn by the shared renderer. The splash screen is centred on the screen.
- Mobile client now depends on core's mobile crates through the published `mobile-v0.1.2-alpha` tag, so the repository builds on its own.
- **Desktop: the framework is updated to `desktop-v0.1.7-alpha`, the portable desktop framework.** The
  desktop app now builds against the released portable framework (shared `desktop/common` crates, Canvas v2
  paint types, raster renderer). No visible change on Windows.
- **Desktop: the Drive app now draws through Kubuno's portable graphics API.** The desktop app's painter
  and all of its views were moved off the Windows-only Direct2D/DirectWrite types onto the framework's
  portable colour, text-format and image types (Canvas v2). On Windows the app looks and behaves exactly
  as before - it still renders with Direct2D under the hood, converting at that single boundary - so this
  is invisible groundwork: it lets the very same desktop app compile and render identically on Linux and
  macOS once the portable framework ships.
- **The mobile app moves to Kubuno views (Rust), laid out like the desktop app.** `mobile/` is now a Cargo
  workspace: `common/kubuno-drive-mobile-common` (the app's `.kbview` screens, edited in Visual Studio),
  `android/kubuno-drive-mobile-android` (the APK - package `com.kubuno.drive`, launcher icon = the module's web logo)
  and `ios/kubuno-drive-mobile-ios`, shown in the Visual Studio solution under `Mobile/Common`, `Mobile/Android` and
  `Mobile/iOS`. The screens used to live inside the core's mobile renderer; they are now the module's own, rendered
  and run by the shared Kubuno mobile renderer and Android / iOS shells of the core. The previous Drive
  Kotlin/Jetpack Compose app is retired from `mobile/` - it stays in the git history as the functional reference for
  migrating the app's behaviour (data, server calls), which is still to come. The `mobile` workflow builds the new
  APK with cargo-apk.
- **Desktop framework updated to `desktop-v0.1.5-alpha`: the Drive desktop app uses less memory.** On top of the
  app's own bounded icon/thumbnail cache below, the framework now bounds its own Direct2D image and icon caches and
  shares one HTTP client across all accounts instead of building a new TLS stack per sign-in.
- **The desktop app bounds its icon and thumbnail cache (RAM).** The Direct2D cache of shell icons and content
  thumbnails (image/PDF previews) grew without limit - browsing thousands of images could retain hundreds of
  megabytes of preview bitmaps for the whole window lifetime. It now has a resident-byte budget (128 MB) with
  least-recently-used eviction (the entries you are still looking at are kept; the ones scrolled far away are
  dropped), so memory stays bounded however long and however far you browse.
- **Drive views compose their own controls natively.** Where a `.kbview` view previously hosted one of its own
  user controls through a React bridge, it now uses it directly as a typed element - the search results list and
  the image-search results use `<SearchResultRow File="…" OnOpen="…"/>`, the details panel uses `<TagDots>`, the
  toolbar uses `<DriveBreadcrumb>`, and the content grid uses `<DriveEmptyState>`, `<TrashStatsBanner>` and
  `<SortFilterBar>`. Behaviour is unchanged; properties and events are now type-checked at build time. (Requires
  the WV-7 `@kubuno/views-compiler`.)
- **Desktop: emoji in colour.** Desktop app built on kubuno-desktop 0.1.8-alpha: emoji are drawn in colour.

### Added
- **Mobile app**: the Kubuno Drive Android app now lives in this repository under `mobile/` (moved from the `kubuno/mobile` repository with its history). It builds on its own against the shared Kubuno mobile libraries published from the core (`com.kubuno.mobile:*`), and a `mobile-v<version>` tag releases its APK (workflow `mobile.yml`).

- **One set of name rules for every Drive client** (`kubuno-drive-core`, in `common/core`): the verdict on a file or
  folder name for the server, Windows, macOS, Linux or all of them at once (empty, `.`/`..`, separators, NUL, control
  characters, `< > : " | ? *`, trailing dot or space, `CON`/`NUL`/`COM1`… device names, 255 bytes), the case and
  Unicode comparison key, the `name (2).ext` numbering and the conflict-copy name. It does no I/O, so the server, the
  desktop app and later the mobile apps share it; the conformance vectors in `common/vectors/names` (verdicts,
  numbering, comparison keys, conflict copies) hold any other implementation (web, Android) to the same answers. The
  server now checks folder and file names and numbers duplicates (`report (2).pdf`) with it.
- **Desktop: `--sample`** opens a small fixed folder (`Kubuno Drive sample`), created on first use under
  `KUBUNO_SANDBOX_DIR` when a sandbox is set, else in the temporary folder, for tests and screenshots.
- **`mobile/`** is reserved for the mobile apps, organised like the desktop app (`common`, `android`, `ios`).
- **The Windows desktop app joins this repository**: Kubuno Drive for Windows (`drive.exe`, the Rust port of Files)
  and its engine crates (`kubuno-drive-desktop`, `-app-storage`, `-core-storage`, `-localization`) moved here from
  `kubuno/desktop` with their history, under `desktop/` (see below for its split into `desktop/common` and the OS folders),
  keeping their MIT licence (`desktop/LICENSE-MIT` credits the Files Community). The app
  builds on its own from this repository - the Kubuno desktop framework, including the painting surface ported from
  Files, comes from `kubuno/desktop` by the git tag `desktop-v0.1.0-alpha` and is linked statically - has its own CI
  workflow (`desktop.yml`, Windows) and appears in `Kubuno.Drive.slnx` under **Desktop** (`Kubuno.Drive.Desktop` and its
  engine crates). The app itself is unchanged for users.

### Changed

- **`.kbview` views use the published WV-7 compiler.** The `@kubuno/views-compiler` floor moves to `^0.1.6`, the
  release in which a `.kbcontrol` user control becomes a native, typed element (its `x:Props` fields become bindable
  properties and events) and can host child elements when its props declare a `children` slot. Existing views
  compile unchanged; new views can compose user controls natively instead of through a React host hole.

- **Android: the Kubuno logo is the current mark.** The app's copy of the `ic_kubuno_logo` drawable shows the
  six aperture blades around the cube instead of the old "K" monogram, as a single-colour vector tinted by the
  app, identical to the shared one in `com.kubuno.mobile:core-ui`.

- **Kubuno Drive desktop takes the Kubuno Desktop framework from the core repository**: the framework and common crates now come from `git = "https://github.com/kubuno/core"`, tag `desktop-v0.1.1-alpha` (Kubuno Desktop moved into the core repository, under `desktop/`; the former `kubuno/desktop` repository is retired). Nothing changes in the app.
- **The repository is organised by platform**: `server/` holds the Rust server (its `Cargo.toml`, `src/`,
  `migrations/`, tests and fonts), `web/` the web frontend (formerly `frontend/`, moved with its history), `common/` the code every client shares (`common/core`, `common/vectors`); the
  module manifest, `build_kbpkg.sh`, the README, this changelog and the licence stay at the root. The `.kbpkg` is built
  the same way and keeps the same layout (`build_kbpkg.sh` finds the server in `server/` and still accepts the older
  layout), the CI workflows build from the new folders, and `kubuno-drive` (the client crate other modules take by git
  tag) is found in `server/` by Cargo.
- **The desktop app is one portable app plus its Windows overrides**: `desktop/` is a single Cargo workspace;
  `desktop/common` holds the complete app that no system does differently (the listed item and folder listing, the
  settings and their store, layouts, sort and grouping, date formatting, file operation history, localisation,
  storage abstractions, start-up and command line) with its platform extension points (`FileSystem`, `Shell`,
  `Culture`, `Locale`, `UiHost`: traits with portable defaults), and it builds and runs on Windows, Linux and macOS;
  `desktop/windows` holds only what Windows does differently (the Win32 window painted with Direct2D, the shell and
  storage services, the Windows implementations of the extension points) and `drive.exe`, a few-line entry point
  that registers them. `desktop/linux` and `desktop/macos` start the portable app with a text listing until the
  desktop framework renders there. The Windows app looks and behaves as before; `desktop/README.md` lists what still
  depends on Windows and why. The CI tests the portable app on Linux and macOS and checks it for the other targets.
- **Desktop: new and copied items are numbered like on the server** (`name (2).ext`, a folder `name (2)` even when
  its name has a dot), and bulk renames compare names ignoring case and Unicode normalisation, through
  `kubuno-drive-core`.
- **Renaming a file accepts names up to 255 bytes** (was 1000), like an uploaded file's name and every file system's.
- **The Drive screens are sorted into views and user controls, like the desktop apps.** A page the router shows
  (my files, settings, storage), a viewer window or a dialog is a view (`.kbview`); a piece placed inside another
  screen - the toolbar, the file grid, search results and their rows, the badges, the sidebar tree, the filter and
  mini panels, the tag dots - is a user control (`.kbcontrol`) with its properties and events. The frontend source is
  grouped by role: `views/`, `dialogs/`, `pages/` (the pieces one screen places), `controls/` (the pieces several
  place), `model/` (stores), `services/` (API clients, preview and menu services), the fonts browser in `fonts/` and
  the Drive page's parts in `drive-app/`. The breadcrumb and the empty state became `DriveBreadcrumb` and
  `DriveEmptyState` (their names were host elements'). In Visual Studio each view or user control holds its
  code-behind and React parts (`frontend/.filenesting.json`). Nothing changes on screen; it needs a core whose views runtime
  renders a converted user control without a box of its own (core `[Unreleased]`).

- **The Drive screens can be edited in the Visual Studio designer**: the Drive page, its toolbar, breadcrumb, file grid, sort and filter bar, search results (files and images), empty states, lock and version badges, the video player overlay, the « Import from a URL », duplicates and storage overview dialogs, the advanced share dialog and the details panel are views (`.kbview` + code-behind, converted with `@kubuno/views-migrate`). The Drive page (my files, home, starred, shared, recent, trash, search results) and the « Import from a URL » dialog were checked identical to the previous screens (pixels, text, accessibility tree and keyboard order; light and dark, French, English and Arabic, desktop and phone). The file explorer itself (`StorageExplorer` of `@kubuno/drive`), the cards and rows of files and folders, the context menu, the viewers and the remaining dialogs stay React for now. The bundle declares the views format it was compiled for (`viewsAbi`).
- **More Drive screens are views**: the Drive settings page (preferences, WebDAV, about), the storage page, the search filter panel, the sidebar tree, the storage gauge in the top bar, the trash summary, the side-panel mini view, the Drive tab of the image picker, the archive browser, the 3D viewer, the image editing dialog, the labels dialog, badges and information section, the fonts pages (search bar, specimen, selection) and the breadcrumb and tree of the open / save / folder dialogs. Every Drive view was converted again from its original screen with `@kubuno/views-migrate` 0.1.1. All of them, and the screens converted earlier but not checked yet (duplicates, storage overview, advanced sharing, the video player, image search results), were checked identical to the previous screens (pixels, text, accessibility tree and keyboard order; light and dark, French, English and Arabic, desktop and phone).
- **The views open in the Visual Studio designer with their code-behind**: `kubuno.views.json` names the module's design setup (`index.css`, `i18n.ts`) for the module design page of `@kubuno/host-runtime`.
- **Every Drive view converted again with `@kubuno/views-migrate` 0.1.2, with no hand corrections left**: texts made of
  several parts (« 71 KB / 10 GB », « 3 éléments dans l'archive ») keep one text node per part as before, the
  checkboxes of the image editing dialog keep their label around them, and the labels dialog's name field gets its
  spacing from the host's views runtime (core with `@kubuno/views` 0.1.4). Checked identical to the original screens
  again (pixels, text, accessibility tree and keyboard order; light and dark, French, English and Arabic, desktop and
  phone).
- Requires `@kubuno/ui` 0.1.16, `@kubuno/views` 0.1.3 and `@kubuno/views-compiler` 0.1.2 at build time.

### Fixed

- **Texts with a default value show again in the views** (« Réglages », « Images similaires à … », « Page n / N »): the default texts of keys missing from the translation catalogue are now part of the catalogue itself (`src/i18n.data.json`, fallback language) instead of showing the key.
- **`build_kbpkg.sh` packs on Windows without `zip` or 7-Zip**: the PowerShell fallback received Git Bash paths and wrote a `.zip` with backslash entry names; it now writes the `.kbpkg` itself with `/` separators.

## [0.1.12] - 2026-10-05

### Changed

- **Visual Studio solution versioned with the repository** (`Kubuno.Drive.slnx`, generated by vskubuno, the naming of
  every Kubuno repository): the server is the project `Kubuno.Drive.Server`, the frontend `Kubuno.Drive.Web`, in
  the solution folders Server, Libraries and Frontend, with the shared launch profile "Drive (Kubuno Core + browser)".
  The crate and npm names do not change.

### Fixed

- **Files kept on the server's local storage are found again on Windows and under symlinked storage
  roots** (shared storage layer updated to kubuno-storage 0.1.2).
- **MariaDB and Oracle MySQL installs use the migrations written for them.** The module now runs its `mysql-mariadb` or `mysql-oracle` migration set when the database is MariaDB or Oracle MySQL, instead of the generic MySQL set.
- **Drive starts on MySQL and MariaDB again.** Migration 2 ("one live file per
  name and folder") declared its uniqueness key as a `STORED` generated column
  over `folder_id`, whose foreign key is `ON DELETE SET NULL`; both servers refuse
  that (MySQL 8 with error 1215, MariaDB with error 1901), so the module stopped
  at start-up. Each server now runs a variant of that migration
  (`migrations/mysql-oracle/`, `migrations/mysql-mariadb/`) that declares the
  column `VIRTUAL` - same key, same unique index, same rule. The variants are
  recorded under the original checksum, so nothing changes for a database that
  already applied the migration. If an earlier start failed on it, delete the
  failed row once (`DELETE FROM drive._sqlx_migrations WHERE version = 2 AND
  success = 0`) and restart.

- **Database migrations keep the same checksum on every OS.** The repository now
  pins line endings to LF (`.gitattributes`), so a checkout on Windows no longer
  turns SQL migrations, scripts, manifests or sources into CRLF. A database
  migrated by a Linux build is therefore no longer refused by a Windows or macOS
  build of the same version because its migration checksums differ.

- **Merging two folders keeps the trashed files of the merged folder.** Moving
  or renaming a folder onto a same-named one (with "merge") used to drop the
  source folder's trashed files; they now move into the destination and stay in
  the trash, restorable, without overwriting anything there.
- **Restoring a file whose name is now taken keeps both files.** The restored
  file comes back under a unique name (`report (2).pdf`) next to the file that
  took its name.
- **Storage quota is charged back exactly once when files are deleted for
  good.** Emptying the trash freed nothing from the quota, and the automatic
  trash clean-up and permanent deletes left the space used by version history
  counted forever. File and version sizes are now released together, once, and
  the version history's stored copies are removed too. On SQLite installations
  the quota counter was not updated at all; it now is.
- **Renaming or moving a folder keeps every file pointing at its contents**,
  including files stored under a different name on disk; if the database step
  fails, the folder is moved back on disk.
- **No more duplicate copies of the same file.** Two saves of a new document
  arriving together (office drafts, Flow, App, PaintSharp files), or a save
  racing the disk scan, could each create a file with the same name in the same
  folder, often over one stored copy. A folder can now hold only one live file
  per name: a concurrent overwrite updates that file, a concurrent upload gets a
  numbered name, and the disk scan skips names already in use. Existing
  duplicates are merged on upgrade: the most recently saved copy is kept, the
  others' version history, shares, comments, tags, activity and star move to it,
  and a duplicate with different contents becomes a version of the kept file -
  nothing is deleted. `drive:fsck` lists any that remain (`--merge-duplicates`).
- **Module file registration with "overwrite" no longer deletes the contents it
  registers.** Re-registering a file at the location just written deleted the
  previous record and, with it, those very bytes; the record is now updated in
  place.
- **Drive builds from a clean checkout again.** The lockfile pinned two shared
  crates (`kubuno-modauth`, `kubuno-storage`) to commits that no longer exist on
  GitHub after their tags were moved, so a fresh `cargo build` could not fetch
  them. The lockfile now points at the commits the tags currently resolve to.
- **Drive is fully translated again.** English (and other non-French) users saw a
  French "Mon Drive" page title and a French "Deux volets" entry, because the
  title used a translation key that existed in no language and the two-pane view
  had no translations at all. Both are now translated in every supported
  language.


### Added

- **Downloads answer byte-range requests** (`206 Partial Content`, `Accept-Ranges: bytes`), so a video
  or an audio file can be sought without downloading it again, and a PDF viewer can fetch only the pages
  it shows.
- **Drive now runs on PostgreSQL, MySQL/MariaDB or SQLite.** The database engine
  is an administrator's choice, set in configuration (`[database] engine`) and
  read at start-up; the same build connects to whichever is named. SQLite needs
  no server at all, which turns a single-machine or evaluation install into a
  one-line affair. Existing PostgreSQL instances keep working unchanged.
- **Open Drive in Visual Studio.** The repository now ships a ready-made solution
  (`Kubuno.Drive.slnx`) with the server and frontend projects and a launch profile
  that starts both, so contributors can build and debug Drive from Visual Studio
  without generating the solution first. Per-machine files (`obj/`, `.vs/`, user
  settings, the local SDK feed) stay out of version control.
- **`drive:fsck` maintenance command.** `kubuno-drive drive:fsck` lists the
  files and versions whose contents are missing from storage and the files that
  share one stored copy, account by account (`--owner`, `--json`). It changes
  nothing unless asked: `--split-shared` gives each file its own copy, and
  `--trash-missing` moves files whose contents are gone to the trash, where
  their owner can see them. It exits with code 2 when it finds a problem.

### Changed

- **File search reworked to behave identically on every database.** A file's
  name and extracted text are reduced to their word stems (with accents folded)
  when the file is indexed, and a query is matched the same way, so a search
  returns the same results and the same ranking whichever engine backs the
  instance. Approximate "typo" matching on names is no longer offered.

### Security

- **The storage rescan is no longer reachable without authentication.** The
  maintenance route that re-synchronises files on disk with the database (adding
  and removing entries) could be triggered by anyone, including through the
  public API. It now requires the module's internal secret and is refused to
  clients. Internal calls are compared in constant time and refused when the
  module has no internal secret configured.

- **Thumbnails, previews, the video and audio players, downloads (files, archive members, fonts) and the
  image editor no longer rely on the access-token cookie the web client used to keep readable by page
  scripts.** They load with short-lived signed tickets bound to your session and to the exact file.
  Saving from the image editor now uses your session instead of a token read from local storage.
  Requires a Kubuno core that issues signed tickets (`POST /api/v1/auth/tickets`) and `@kubuno/sdk` with the signed-URL helpers.
- **Deleting a folder for good no longer leaves broken files behind or destroys
  other files' contents.** A permanent folder delete (Shift+Delete, deleting from
  the trash, the WebDAV `DELETE`, the module and admin APIs) moved the folder's
  files to the root of the drive while wiping the folder's directory on disk, so
  those files showed up at the root with their contents gone, and any other file
  whose bytes happened to live in that directory lost them too. The whole folder
  is now deleted consistently - subfolders, files (trashed ones included),
  version history and thumbnails - and the bytes are only removed after the
  database change is committed and only when no remaining file still uses them.
- **Emptying the trash, or deleting a trashed file for good, no longer erases a
  live file with the same name.** A file uploaded under the name of a trashed
  file in the same folder shares its storage location; purging the trashed copy
  deleted the live file's contents. Shared contents are now kept.
- **A new file no longer takes over the contents of a trashed file with the same
  name.** Uploading, creating, renaming, moving, copying or restoring a file
  under the name of a trashed file in the same folder wrote over the trashed
  file's contents, so restoring it brought back the wrong data. Every file now
  gets a storage location that no other file or version uses; the name shown in
  Drive is unchanged.
- **File and folder names can no longer escape their folder.** A rename to a
  name such as `../../other.txt`, or a folder name containing `\` (a path
  separator on Windows), could place bytes outside the folder, or even outside
  the account's own storage. Such names are now refused.
- **Security fixes from the shared database layer (kubuno-db 0.9.0).** The
  database password can no longer appear in a log through the debug output of
  the database settings. A search now keeps at most 16 distinct words (set for the
  whole instance by the core's `[search] max_terms`), so a single request can
  no longer overload the database.

- **PDF and XML readers updated to patched releases.** The PDF text extractor
  could be made to overflow the stack by deeply nested objects
  (RUSTSEC-2026-0187), and the XML reader could be driven into quadratic time or
  unbounded memory by a crafted document (RUSTSEC-2026-0194, RUSTSEC-2026-0195).
  Both parse files that users upload.
- **Database driver updated past an unfixable advisory.** The previous line
  pulled in an RSA implementation vulnerable to a timing side-channel
  (RUSTSEC-2023-0071) for which no fix will ever exist. The new line does not
  depend on it at all. An unsoundness in the event-listener it relies on
  (RUSTSEC-2026-0221) is closed at the same time.
- **Input validation library updated.** The version in use carried
  RUSTSEC-2024-0421 through its domain-name parser, which accepted Punycode
  labels that decode to plain ASCII - a mismatch an attacker can use to make two
  different names look like one.

## [0.1.11] - 2026-09-18

### Security

- **HTTP/2 layer updated to a patched release.** `h2` moves from 0.4.15 to
  0.4.19, closing a denial of service through unbounded empty DATA frames
  (RUSTSEC-2026-0258).
- **Error library updated to a patched release.** `anyhow` moves from 1.0.102
  to 1.0.104, closing an unsoundness in `Error::downcast_mut()`
  (RUSTSEC-2026-0190).
- **TLS library updated to a patched release.** The pinned `rustls` carried
  RUSTSEC-2026-0285 (medium). Every outbound HTTPS connection goes through it.

## [0.1.10] - 2026-09-18

### Changed

- **This module now installs as a Kubuno package (`.kbpkg`) only.** Its system
  packages (Debian/RPM and the Windows and macOS installers) are no longer
  built: the module is distributed as one `.kbpkg` per platform (Linux, Windows,
  macOS) that the Kubuno server installs itself - from the admin console, or
  offline with `kubuno modules:install <file>.kbpkg`.
- **The storage client now reaches the files service through the core, not
  directly.** Editor modules (documents, notes, and the like) talk to file
  storage through this crate's `FilesClient`. It used to call the files module
  on its own port; on a deployment where each module holds only its own derived
  secret, that direct call is rejected and file operations fail. The client now
  sends every request to the core, which authenticates the caller and forwards
  it to the files service on their behalf. Callers pass the core's URL when they
  build the client instead of the files service's URL; nothing else about how
  they use it changes. This also works unchanged on single-secret deployments.


- **Dates are formatted by the platform now, not by a library.** `date-fns` is
  gone from this module: the shared SDK exposes helpers built on `Intl`, which is
  localised for every language we ship and needs no locale bundle loaded. Call
  sites say what a date is FOR - `formatDate(d, 'date')` - and the platform
  decides how to write it, so a reader in Japanese no longer gets a French
  layout. Machine formats (keys, `<input type="date">` values) go through
  `toISODate` and friends, built from local calendar fields so the day cannot
  shift near midnight.
- **Class names are composed by `cn()` from `@ui`**, replacing `clsx`. One less
  dependency for a dozen lines of finished logic; call sites are unchanged.
- **The RPM package now names the same maintainer as the Debian one.** Its
  changelog entry used a placeholder address on a domain the project does not
  use; it now matches the maintainer of the `.deb`, on the project's own domain.
  Nothing about what the package installs changes.

- **The package maintainer address moved to the project's own domain.** The
  Debian package's `Maintainer` field now uses an address on the project's own
  domain. Nothing about what the package installs changes.

- **Security reports now go to an address on the project's own domain.** The
  address published in `SECURITY.md` moved to that domain; the previous one is
  retired. Reporting through GitHub Security Advisories is unaffected.

- **The README now opens with the module's logo.** The public README on
  GitHub now shows the module's designer logo (the same PNG shown as the
  browser tab icon and in the applications menu) at the top of the page - the
  repository landing now matches the icon a signed-in user sees inside the
  platform. The image ships in-repo, under `.github/logo.png`, so it renders
  even when the repo is browsed offline.

- **New Drive logo** - a blue isometric stack of platters with a white top
  face and gold tabs, used as the browser-tab icon and in the applications
  menu. It is now raster (PNG) designer artwork.

- **Classic window-caption glyphs on the floating audio player.** Expand is a
  plain square and reduce two overlapping squares, instead of diagonal double
  arrows.

- **The advanced-search panel and the search bar now stay in sync both ways.**
  Opening the panel pre-fills the "Contains the words" field with the bar's
  current text, and editing that field rewrites the bar's text live (running
  the search as you type, exactly like typing in the bar). Drive's search is
  plain free text - the other panel fields (type, owner, location, dates…) are
  structured filters with no text representation, so they intentionally stay
  panel-only. "Reset" now also clears the search bar's text.

### Fixed

- **Folders whose stored path drifted from their name are repaired on start.**
  A folder's path is stored, not recomputed on read, and the rename that keeps
  it current refuses protected folders - so a protected folder renamed by a raw
  database write (as happened to an application's own protected folder during an
  earlier rename) kept a path from its old name. Two folders could then claim the
  same local path, and desktop sync clients would materialise neither, leaving
  files that were present on the server missing on the machine. The drive now
  reconciles these paths at startup: it recomputes each folder's path from its
  parent and its name and relocates the folder's files one by one, never as a
  whole directory, so a file that a neighbouring folder happens to share on disk
  is left untouched; where two records point at the very same stored file the
  content is copied rather than moved, so neither record breaks. When a folder is
  moved off a path it had been sharing, the neighbour that legitimately keeps that
  path is re-published as well, so a client that had collapsed the two onto one
  local location restores the neighbour's files instead of losing them. The pass
  is a no-op on healthy instances and its corrections flow to clients on their
  next sync, so the missing files reappear without any manual step.

## [0.1.9] - 2026-08-26


### Fixed


- **The interface builds against the published type surface again.** Drive reads
  `is_protected` on the files the platform ships, a field the published
  `@kubuno/drive` did not declare - so a clean install failed to typecheck while a
  developer's machine, holding an older copy, did not. The package now declares
  it, and the lockfile takes that version.
- **A withdrawn dependency is no longer used.** A crate deep in the tree
  (`spin` 0.9.8, pulled in through the HTTP stack) was yanked by its authors.
  No vulnerability was announced, but a withdrawn crate has no business in a
  release; the lockfile now takes the version that replaced it.
## [0.1.8] - 2026-08-26



### Fixed

- **The quality gate rejected the font-name reader.** A lint introduced with a
  newer Rust compiler refused reading UTF-16 name records two bytes at a time
  through `chunks_exact`; the pair is now read as a fixed-size array, which says
  the same thing without indexing.
### Fixed

- **The package could not be built where `zip` is absent.** The Windows job of
  the continuous integration has no `zip`, so the Windows package was simply lost
  the first time it was attempted - a script failure, not a build failure. The
  builder now falls back to 7-Zip, then to PowerShell.
## [0.1.7] - 2026-08-26



### Added

- **Drive now also ships a `.kbpkg`** - the single package format a Kubuno
  server installs by itself, identical on every system. It carries the same
  binary, interface and manifest as the `.deb`, arranged the way the server
  expects to find a module on disk, plus a `SHA256SUMS` so an offline copy can
  be checked without the catalogue. Nothing changes for existing installations:
  the system packages are still published, and a catalogue that sees both simply
  prefers the new one. Drive is the pilot for this format; the other modules
  follow once it has proven itself.
### Fixed

- **A built package could be thrown away instead of published.** The job that
  attaches a package to the release waited ten minutes for another workflow to
  create that release, then gave up with "release never appeared - build.yml
  likely failed". The diagnosis was wrong: on a repository whose `.deb` takes
  longer than ten minutes to build, the release simply did not exist yet, and a
  package that had built perfectly was discarded. Four modules reached v0.1.6
  with packages missing for some systems because of it. The job now creates the
  release itself when it is missing, so it no longer depends on another workflow
  finishing first.
### Added

- **Security policy and CI quality gate.** A `SECURITY.md` documents how to
  report vulnerabilities, and a CI workflow enforces `clippy -D warnings`, a
  dependency-vulnerability audit (`cargo audit`) and the frontend typecheck/tests.

### Security

- **Drive now authenticates proxied requests from a signed token instead of
  trusting plain headers.** User routes require a valid `X-Kubuno-Auth` token
  minted by the core with this module's internal secret (see `kubuno-modauth`),
  rather than reading `X-Kubuno-User-*` headers at face value - which any process
  reaching Drive's loopback port could otherwise forge to act as any user.

### Changed

- **Pill-shaped buttons are gone from the interface.** Filter chips, view
  segments, tab selectors and action buttons that were drawn as pills now use the
  same 4 px corner radius as every other button - the shape set them apart for no
  reason other than habit. Round buttons that hold a lone icon, avatars, status
  dots and non-clickable badges keep their shape: a circle around a single glyph
  is not a pill.

- **Plus Jakarta Sans is shipped with the module** (roman and italic, SIL Open
  Font License), seeded into `System/Fonts` like the other platform faces and
  served by the css2 endpoint, so documents can use it. Outfit stays available.

- **Outfit replaces the Google Sans families in the shipped font library.** The
  module embedded nine Google font files (~26 MB of the 30 MB it carried) and
  seeded them into `System/Fonts`. They are gone: the embedded set is now Outfit
  (SIL Open Font License, one variable file) plus the openly licensed families
  already there - Roboto, Roboto Flex, Inter, DM Mono. The module's font assets
  drop from 30 MB to 4.9 MB.
- **Fonts the module no longer ships are actively removed at startup.** Seeding
  never deleted anything, and what it installed is `is_protected`, which the API
  refuses to remove - so a retired face would have kept being served for ever.
  The seed now un-protects and deletes the faces it has dropped, then installs
  the current set.

- **Opening Drive now lands on "Accueil"** instead of My Drive. The app's launch
  target is its Home hub (`/drive/home`); My Drive stays at `/drive`, reachable
  from the sidebar and by every existing folder link.
- **Home screen reworked to stop echoing "Recent".** Its file section no longer
  replays the opened-file journal; it now surfaces a curated blend - files you
  recently **modified**, starred files, and files recently shared with you -
  distinct from Recent. Folders and files render through the shared explorer, so
  their cards, view modes, sort bar and context menu are identical to every other
  Drive view, and the page now uses the full width. The in-page search box was
  removed (the header search already covers it); the quick filter chips stay.

## [0.1.6] - 2026-08-19

### Added

- **"Home" landing screen.** A new **Accueil** entry tops the sidebar (above
  "My Drive") and opens a welcome page in the spirit of the major cloud drives:
  a centered "Welcome to Drive" banner, a wide search box, quick filter chips
  (Type / Owner / Modified date / Location), a **Suggested folders** row (the
  folders you recently worked in) and a **Suggested files** grid (recently
  opened items, with a list/grid toggle and a "See more" link). Typing a query
  jumps straight to the results; a chip narrows the whole drive; a card opens
  the file in its app or preview, or the folder in the explorer. On phones it
  keeps the existing tabbed home.
- **Remote mounts can be edited.** A pencil on each mount opens its settings:
  everything but the secrets comes back filled in, and a password left blank
  keeps the stored one - correcting a host no longer means retyping credentials.
- **"List the server's shares"** in the SMB form. It asks the server and shows
  each share's real name beside its description, which is the distinction that
  makes a mount work: a share called `backups` may be described as
  "Nightly Backups", and entering the description fails with "share not found".
- **Platform fonts shipped with the module**: 20 open-licensed font files (Google Sans
  Text, Google Sans, Roboto, Google Sans Flex, Roboto Flex, Inter, DM Mono - variable
  where a variable release exists) are embedded in the binary and seeded into
  `System/Fonts` at startup, marked protected: they cannot be deleted, administrators
  included. The seed is idempotent and refreshes a seeded file **in place** when the
  embedded binary changed (protected files cannot be replaced through the API, so
  corrections can only arrive this way).
- **Self-hosted font endpoints**: `GET /fonts/css2?family=…&display=swap`
  generates `@font-face` rules from the actual binaries in `System/Fonts` (family,
  weight and stretch ranges read from their `name`/`fvar`/`OS-2` tables, cached), and
  `GET /fonts/files/:id` serves the bytes with ETag/304 and day-long caching. Both are
  unauthenticated on purpose - stylesheet fetches carry no credentials and the surface
  only exposes the shared fonts directory. Any font an administrator drops into
  `System/Fonts` becomes servable the same way.
- Fonts explorer: protected fonts show a **"Police système" chip** and never offer
  deletion; the embed page now leads with a `<link>`/`@import` to the instance's own
  css2 endpoint, the raw `@font-face` rules remaining as an alternative.
- A **mini-panel for the shell's right rail**: recent and starred files, to reach a
  document without leaving what you are writing.

### Changed

- **New Drive logo.**
- **Remote storage panel**: a floating window instead of a full-height drawer,
  so the files being worked on stay visible behind it. It also opens from every
  Drive screen now - from a remote mount it used to set nothing on screen until
  you navigated back to My Drive.
- **Provider icons** are the official brand marks (Nextcloud, ownCloud, Google
  Drive, Dropbox, Windows) in their own colours, instead of emoji that showed
  the same cloud for Nextcloud and ownCloud. Protocols without a brand (WebDAV,
  SFTP, FTP, NFS) keep a neutral glyph.
- **Search view**: twice as much space between tiles in the icon views, matching
  the main explorer.
- Selection tick badges no longer sit on file and folder cards.
- The fonts search bar follows the new default background (`#e9eef6`).
- The dual-pane explorer's splitter is a 5px hairline with a grip pill on hover, like
  every other resize handle.
- Default application background token aligned with the core (`--body-bg` `#f8fafd`). Only
  visible when the module runs standalone: inside the shell the active theme sets it.
- Search bar background now comes from the `--color-search-bg` token (unified at `#e9eef6`)
  rather than a hard-coded colour.
- New `--color-viewer-backdrop` token for the full-screen preview backdrop.

### Fixed

- **A broken mount advertised itself as "Connected".** Its real state and the
  reason are now shown on the mount, and browsing it explains what to do rather
  than failing silently.


- The Fonts view's toolbar (search, sort, selection bag) had
  become unreachable behind the header's magnifying-glass search mode; it is pinned
  inline again.

[Unreleased]: https://github.com/kubuno/drive/compare/v0.1.14...HEAD
[0.1.14]: https://github.com/kubuno/drive/releases/tag/v0.1.14
[0.1.13]: https://github.com/kubuno/drive/releases/tag/v0.1.13
[0.1.12]: https://github.com/kubuno/drive/releases/tag/v0.1.12
[0.1.11]: https://github.com/kubuno/drive/releases/tag/v0.1.11
[0.1.10]: https://github.com/kubuno/drive/releases/tag/v0.1.10
[0.1.9]: https://github.com/kubuno/drive/releases/tag/v0.1.9
[0.1.8]: https://github.com/kubuno/drive/releases/tag/v0.1.8
[0.1.7]: https://github.com/kubuno/drive/releases/tag/v0.1.7
[0.1.6]: https://github.com/kubuno/drive/releases/tag/v0.1.6
