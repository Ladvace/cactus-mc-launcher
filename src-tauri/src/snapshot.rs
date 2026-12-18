//! Instance snapshots — portable export/import of an instance's full setup
//! (loader, content references, and config overrides). This is the local,
//! backend-free foundation of the streamer share feature: a snapshot is exactly
//! what a hosted profile will later store and serve.
//!
//! Format `.cactuspack` (a zip):
//!
//! - `index.json` — loader + content refs (source/project/version) for BOTH
//!   Modrinth and CurseForge, so mixed packs survive.
//! - `overrides/…` — bundled config files (options.txt, keybinds, config/…).
//!
//! Mods themselves are references, not files — the importer resolves and
//! downloads them through the shared, deduplicated content cache.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::content::{self, ContentItem};
use crate::error::{AppError, Result};
use crate::instance::store::InstanceStore;
use crate::instance::{Instance, InstanceKind, ModLoader};
use crate::launch::download::DownloadTask;
use crate::paths::{self, safe_rel};
use crate::sources::Source;

const FORMAT_VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotContent {
    pub source: String,
    pub project_type: String,
    pub project_id: Option<String>,
    pub version_id: String,
    pub file_name: String,
    pub title: String,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotIndex {
    pub format_version: u32,
    pub name: String,
    pub mc_version: String,
    pub loader: String,
    pub loader_version: Option<String>,
    pub content: Vec<SnapshotContent>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub instance: Instance,
    pub installed: usize,
    /// Titles of content that couldn't be resolved/downloaded (e.g. CurseForge
    /// distribution opt-outs).
    pub skipped: Vec<String>,
}

fn loader_str(loader: ModLoader) -> &'static str {
    match loader {
        ModLoader::Vanilla => "vanilla",
        ModLoader::Fabric => "fabric",
        ModLoader::Quilt => "quilt",
        ModLoader::Forge => "forge",
        ModLoader::NeoForge => "neoforge",
    }
}

fn parse_loader(text: &str) -> ModLoader {
    match text {
        "fabric" => ModLoader::Fabric,
        "quilt" => ModLoader::Quilt,
        "forge" => ModLoader::Forge,
        "neoforge" => ModLoader::NeoForge,
        _ => ModLoader::Vanilla,
    }
}

fn parse_source(text: &str) -> Source {
    match text {
        "curseforge" => Source::CurseForge,
        _ => Source::Modrinth,
    }
}

fn sanitize(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| if ch.is_alphanumeric() { ch } else { '-' })
        .collect();
    let trimmed = cleaned.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "setup".into()
    } else {
        trimmed.to_lowercase()
    }
}

fn emit(app: &AppHandle, phase: &str, current: usize, total: usize) {
    let _ = app.emit(
        "snapshot-progress",
        serde_json::json!({ "phase": phase, "current": current, "total": total }),
    );
}

fn override_files(game_dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for file_name in ["options.txt", "optionsshaders.txt", "servers.dat"] {
        if game_dir.join(file_name).is_file() {
            out.push(PathBuf::from(file_name));
        }
    }
    collect_rel(&game_dir.join("config"), game_dir, &mut out);
    out
}

fn collect_rel(dir: &Path, base: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rel(&path, base, out);
        } else if let Ok(rel) = path.strip_prefix(base) {
            out.push(rel.to_path_buf());
        }
    }
}

fn subdir_for(project_type: &str) -> &'static str {
    match project_type {
        "resourcepack" => "resourcepacks",
        "shader" => "shaderpacks",
        "datapack" => "datapacks",
        _ => "mods",
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub path: String,
    /// Content that couldn't be represented in the chosen format (e.g. non-
    /// Modrinth mods when exporting `.mrpack`).
    pub skipped: Vec<String>,
}

type Zip = zip::ZipWriter<std::fs::File>;

// Tight caps for the config-only overrides a `.cactuspack` bundles (applied on
// both export and, via `extract_overrides`, import).
const MAX_OVERRIDE_FILE: u64 = 2_000_000;
const MAX_OVERRIDES_TOTAL: u64 = 12_000_000;
/// Largest pack file we'll accept for import (bounds the on-disk staging write).
const MAX_IMPORT_PACK_BYTES: usize = 1_000_000_000;

