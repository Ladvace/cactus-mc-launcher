use std::path::Path;

use serde::Deserialize;
use tauri::AppHandle;

use super::LoaderVersion;
use crate::error::{AppError, Result};
use crate::instance::ModLoader;
use crate::minecraft::version::{Arguments, Library, VersionDetail};
use crate::paths;

const FORGE_MAVEN: &str = "https://maven.minecraftforge.net";
const NEOFORGE_MAVEN: &str = "https://maven.neoforged.net/releases";

fn metadata_url(loader: ModLoader) -> &'static str {
    match loader {
        ModLoader::Forge => {
            "https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml"
        }
        _ => "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml",
    }
}

fn parse_metadata_versions(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<version>") {
        let after = &rest[start + "<version>".len()..];
        if let Some(end) = after.find("</version>") {
            out.push(after[..end].trim().to_string());
            rest = &after[end + "</version>".len()..];
        } else {
            break;
        }
    }
    out
}

// NeoForge embeds the MC version, padded: 1.21 -> "21.0.", 1.21.1 -> "21.1.", 26.1 -> "26.1.0.".
fn neoforge_prefix(mc: &str) -> String {
    let (parts_wanted, rest) = match mc.strip_prefix("1.") {
        Some(rest) => (2, rest),
        None => (3, mc),
    };
    let mut parts: Vec<&str> = rest.split('.').collect();
    while parts.len() < parts_wanted {
        parts.push("0");
    }
    format!("{}.", parts.join("."))
}

/// For a Minecraft version, decide whether a raw metadata version belongs to it
/// and what the user-facing loader version string is.
fn match_version(loader: ModLoader, mc: &str, raw: &str) -> Option<String> {
    match loader {
        ModLoader::Forge => raw.strip_prefix(&format!("{mc}-")).map(|stripped| stripped.to_string()),
        _ => raw.starts_with(&neoforge_prefix(mc)).then(|| raw.to_string()),
    }
}

fn version_key(version: &str) -> Vec<u64> {
    version
        .split('-')
        .next()
        .unwrap_or(version)
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

fn is_stable(loader: ModLoader, version: &str) -> bool {
    match loader {
        ModLoader::Forge => !(version.contains("beta") || version.contains("alpha")),
        _ => !version.contains('-'),
    }
}

/// List Forge/NeoForge builds for a Minecraft version (newest first).
pub async fn list_versions(loader: ModLoader, mc: &str) -> Result<Vec<LoaderVersion>> {
    let xml = crate::http::client()?
        .get(metadata_url(loader))
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    Ok(versions_for(loader, mc, &xml))
}

fn versions_for(loader: ModLoader, mc: &str, xml: &str) -> Vec<LoaderVersion> {
    let mut versions: Vec<String> = parse_metadata_versions(xml)
        .iter()
        .filter_map(|raw| match_version(loader, mc, raw))
        .collect();
    versions.reverse();
    versions.sort_by(|a, b| version_key(b).cmp(&version_key(a)));
    versions
        .into_iter()
        .map(|version| LoaderVersion {
            stable: is_stable(loader, &version),
            version,
        })
        .collect()
}

async fn resolve_version(loader: ModLoader, mc: &str, requested: Option<&str>) -> Result<String> {
    if let Some(version) = requested {
        if !version.trim().is_empty() {
            return Ok(version.trim().to_string());
        }
    }
    let versions = list_versions(loader, mc).await?;
    versions
        .iter()
        .find(|entry| entry.stable)
        .or_else(|| versions.first())
        .map(|entry| entry.version.clone())
        .ok_or_else(|| {
            AppError::Other(format!("no {loader:?} builds available for Minecraft {mc}"))
        })
}

fn installer_url(loader: ModLoader, mc: &str, ver: &str) -> String {
    match loader {
        ModLoader::Forge => format!(
            "{FORGE_MAVEN}/net/minecraftforge/forge/{mc}-{ver}/forge-{mc}-{ver}-installer.jar"
        ),
        _ => format!("{NEOFORGE_MAVEN}/net/neoforged/neoforge/{ver}/neoforge-{ver}-installer.jar"),
    }
}

#[derive(Debug, Deserialize)]
struct ForgeProfile {
    #[serde(rename = "mainClass")]
    main_class: String,
    #[serde(default)]
    libraries: Vec<Library>,
    #[serde(default)]
    arguments: Option<Arguments>,
}

pub async fn apply(
    detail: &mut VersionDetail,
    app: &AppHandle,
    client: &reqwest::Client,
    java: &Path,
    loader: ModLoader,
    mc: &str,
    requested: Option<&str>,
) -> Result<String> {
    let ver = resolve_version(loader, mc, requested).await?;
    let profile = ensure_installed(app, client, java, loader, mc, &ver).await?;

    detail.main_class = profile.main_class;

    let mut libs = profile.libraries;
    libs.append(&mut detail.libraries);
    detail.libraries = libs;

    if let Some(extra) = profile.arguments {
        let args = detail.arguments.get_or_insert_with(Arguments::default);
        // Same guard as Fabric/Quilt: drop agent/bootclasspath/@argfile flags from
        // the (un-pinned) installer-produced profile.
        args.jvm
            .extend(extra.jvm.into_iter().filter(super::arg_is_safe_jvm));
        args.game.extend(extra.game);
    }

    Ok(ver)
}

/// Install a Forge/NeoForge **server** into `run_dir` (running the official
/// installer with `--installServer`), then return the loader-specific launch
/// arguments to append after the JVM/memory args (run with cwd = `run_dir`).
///
/// Handles both layouts: modern (1.17+) installers drop an args file under
/// `libraries/.../<id>/unix_args.txt`; older installers drop a runnable
/// `forge-<mc>-<ver>.jar` universal server jar.
pub async fn install_server(
    client: &reqwest::Client,
    java: &Path,
    loader: ModLoader,
    mc: &str,
    requested: Option<&str>,
    run_dir: &Path,
) -> Result<Vec<String>> {
    let ver = resolve_version(loader, mc, requested).await?;

    if let Ok(args) = server_launch_args(loader, mc, &ver, run_dir) {
        return Ok(args);
    }

    let installer = run_dir.join(".server-installer.jar");
    let bytes = client
        .get(installer_url(loader, mc, &ver))
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    std::fs::write(&installer, &bytes)?;

    // Modern installers refuse to run without a launcher_profiles.json present.
    let profiles = run_dir.join("launcher_profiles.json");
    if !profiles.exists() {
        std::fs::write(&profiles, "{\"profiles\":{}}")?;
    }

    let output = tokio::process::Command::new(java)
        .arg("-jar")
        .arg(&installer)
        .arg("--installServer")
        .current_dir(run_dir)
        .output()
        .await
        .map_err(|error| {
            AppError::Other(format!("failed to run {loader:?} server installer: {error}"))
        })?;

    let _ = std::fs::remove_file(&installer);

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail: String = stderr
            .chars()
            .rev()
            .take(800)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        return Err(AppError::Other(format!(
            "{loader:?} server installer failed: {tail}"
        )));
    }

    server_launch_args(loader, mc, &ver, run_dir)
}

