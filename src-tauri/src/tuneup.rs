//! Adaptive "Tune-up" — recommend a performance mod set, heap size, and JVM
//! flags tailored to the host hardware and an instance's loader + MC version.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::content;
use crate::error::{AppError, Result};
use crate::instance::store::InstanceStore;
use crate::instance::ModLoader;
use crate::modrinth;
use crate::sources::Source;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostSpecs {
    pub total_ram_mb: u64,
    pub cpu_cores: u32,
    pub os: String,
    pub arch: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModRec {
    pub slug: String,
    pub version_id: String,
    pub title: String,
    pub reason: String,
    pub recommended: bool,
    pub installed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TuneupPlan {
    pub specs: HostSpecs,
    pub mc_version: String,
    pub loader: String,
    pub max_mem_mb: u32,
    pub min_mem_mb: u32,
    pub jvm_args: String,
    /// True when RAM is tight enough that we backed off to a lazily-grown heap
    /// (`min < max`); the UI warns that raising memory may prevent launch.
    pub low_ram: bool,
    pub mods: Vec<ModRec>,
    pub unavailable: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuneupSelection {
    pub mods: Vec<SelectedMod>,
    pub apply_memory: bool,
    pub apply_flags: bool,
    pub max_mem_mb: u32,
    pub min_mem_mb: u32,
    pub jvm_args: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectedMod {
    pub version_id: String,
    pub title: String,
}

pub fn detect_specs() -> HostSpecs {
    let total_memory = sysinfo::System::new()
        .map(|mut sys| {
            sys.refresh_memory();
            sys.total_memory()
        })
        .unwrap_or(0);
    HostSpecs {
        // sysinfo reports bytes.
        total_ram_mb: total_memory / 1024 / 1024,
        cpu_cores: std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(1),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
    }
}

/// Aikar's well-known G1GC flags — worthwhile once the heap is large enough that
/// GC pauses matter. Applied only for heaps >= 6 GB (below that they add little).
const AIKAR_FLAGS: &str = "-XX:+UseG1GC -XX:+ParallelRefProcEnabled \
-XX:MaxGCPauseMillis=200 -XX:+UnlockExperimentalVMOptions -XX:+DisableExplicitGC \
-XX:+AlwaysPreTouch -XX:G1NewSizePercent=30 -XX:G1MaxNewSizePercent=40 \
-XX:G1HeapRegionSize=8M -XX:G1ReservePercent=20 -XX:G1HeapWastePercent=5 \
-XX:G1MixedGCCountTarget=4 -XX:InitiatingHeapOccupancyPercent=15 \
-XX:G1MixedGCLiveThresholdPercent=90 -XX:G1RSetUpdatingPauseTimePercent=5 \
-XX:SurvivorRatio=32 -XX:+PerfDisableSharedMem -XX:MaxTenuringThreshold=1";

/// Returns `(min_mb, max_mb, jvm_args)`. Recommends a *matched* heap
/// (`min == max`) so the JVM never resizes it mid-session — matching min/max is
/// the standard way to avoid the GC pauses that show up as in-game stutter.
///
/// Exception: on a RAM-constrained machine, committing the whole heap up front
/// can leave too little for the OS, the JVM's own non-heap memory, and
/// Minecraft's native/GPU buffers, causing a failed launch. There we keep a
/// lower `min` so the heap grows lazily — trading a little stutter for actually
/// starting. `min != max` in the result signals this backed-off state.
fn recommend_heap(total_ram_mb: u64) -> (u32, u32, String) {
    // Leave this much for everything that isn't the Java heap before committing
    // the full heap at startup.
    const HEADROOM_MB: u64 = 3072;

    let half = (total_ram_mb / 2) as u32;
    let max = (half.clamp(2048, 8192) / 512) * 512;
    let min = if total_ram_mb.saturating_sub(max as u64) >= HEADROOM_MB {
        max
    } else {
        (max / 2).max(1024)
    };
    let jvm_args = if max >= 6144 {
        AIKAR_FLAGS.to_string()
    } else {
        "-XX:+UseG1GC".to_string()
    };
    (min, max, jvm_args)
}

fn loader_str(loader: ModLoader) -> Option<&'static str> {
    match loader {
        ModLoader::Vanilla => None,
        ModLoader::Fabric => Some("fabric"),
        ModLoader::Quilt => Some("quilt"),
        ModLoader::Forge => Some("forge"),
        ModLoader::NeoForge => Some("neoforge"),
    }
}

fn visuals_mods(loader: ModLoader) -> Vec<(&'static str, &'static str)> {
    match loader {
        ModLoader::Vanilla => vec![],
        ModLoader::Fabric | ModLoader::Quilt => {
            vec![("iris", "Shader support (runs on top of Sodium)")]
        }
        ModLoader::Forge | ModLoader::NeoForge => {
            vec![("oculus", "Shader support for Forge/NeoForge (Iris port)")]
        }
    }
}

fn core_mods(loader: ModLoader) -> Vec<(&'static str, &'static str)> {
    match loader {
        ModLoader::Vanilla => vec![],
        ModLoader::Fabric | ModLoader::Quilt => vec![
            // Fabric API is a hard dependency of most Fabric mods; Quilt loads it
            // via its Fabric-compat layer, so include it either way.
            ("fabric-api", "Required library most Fabric mods depend on"),
            ("sodium", "Modern rendering engine — the biggest FPS win"),
            ("lithium", "Optimizes game logic/physics; helps CPU-bound worlds"),
            ("ferrite-core", "Cuts memory use by de-duplicating textures"),
            ("entityculling", "Skips rendering entities you can't see"),
            ("immediatelyfast", "Speeds up text/HUD/font rendering"),
            ("dynamic-fps", "Drops FPS when the window is unfocused to save power"),
        ],
        ModLoader::Forge | ModLoader::NeoForge => vec![
            ("embeddium", "Sodium's rendering engine, ported to Forge/NeoForge"),
            ("ferrite-core", "Cuts memory use by de-duplicating textures"),
            ("entityculling", "Skips rendering entities you can't see"),
            ("dynamic-fps", "Drops FPS when the window is unfocused to save power"),
        ],
    }
}

/// Build a tailored tune-up recommendation for an instance. `mode` is
/// `"performance"` (core mods only) or `"visuals"` (core + shader support).
pub async fn recommend(app: &AppHandle, instance_id: &str, mode: &str) -> Result<TuneupPlan> {
    let instance = app
        .state::<InstanceStore>()
        .get(instance_id)
        .ok_or_else(|| AppError::InstanceNotFound(instance_id.to_string()))?;

    let specs = detect_specs();
    let (min_mem_mb, max_mem_mb, jvm_args) = recommend_heap(specs.total_ram_mb);

    let mut mods = Vec::new();
    let mut unavailable = Vec::new();

    // Projects already installed in this instance, so we don't recommend adding
    // them again (matched by project, not exact version).
    let installed_ids: std::collections::HashSet<String> = content::list(app, instance_id)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| item.project_id)
        .collect();

    if let Some(loader) = loader_str(instance.loader) {
        let mut wanted = core_mods(instance.loader);
        if mode == "visuals" {
            wanted.extend(visuals_mods(instance.loader));
        }
        // Resolve every mod's latest compatible version concurrently — sequential
        // lookups are the slow part of a tune-up. join_all preserves input order.
        let lookups = wanted.into_iter().map(|(slug, reason)| {
            let mc = instance.mc_version.clone();
            async move {
                let result = modrinth::get_versions(slug, Some(loader), Some(&mc)).await;
                (slug, reason, result)
            }
        });
        for (slug, reason, result) in futures::future::join_all(lookups).await {
            match result {
                // Modrinth returns newest-first; take the latest compatible.
                Ok(versions) => match versions.into_iter().next() {
                    Some(version) => {
                        let installed = installed_ids.contains(&version.project_id);
                        mods.push(ModRec {
                            slug: slug.to_string(),
                            version_id: version.id,
                            title: friendly_title(slug),
                            reason: reason.to_string(),
                            recommended: !installed,
                            installed,
                        });
                    }
                    None => unavailable.push(friendly_title(slug)),
                },
                Err(_) => unavailable.push(friendly_title(slug)),
            }
        }
    }

    Ok(TuneupPlan {
        specs,
        mc_version: instance.mc_version,
        loader: loader_str(instance.loader).unwrap_or("vanilla").to_string(),
        max_mem_mb,
        min_mem_mb,
        jvm_args,
        low_ram: min_mem_mb != max_mem_mb,
        mods,
        unavailable,
    })
}

pub async fn apply(app: &AppHandle, instance_id: &str, selection: TuneupSelection) -> Result<usize> {
    let mut installed = 0;
    for chosen in &selection.mods {
        // Already-present mods are overwritten harmlessly by the deduped cache.
        content::install(
            app,
            instance_id,
            Source::Modrinth,
            &chosen.version_id,
            "mod",
            &chosen.title,
            None,
        )
        .await?;
        installed += 1;
    }

    if selection.apply_memory || selection.apply_flags {
        let store = app.state::<InstanceStore>();
        let mut instance = store
            .get(instance_id)
            .ok_or_else(|| AppError::InstanceNotFound(instance_id.to_string()))?;
        if selection.apply_memory {
            instance.max_memory_mb = Some(selection.max_mem_mb);
            instance.min_memory_mb = Some(selection.min_mem_mb);
        }
        if selection.apply_flags {
            instance.jvm_args = Some(selection.jvm_args.clone());
        }
        store.save(app, &instance)?;
    }

    Ok(installed)
}

fn friendly_title(slug: &str) -> String {
    match slug {
        "fabric-api" => "Fabric API",
        "sodium" => "Sodium",
        "lithium" => "Lithium",
        "ferrite-core" => "FerriteCore",
        "entityculling" => "Entity Culling",
        "immediatelyfast" => "ImmediatelyFast",
        "dynamic-fps" => "Dynamic FPS",
        "embeddium" => "Embeddium",
        "iris" => "Iris Shaders",
        "oculus" => "Oculus (Shaders)",
        other => other,
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heap_is_conservative_and_capped() {
        // Comfortable RAM: matched heap (min == max), sized to the machine and
        // capped at 8 GB.
        let (min, max, args) = recommend_heap(8192);
        assert_eq!((min, max), (4096, 4096));
        assert_eq!(args, "-XX:+UseG1GC");

        let (min, max, args) = recommend_heap(32768);
        assert_eq!((min, max), (8192, 8192));
        assert!(args.contains("G1GC") && args.contains("MaxGCPauseMillis"));

        // 6 GB is the boundary where committing the full heap still leaves the
        // 3 GB headroom, so it stays matched.
        assert_eq!(recommend_heap(6144).0, recommend_heap(6144).1);
    }

    #[test]
    fn low_ram_backs_off_to_a_lazily_grown_heap() {
        // Under the headroom threshold, min drops below max so the JVM commits
        // less up front and can actually start; max is unchanged from before.
        let (min, max, _) = recommend_heap(3000);
        assert_eq!((min, max), (1024, 2048));

        let (min, max, _) = recommend_heap(4096);
        assert_eq!((min, max), (1024, 2048));
        assert!(min < max);
    }

    #[test]
    fn vanilla_has_no_mods() {
        assert!(core_mods(ModLoader::Vanilla).is_empty());
        assert!(loader_str(ModLoader::Vanilla).is_none());
    }

    #[test]
    fn fabric_includes_fabric_api_first() {
        let mods = core_mods(ModLoader::Fabric);
        assert_eq!(mods[0].0, "fabric-api");
        assert!(mods.iter().any(|(slug, _)| *slug == "sodium"));
    }
}