fn add_overrides(
    zip: &mut Zip,
    opts: zip::write::SimpleFileOptions,
    game_dir: &Path,
) -> Result<()> {
    let mut total: u64 = 0;
    for rel in override_files(game_dir) {
        let full = game_dir.join(&rel);
        let Ok(meta) = std::fs::metadata(&full) else {
            continue;
        };
        if meta.len() > MAX_OVERRIDE_FILE {
            continue;
        }
        if total + meta.len() > MAX_OVERRIDES_TOTAL {
            break;
        }
        let Ok(data) = std::fs::read(&full) else {
            continue;
        };
        total += data.len() as u64;
        let name = format!("overrides/{}", rel.to_string_lossy().replace('\\', "/"));
        zip.start_file(name, opts)?;
        zip.write_all(&data)?;
    }
    Ok(())
}

/// Export an instance's setup. `format` is `"cactuspack"` (native, full fidelity)
/// or `"mrpack"` (Modrinth interop; Modrinth-hosted content only).
pub async fn export(
    app: &AppHandle,
    instance_id: &str,
    format: &str,
    note: Option<String>,
) -> Result<ExportResult> {
    let instance = app
        .state::<InstanceStore>()
        .get(instance_id)
        .ok_or_else(|| AppError::InstanceNotFound(instance_id.to_string()))?;
    let items = content::list(app, instance_id)?;
    let game_dir = paths::instance_game_dir(app, instance_id)?;

    let exports = exports_dir(app)?;
    std::fs::create_dir_all(&exports)?;
    let ts = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let base = sanitize(&instance.name);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    let result = if format == "mrpack" {
        let out_path = exports.join(format!("{base}-{ts}.mrpack"));
        let skipped = export_mrpack(&instance, &items, &game_dir, &out_path, opts).await?;
        ExportResult {
            path: out_path.to_string_lossy().to_string(),
            skipped,
        }
    } else {
        let out_path = exports.join(format!("{base}-{ts}.cactuspack"));
        export_cactuspack(&instance, items, &game_dir, &out_path, opts, note)?;
        ExportResult {
            path: out_path.to_string_lossy().to_string(),
            skipped: Vec::new(),
        }
    };

    let _ = prune_exports(app, EXPORT_KEEP);
    Ok(result)
}

/// How many exported packs to keep after each export.
const EXPORT_KEEP: usize = 20;

fn exports_dir(app: &AppHandle) -> Result<std::path::PathBuf> {
    Ok(paths::data_dir(app)?.join("exports"))
}

fn export_files(app: &AppHandle) -> Vec<std::path::PathBuf> {
    let Ok(dir) = exports_dir(app) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && matches!(
                    path.extension().and_then(|ext| ext.to_str()),
                    Some("cactuspack" | "mrpack")
                )
        })
        .collect()
}