fn server_launch_args(loader: ModLoader, mc: &str, ver: &str, run_dir: &Path) -> Result<Vec<String>> {
    let argfile = if cfg!(windows) { "win_args.txt" } else { "unix_args.txt" };
    let rel_dir = match loader {
        ModLoader::Forge => format!("libraries/net/minecraftforge/forge/{mc}-{ver}"),
        _ => format!("libraries/net/neoforged/neoforge/{ver}"),
    };
    // Modern: an args file with the full classpath/module args + main class.
    if run_dir.join(&rel_dir).join(argfile).exists() {
        return Ok(vec![format!("@{rel_dir}/{argfile}"), "nogui".into()]);
    }
    // Legacy: a runnable universal/server jar dropped in the run dir.
    if let Some(jar) = find_forge_jar(run_dir) {
        return Ok(vec!["-jar".into(), jar, "nogui".into()]);
    }
    Err(AppError::Other(
        "could not find the installed server launch files".into(),
    ))
}

fn find_forge_jar(dir: &Path) -> Option<String> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("forge-")
            && name.ends_with(".jar")
            && !name.contains("installer")
        {
            return Some(name);
        }
    }
    None
}

/// Cached profile id (also the installer's `versions/<id>` folder name).
fn profile_id(loader: ModLoader, mc: &str, ver: &str) -> String {
    match loader {
        ModLoader::Forge => format!("{mc}-forge-{ver}"),
        _ => format!("neoforge-{ver}"),
    }
}

async fn ensure_installed(
    app: &AppHandle,
    client: &reqwest::Client,
    java: &Path,
    loader: ModLoader,
    mc: &str,
    ver: &str,
) -> Result<ForgeProfile> {
    let id = profile_id(loader, mc, ver);
    let cache = paths::version_dir(app, &id)?.join(format!("{id}.json"));

    if cache.exists() {
        if let Ok(text) = std::fs::read_to_string(&cache) {
            if let Ok(profile) = serde_json::from_str::<ForgeProfile>(&text) {
                return Ok(profile);
            }
        }
    }

    let tmp = paths::meta_dir(app)?.join("tmp");
    std::fs::create_dir_all(&tmp)?;
    let installer = tmp.join(format!("{id}-installer.jar"));
    let bytes = client
        .get(installer_url(loader, mc, ver))
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    std::fs::write(&installer, &bytes)?;

    // A `.minecraft`-shaped root the installer writes into.
    let root = paths::meta_dir(app)?.join("forge-install");
    std::fs::create_dir_all(root.join("versions"))?;
    std::fs::create_dir_all(root.join("libraries"))?;
    let profiles_file = root.join("launcher_profiles.json");
    if !profiles_file.exists() {
        std::fs::write(&profiles_file, "{\"profiles\":{}}")?;
    }

    let output = tokio::process::Command::new(java)
        .arg("-jar")
        .arg(&installer)
        .arg("--installClient")
        .arg(&root)
        .current_dir(&root)
        .output()
        .await
        .map_err(|error| AppError::Other(format!("failed to run {loader:?} installer: {error}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail: String = stderr
            .chars()
            .rev()
            .take(600)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        return Err(AppError::Other(format!(
            "{loader:?} installer failed: {tail}"
        )));
    }

    let (found_id, text) = find_version_json(&root, &id, ver)?;

    copy_dir(&root.join("libraries"), &paths::libraries_dir(app)?)?;

    std::fs::write(&cache, &text)?;
    let _ = found_id;
    let _ = std::fs::remove_file(&installer);

    serde_json::from_str::<ForgeProfile>(&text)
        .map_err(|error| AppError::Other(format!("could not parse {loader:?} profile: {error}")))
}

fn find_version_json(root: &Path, expected_id: &str, ver: &str) -> Result<(String, String)> {
    let versions = root.join("versions");

    let direct = versions.join(expected_id).join(format!("{expected_id}.json"));
    if direct.exists() {
        return Ok((expected_id.to_string(), std::fs::read_to_string(direct)?));
    }

    if let Ok(entries) = std::fs::read_dir(&versions) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.contains(ver) {
                let json = entry.path().join(format!("{name}.json"));
                if json.exists() {
                    return Ok((name, std::fs::read_to_string(json)?));
                }
            }
        }
    }

    Err(AppError::Other(
        "the installer did not produce a version profile".into(),
    ))
}

fn copy_dir(src: &Path, dst: &Path) -> Result<()> {
    if !src.exists() {
        return Ok(());
    }
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            std::fs::create_dir_all(&target)?;
            copy_dir(&path, &target)?;
        } else if !target.exists() {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_metadata_extracts_every_version() {
        let xml = "<versions><version>1.20.1-47.2.0</version><version>1.20.1-47.2.1</version></versions>";
        assert_eq!(parse_metadata_versions(xml), vec!["1.20.1-47.2.0", "1.20.1-47.2.1"]);
    }

    #[test]
    fn forge_match_strips_the_mc_prefix() {
        assert_eq!(match_version(ModLoader::Forge, "1.20.1", "1.20.1-47.2.0"), Some("47.2.0".into()));
        assert_eq!(match_version(ModLoader::Forge, "1.20.1", "1.19.2-43.0.0"), None);
    }

    #[test]
    fn neoforge_match_uses_encoded_mc_version() {
        assert_eq!(match_version(ModLoader::NeoForge, "1.21.1", "21.1.66"), Some("21.1.66".into()));
        assert_eq!(match_version(ModLoader::NeoForge, "1.20.1", "21.1.66"), None);
    }

    #[test]
    fn neoforge_match_keeps_patch_versions_apart() {
        let neo = |mc: &str, raw: &str| match_version(ModLoader::NeoForge, mc, raw).is_some();
        assert!(neo("1.21", "21.0.167"));
        assert!(!neo("1.21", "21.1.66"));
        assert!(!neo("1.21.1", "21.11.48"));
        assert!(neo("26.1", "26.1.0.19-beta"));
        assert!(!neo("26.1", "26.1.2.130"));
        assert!(neo("26.1.2", "26.1.2.130"));
        assert!(!neo("26.4", "26.4.1.0-beta"));
        assert!(neo("26.4.1", "26.4.1.0-beta"));
    }

    #[test]
    fn versions_are_newest_first_with_stable_flags() {
        let xml = "<version>1.21.8-58.0.3</version><version>1.21.8-58.0.0</version>\
                   <version>1.21.8-58.1.10</version><version>1.21.8-58.1.9</version>";
        let forge: Vec<String> = versions_for(ModLoader::Forge, "1.21.8", xml)
            .into_iter()
            .map(|v| v.version)
            .collect();
        assert_eq!(forge, ["58.1.10", "58.1.9", "58.0.3", "58.0.0"]);

        let xml = "<version>26.3.0.118</version><version>26.3.0.119-beta</version>";
        let neo = versions_for(ModLoader::NeoForge, "26.3", xml);
        assert_eq!(neo[0].version, "26.3.0.119-beta");
        assert!(!neo[0].stable);
        assert!(neo[1].stable);
    }
}