/// Keep the `keep` most-recently-modified exported packs, delete the rest.
pub fn prune_exports(app: &AppHandle, keep: usize) -> Result<()> {
    let mut files = export_files(app);
    if files.len() <= keep {
        return Ok(());
    }
    files.sort_by_key(|path| std::fs::metadata(path).and_then(|meta| meta.modified()).ok());
    let remove = files.len() - keep;
    for path in files.into_iter().take(remove) {
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}

/// Delete every exported pack. Returns how many files were removed.
pub fn clear_exports(app: &AppHandle) -> Result<usize> {
    let mut removed = 0;
    for path in export_files(app) {
        if std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

fn export_cactuspack(
    instance: &Instance,
    items: Vec<ContentItem>,
    game_dir: &Path,
    out_path: &Path,
    opts: zip::write::SimpleFileOptions,
    note: Option<String>,
) -> Result<()> {
    let content: Vec<SnapshotContent> = items
        .into_iter()
        .map(|item| SnapshotContent {
            source: item.source,
            project_type: item.project_type,
            project_id: item.project_id,
            version_id: item.version_id,
            file_name: item.file_name,
            title: item.title,
            icon_url: item.icon_url,
            enabled: item.enabled,
        })
        .collect();

    let index = SnapshotIndex {
        format_version: FORMAT_VERSION,
        name: instance.name.clone(),
        mc_version: instance.mc_version.clone(),
        loader: loader_str(instance.loader).to_string(),
        loader_version: instance.loader_version.clone(),
        content,
        note,
    };

    let mut zip = zip::ZipWriter::new(std::fs::File::create(out_path)?);
    zip.start_file("index.json", opts)?;
    zip.write_all(serde_json::to_string_pretty(&index)?.as_bytes())?;
    add_overrides(&mut zip, opts, game_dir)?;
    zip.finish()?;
    Ok(())
}

async fn export_mrpack(
    instance: &Instance,
    items: &[ContentItem],
    game_dir: &Path,
    out_path: &Path,
    opts: zip::write::SimpleFileOptions,
) -> Result<Vec<String>> {
    let mut files = Vec::new();
    let mut skipped = Vec::new();

    for item in items {
        // .mrpack references files by direct URL + hash; only Modrinth content
        // resolves cleanly (CurseForge opt-outs / missing hashes can't).
        if item.source != "modrinth" {
            skipped.push(item.title.clone());
            continue;
        }
        let version = match crate::sources::get_version(Source::Modrinth, &item.version_id).await {
            Ok(version) => version,
            Err(_) => {
                skipped.push(item.title.clone());
                continue;
            }
        };
        let Some(file) = version.primary_file() else {
            skipped.push(item.title.clone());
            continue;
        };
        if file.url.is_empty() || (file.hashes.sha1.is_none() && file.hashes.sha512.is_none()) {
            skipped.push(item.title.clone());
            continue;
        }
        files.push(MrFile {
            path: format!("{}/{}", subdir_for(&item.project_type), file.filename),
            hashes: MrHashes {
                sha1: file.hashes.sha1.clone(),
                sha512: file.hashes.sha512.clone(),
            },
            downloads: vec![file.url.clone()],
            file_size: file.size,
            env: Some(MrEnv {
                client: "required".into(),
                server: "optional".into(),
            }),
        });
    }

    let mut dependencies = std::collections::HashMap::new();
    dependencies.insert("minecraft".to_string(), instance.mc_version.clone());
    if let Some(key) = mrpack_loader_key(instance.loader) {
        dependencies.insert(
            key.to_string(),
            instance.loader_version.clone().unwrap_or_default(),
        );
    }

    let index = MrIndex {
        format_version: 1,
        game: "minecraft".into(),
        version_id: Some("1.0.0".into()),
        name: Some(instance.name.clone()),
        files,
        dependencies,
    };

    let mut zip = zip::ZipWriter::new(std::fs::File::create(out_path)?);
    zip.start_file("modrinth.index.json", opts)?;
    zip.write_all(serde_json::to_string_pretty(&index)?.as_bytes())?;
    add_overrides(&mut zip, opts, game_dir)?;
    zip.finish()?;
    Ok(skipped)
}

fn mrpack_loader_key(loader: ModLoader) -> Option<&'static str> {
    match loader {
        ModLoader::Fabric => Some("fabric-loader"),
        ModLoader::Quilt => Some("quilt-loader"),
        ModLoader::Forge => Some("forge"),
        ModLoader::NeoForge => Some("neoforge"),
        ModLoader::Vanilla => None,
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn publish(
    app: &AppHandle,
    instance_id: &str,
    format: &str,
    api_base: &str,
    access_token: &str,
    board_handle: Option<String>,
    name: Option<String>,
    changelog: Option<String>,
) -> Result<String> {
    let instance = app
        .state::<InstanceStore>()
        .get(instance_id)
        .ok_or_else(|| AppError::InstanceNotFound(instance_id.to_string()))?;

    let exported = export(app, instance_id, format, changelog.clone()).await?;
    let bytes = std::fs::read(&exported.path)?;

    let base = api_base.trim_end_matches('/');
    let loader = loader_str(instance.loader);
    let loader_version = instance.loader_version.clone().unwrap_or_default();
    let display_name = name.unwrap_or_else(|| instance.name.clone());
    let mut params: Vec<(&str, &str)> = vec![
        ("format", format),
        ("name", &display_name),
        ("mcVersion", &instance.mc_version),
        ("modLoader", loader),
        ("modLoaderVersion", &loader_version),
    ];
    if let Some(handle) = board_handle.as_deref().filter(|value| !value.is_empty()) {
        params.push(("boardHandle", handle));
    }
    if let Some(changelog_text) = changelog.as_deref().filter(|value| !value.is_empty()) {
        params.push(("changelog", changelog_text));
    }

    let resp = crate::http::client()?
        .post(format!("{base}/v1/snapshots"))
        .query(&params)
        .bearer_auth(access_token)
        .header("Content-Type", "application/zip")
        .body(bytes)
        .send()
        .await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(AppError::Other(format!("publish failed ({status}): {text}")));
    }

    let json: serde_json::Value = resp.json().await?;
    json.get("id")
        .and_then(|value| value.as_str())
        .map(|id| id.to_string())
        .ok_or_else(|| AppError::Other("no snapshot id in response".into()))
}

pub async fn import(app: &AppHandle, bytes: Vec<u8>) -> Result<ImportResult> {
    if bytes.len() > MAX_IMPORT_PACK_BYTES {
        return Err(AppError::Other("this pack file is too large to import".into()));
    }
    // Stash the upload so we can open it as a zip (and re-open for overrides).
    let tmp = paths::meta_dir(app)?.join("tmp");
    std::fs::create_dir_all(&tmp)?;
    let ts = chrono::Utc::now().format("%Y%m%d-%H%M%S%f");
    let pack_path = tmp.join(format!("import-{ts}.pack"));
    std::fs::write(&pack_path, &bytes)?;

    let result = if has_entry(&pack_path, "index.json")? {
        import_cactuspack(app, &pack_path).await
    } else if has_entry(&pack_path, "modrinth.index.json")? {
        import_mrpack(app, &pack_path).await
    } else {
        Err(AppError::Other(
            "unrecognized pack — expected a .cactuspack or .mrpack".into(),
        ))
    };

    let _ = std::fs::remove_file(&pack_path);
    result
}

fn has_entry(pack: &Path, name: &str) -> Result<bool> {
    let file = std::fs::File::open(pack)?;
    let zip =
        zip::ZipArchive::new(file)?;
    let found = zip.file_names().any(|entry_name| entry_name.is_ok_and(|entry_name| entry_name == name));
    Ok(found)
}

async fn import_cactuspack(app: &AppHandle, pack_path: &Path) -> Result<ImportResult> {
    let index = read_index(pack_path)?;

    let store = app.state::<InstanceStore>();
    let instance = Instance::new(
        store.unique_name(&index.name),
        InstanceKind::Client,
        index.mc_version.clone(),
        parse_loader(&index.loader),
        index.loader_version.clone(),
        None,
    );
    store.save(app, &instance)?;

    // Resolve + install each content ref through the shared cache. Sequential so
    // the per-instance content.json stays consistent; failures are collected.
    let total = index.content.len();
    emit(app, "resolving", 0, total);
    let mut installed = 0usize;
    let mut skipped = Vec::new();
    for (content_index, content_ref) in index.content.iter().enumerate() {
        match content::install(
            app,
            &instance.id,
            parse_source(&content_ref.source),
            &content_ref.version_id,
            &content_ref.project_type,
            &content_ref.title,
            content_ref.icon_url.clone(),
        )
        .await
        {
            Ok(_) => installed += 1,
            Err(_) => skipped.push(content_ref.title.clone()),
        }
        emit(app, "installing", content_index + 1, total);
    }

    let game_dir = paths::instance_game_dir(app, &instance.id)?;
    // config-only: a .cactuspack must not carry mods/jars.
    extract_overrides(pack_path, &game_dir, true)?;
    emit(app, "done", total, total);

    Ok(ImportResult {
        instance,
        installed,
        skipped,
    })
}

async fn import_mrpack(app: &AppHandle, pack_path: &Path) -> Result<ImportResult> {
    let index = read_mr_index(pack_path)?;

    let mc_version = index
        .dependencies
        .get("minecraft")
        .cloned()
        .unwrap_or_default();
    let (loader, loader_version) = mr_loader_from_deps(&index.dependencies);
    let name = index.name.clone().unwrap_or_else(|| "Imported pack".into());

    let store = app.state::<InstanceStore>();
    let instance = Instance::new(
        store.unique_name(&name),
        InstanceKind::Client,
        mc_version,
        loader,
        loader_version,
        None,
    );
    store.save(app, &instance)?;
    let game_dir = paths::instance_game_dir(app, &instance.id)?;

    let mut tasks: Vec<DownloadTask> = Vec::new();
    for file in &index.files {
        let client_supported = file
            .env
            .as_ref()
            .map(|env| env.client != "unsupported")
            .unwrap_or(true);
        if !client_supported {
            continue;
        }
        let rel = safe_rel(&file.path)
            .ok_or_else(|| AppError::Other(format!("unsafe path in pack: {}", file.path)))?;
        let (url, sha1) = content::validate_pack_download(&file.downloads, file.hashes.sha1.clone())?;
        tasks.push(DownloadTask {
            url,
            dest: game_dir.join(rel),
            sha1: Some(sha1),
            executable: false,
        });
    }

    let total = tasks.len();
    emit(app, "installing", 0, total);
    let client = crate::modrinth::client()?;
    let app_cb = app.clone();
    let concurrency = crate::settings::clamp_concurrency(
        app.state::<crate::settings::SettingsStore>().get().max_concurrent_downloads,
    );
    content::cache::install_all(&client, app, tasks, concurrency, move |cur, total| {
        emit(&app_cb, "installing", cur, total);
    })
    .await?;

    // .mrpack overrides legitimately include mods/config; permissive extraction.
    extract_overrides(pack_path, &game_dir, false)?;
    emit(app, "done", total, total);

    Ok(ImportResult {
        instance,
        installed: total,
        skipped: Vec::new(),
    })
}

fn read_index(pack: &Path) -> Result<SnapshotIndex> {
    let text = read_zip_text(pack, "index.json")?;
    serde_json::from_str(&text)
        .map_err(|error| AppError::Other(format!("bad snapshot index: {error}")))
}

fn read_mr_index(pack: &Path) -> Result<MrIndex> {
    let text = read_zip_text(pack, "modrinth.index.json")?;
    serde_json::from_str(&text).map_err(|error| AppError::Other(format!("bad .mrpack index: {error}")))
}

fn read_zip_text(pack: &Path, entry: &str) -> Result<String> {
    let file = std::fs::File::open(pack)?;
    let mut zip =
        zip::ZipArchive::new(file)?;
    let mut zip_entry = zip
        .by_name(entry)
        .map_err(|_| AppError::Other(format!("missing {entry}")))?;
    // Bounded read — a pack's index entry is untrusted and could be a
    // compression bomb (the overrides are capped the same way).
    content::read_text_capped(&mut zip_entry, content::MAX_INDEX_BYTES)
}

fn mr_loader_from_deps(
    deps: &std::collections::HashMap<String, String>,
) -> (ModLoader, Option<String>) {
    for (key, loader) in [
        ("fabric-loader", ModLoader::Fabric),
        ("quilt-loader", ModLoader::Quilt),
        ("neoforge", ModLoader::NeoForge),
        ("forge", ModLoader::Forge),
    ] {
        if let Some(version) = deps.get(key) {
            return (loader, (!version.is_empty()).then(|| version.clone()));
        }
    }
    (ModLoader::Vanilla, None)
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MrIndex {
    format_version: u32,
    game: String,
    #[serde(default)]
    version_id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    files: Vec<MrFile>,
    #[serde(default)]
    dependencies: std::collections::HashMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MrFile {
    path: String,
    #[serde(default)]
    hashes: MrHashes,
    downloads: Vec<String>,
    #[serde(default)]
    file_size: u64,
    #[serde(default)]
    env: Option<MrEnv>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct MrHashes {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sha1: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sha512: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct MrEnv {
    client: String,
    server: String,
}

/// A `.cactuspack` promises "mods are references, not files" — its overrides only
/// ever carry config. Mirror what the exporter bundles (`override_files`) so a
/// hand-crafted pack can't smuggle a jar into `mods/` and get it run on launch.
fn is_allowed_cactus_override(rel: &Path) -> bool {
    rel.starts_with("config")
        || matches!(
            rel.to_str(),
            Some("options.txt") | Some("optionsshaders.txt") | Some("servers.dat")
        )
}

/// Extract `overrides/…` from an imported pack into the game dir. `config_only`
/// (for `.cactuspack`) restricts entries to the config allowlist under tight size
/// caps; otherwise (`.mrpack`) any safe path is allowed under generous anti-bomb
/// caps. Shares one guarded extractor with the modpack-install path.
fn extract_overrides(pack: &Path, game_dir: &Path, config_only: bool) -> Result<()> {
    if config_only {
        let limits = content::OverrideLimits {
            max_file: MAX_OVERRIDE_FILE,
            max_total: MAX_OVERRIDES_TOTAL,
            max_entries: content::PACK_OVERRIDE_LIMITS.max_entries,
        };
        content::extract_overrides(pack, game_dir, &limits, is_allowed_cactus_override)
    } else {
        content::extract_overrides(pack, game_dir, &content::PACK_OVERRIDE_LIMITS, |_| true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loader_string_round_trips() {
        for loader in [
            ModLoader::Vanilla,
            ModLoader::Fabric,
            ModLoader::Quilt,
            ModLoader::Forge,
            ModLoader::NeoForge,
        ] {
            assert_eq!(parse_loader(loader_str(loader)), loader);
        }
    }

    #[test]
    fn parse_loader_defaults_to_vanilla() {
        assert_eq!(parse_loader("nonsense"), ModLoader::Vanilla);
        assert_eq!(parse_loader(""), ModLoader::Vanilla);
    }

    #[test]
    fn cactus_override_allowlist() {
        use std::path::Path;
        assert!(is_allowed_cactus_override(Path::new("options.txt")));
        assert!(is_allowed_cactus_override(Path::new("optionsshaders.txt")));
        assert!(is_allowed_cactus_override(Path::new("servers.dat")));
        assert!(is_allowed_cactus_override(Path::new("config/sodium.toml")));
        // Never let a cactuspack smuggle a mod/other executable content.
        assert!(!is_allowed_cactus_override(Path::new("mods/evil.jar")));
        assert!(!is_allowed_cactus_override(Path::new("resourcepacks/x.zip")));
        assert!(!is_allowed_cactus_override(Path::new("evil.jar")));
    }
}
