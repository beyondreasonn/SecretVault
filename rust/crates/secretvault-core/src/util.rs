//! Stateless helpers migrated from the Android shell: safe export names and
//! destinations, operation/cancel identifiers, cache cleanup, settings
//! normalization and honest background MCP status composition.
//!
//! These functions do not touch vault secrets. They are exposed through the
//! same JSON envelope shape as `api::dispatch` and through a small stateless
//! JNI entry point so the Kotlin layer only handles Android platform I/O.

use std::cmp::Ordering as CmpOrdering;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{json, Map, Value};

use crate::error::{Result, SvError};
use crate::now_ms;

static UTIL_COUNTER: AtomicU64 = AtomicU64::new(0);

fn next_counter() -> u64 {
    UTIL_COUNTER.fetch_add(1, Ordering::Relaxed) + 1
}

fn arg_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(|v| v.as_str())
}

fn required_str(args: &Value, key: &str) -> Result<String> {
    arg_str(args, key)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| SvError::invalid(format!("{key} is required")))
}

fn opt_bool(args: &Value, key: &str, default: bool) -> bool {
    args.get(key).and_then(|v| v.as_bool()).unwrap_or(default)
}

fn opt_i64(args: &Value, key: &str, default: i64) -> i64 {
    args.get(key).and_then(|v| v.as_i64()).unwrap_or(default)
}

/// Produces a single path segment safe for cache/export filenames. Mirrors the
/// shell's conservative ASCII allow-list, strips directory components, keeps a
/// short extension when truncating, and never returns an empty or dot-only name.
pub fn sanitize_export_filename(raw: &str, fallback: &str) -> String {
    fn clean(input: &str) -> String {
        let base = input.rsplit(['/', '\\']).next().unwrap_or(input);
        let mapped: String = base
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let trimmed = mapped.trim_matches('_');
        if trimmed.is_empty() || mapped == "." || mapped == ".." {
            String::new()
        } else {
            mapped
        }
    }
    fn truncate_name(name: &str, max_chars: usize) -> String {
        if name.chars().count() <= max_chars {
            return name.to_string();
        }
        let ext = Path::new(name)
            .extension()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty() && s.len() <= 16)
            .map(|s| format!(".{s}"))
            .unwrap_or_default();
        let budget = max_chars.saturating_sub(ext.chars().count()).max(1);
        let mut stem: String = name.chars().take(budget).collect();
        while stem.ends_with('.') || stem.ends_with('_') || stem.ends_with('-') {
            stem.pop();
        }
        if stem.is_empty() {
            stem.push('f');
        }
        format!("{stem}{ext}")
    }

    let primary = clean(raw);
    if !primary.is_empty() {
        return truncate_name(&primary, 120);
    }
    let second = clean(fallback);
    if !second.is_empty() {
        return truncate_name(&second, 120);
    }
    "file".to_string()
}

/// Generates a Rust-valid operation id (`1–128` ASCII letters/digits/`-`/`_`).
pub fn new_operation_id(prefix: &str) -> String {
    let safe: String = prefix
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    let safe = if safe.is_empty() { "op" } else { &safe };
    format!("{safe}_{}_{}", now_ms(), next_counter())
}

fn sanitize_prefix(prefix: &str) -> String {
    prefix
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .take(24)
        .collect()
}

fn sanitize_extension(extension: &str) -> String {
    let ext = extension.trim().trim_start_matches('.');
    let clean: String = ext
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.')
        .take(16)
        .collect();
    if clean.is_empty() {
        String::new()
    } else {
        format!(".{clean}")
    }
}

fn ensure_dir(dir: &Path) -> Result<()> {
    if dir.as_os_str().is_empty() {
        return Err(SvError::invalid("directory is required"));
    }
    fs::create_dir_all(dir)?;
    Ok(())
}

fn unique_path_in(
    dir: &Path,
    suggested: &str,
    fallback: &str,
    prefix: &str,
    extension: &str,
) -> Result<PathBuf> {
    ensure_dir(dir)?;
    let safe = sanitize_export_filename(suggested, fallback);
    let prefix = sanitize_prefix(prefix);
    let ext = sanitize_extension(extension);
    let stamp = now_ms();
    let counter = next_counter();
    let first = if prefix.is_empty() {
        format!("{stamp}_{counter}_{safe}{ext}")
    } else {
        format!("{prefix}{stamp}_{counter}_{safe}{ext}")
    };
    let first_path = dir.join(first);
    if !first_path.exists() {
        return Ok(first_path);
    }
    for attempt in 1..=100u64 {
        let name = if prefix.is_empty() {
            format!("{stamp}_{counter}_{attempt}_{safe}{ext}")
        } else {
            format!("{prefix}{stamp}_{counter}_{attempt}_{safe}{ext}")
        };
        let candidate = dir.join(name);
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    let name = format!(
        "{prefix}{}_{}_{safe}{ext}",
        crate::crypto::new_id(),
        counter
    );
    Ok(dir.join(name))
}

/// Reserves a fresh, not-yet-existing cache path for streaming temp files.
pub fn temp_path(dir: &Path, prefix: &str, extension: &str) -> Result<PathBuf> {
    ensure_dir(dir)?;
    let prefix = sanitize_prefix(prefix);
    let prefix = if prefix.is_empty() {
        "tmp_".to_string()
    } else if prefix.ends_with('_') {
        prefix
    } else {
        format!("{prefix}_")
    };
    let ext = sanitize_extension(extension);
    let stamp = now_ms();
    let counter = next_counter();
    Ok(dir.join(format!("{prefix}{stamp}_{counter}{ext}")))
}

pub fn cancel_marker_path(cache_dir: &Path) -> Result<PathBuf> {
    ensure_dir(cache_dir)?;
    Ok(cache_dir.join(new_operation_id("cancel")))
}

fn count_tree_bytes(path: &Path) -> (u64, u64) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return (0, 0);
    };
    if meta.file_type().is_symlink() {
        return (0, 0);
    }
    if meta.is_file() {
        return (meta.len(), 1);
    }
    if !meta.is_dir() {
        return (0, 0);
    }
    let mut bytes = 0u64;
    let mut files = 0u64;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let (b, f) = count_tree_bytes(&entry.path());
            bytes = bytes.saturating_add(b);
            files = files.saturating_add(f);
        }
    }
    (bytes, files)
}

fn modified_ms(path: &Path) -> i64 {
    fs::symlink_metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn is_temp_cache_name(name: &str) -> bool {
    name.starts_with("import_")
        || name.starts_with("attach_")
        || name.starts_with("backup_")
        || name.starts_with("package_")
        || name.starts_with("export_")
        || name.starts_with("cancel_")
        || name.starts_with("tmp_")
}

/// Removes stale cache artifacts. In `all` mode every entry under `cache_dir`
/// is cleared; otherwise only known temp prefixes or entries older than
/// `max_age_ms` are removed, with `exported/` files aged independently.
pub fn cleanup_cache(cache_dir: &Path, max_age_ms: i64, all: bool) -> Result<Value> {
    if cache_dir.as_os_str().is_empty() {
        return Err(SvError::invalid("cache_dir is required"));
    }
    if !cache_dir.exists() {
        return Ok(json!({"removed_files": 0, "removed_bytes": 0}));
    }
    if !cache_dir.is_dir() {
        return Err(SvError::invalid("cache_dir must be a directory"));
    }
    let mut removed_files = 0u64;
    let mut removed_bytes = 0u64;
    let Ok(entries) = fs::read_dir(cache_dir) else {
        return Ok(json!({"removed_files": 0, "removed_bytes": 0}));
    };
    if all {
        for entry in entries.flatten() {
            let path = entry.path();
            let (bytes, files) = count_tree_bytes(&path);
            let meta = fs::symlink_metadata(&path);
            let ok = match meta {
                Ok(m) if m.is_dir() && !m.file_type().is_symlink() => {
                    fs::remove_dir_all(&path).is_ok()
                }
                Ok(_) => fs::remove_file(&path).is_ok(),
                Err(_) => false,
            };
            if ok {
                removed_files = removed_files.saturating_add(files.max(1));
                removed_bytes = removed_bytes.saturating_add(bytes);
            }
        }
        return Ok(json!({"removed_files": removed_files, "removed_bytes": removed_bytes}));
    }
    let max_age = max_age_ms.max(0);
    let cutoff = now_ms().saturating_sub(max_age);
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_file() || meta.file_type().is_symlink() {
            let expired = modified_ms(&path) < cutoff;
            if is_temp_cache_name(&name) || expired {
                let bytes = if meta.is_file() { meta.len() } else { 0 };
                if fs::remove_file(&path).is_ok() {
                    removed_files += 1;
                    removed_bytes = removed_bytes.saturating_add(bytes);
                }
            }
        } else if meta.is_dir() && name == "exported" {
            if let Ok(inner) = fs::read_dir(&path) {
                for item in inner.flatten() {
                    let p = item.path();
                    let Ok(im) = fs::symlink_metadata(&p) else {
                        continue;
                    };
                    if (im.is_file() || im.file_type().is_symlink()) && modified_ms(&p) < cutoff {
                        let bytes = if im.is_file() { im.len() } else { 0 };
                        if fs::remove_file(&p).is_ok() {
                            removed_files += 1;
                            removed_bytes = removed_bytes.saturating_add(bytes);
                        }
                    }
                }
            }
        }
    }
    Ok(json!({"removed_files": removed_files, "removed_bytes": removed_bytes}))
}

/// Normalizes persisted appearance/accessibility preferences. Unknown values
/// fall back to safe defaults and legacy keys (such as `sounds`) are dropped.
pub fn normalize_settings(input: &Value) -> Value {
    let theme = match input
        .get("theme")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("light") => "light",
        Some("system") => "system",
        _ => "dark",
    };
    let bool_value =
        |key: &str, default: bool| input.get(key).and_then(|v| v.as_bool()).unwrap_or(default);
    json!({
        "theme": theme,
        "haptics": bool_value("haptics", true),
        "large_text": bool_value("large_text", false),
        "reduce_motion": bool_value("reduce_motion", false),
        "privacy_mode": bool_value("privacy_mode", true),
    })
}

/// Combines the live Rust service status with Android-persisted intent and the
/// last startup error. A stale `enabled` flag never claims the server is live;
/// the human-readable note is composed here so the shell does not own policy.
pub fn compose_mcp_service_status(input: &Value) -> Value {
    let native = input.get("native").unwrap_or(&Value::Null);
    let data_map: Map<String, Value> = native
        .as_object()
        .map(|obj| {
            if let Some(inner) = obj.get("data").and_then(|v| v.as_object()) {
                inner.clone()
            } else if obj.get("ok").is_some() && obj.get("data").is_none() {
                Map::new()
            } else {
                obj.clone()
            }
        })
        .unwrap_or_default();
    let enabled = input
        .get("enabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let boot_recovery = input
        .get("boot_recovery")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let last_error = input
        .get("last_error")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let live = data_map
        .get("running")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut out = Map::new();
    out.insert("running".into(), Value::Bool(live));
    out.insert(
        "port".into(),
        if live {
            data_map.get("port").cloned().unwrap_or(json!(0))
        } else {
            json!(0)
        },
    );
    out.insert(
        "endpoint".into(),
        if live {
            data_map
                .get("endpoint")
                .cloned()
                .unwrap_or_else(|| json!(""))
        } else {
            json!("")
        },
    );
    out.insert(
        "active_clients".into(),
        data_map.get("active_clients").cloned().unwrap_or(json!(0)),
    );
    out.insert(
        "mode".into(),
        data_map
            .get("mode")
            .cloned()
            .unwrap_or_else(|| json!("loopback")),
    );
    out.insert(
        "bind_address".into(),
        if live {
            data_map
                .get("bind_address")
                .cloned()
                .unwrap_or_else(|| json!(""))
        } else {
            json!("")
        },
    );
    out.insert(
        "lan_enabled".into(),
        if live {
            data_map.get("lan_enabled").cloned().unwrap_or(json!(false))
        } else {
            json!(false)
        },
    );
    let note = if live {
        data_map
            .get("note")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| "Local MCP server is running.".to_string())
    } else if !last_error.is_empty() {
        format!("Service could not start: {last_error}")
    } else if enabled {
        "Service is starting or was stopped by Android. Open SecretVault and start it again."
            .to_string()
    } else {
        "Background MCP service is stopped. AI clients cannot connect until it is started."
            .to_string()
    };
    out.insert("note".into(), Value::String(note));
    out.insert("service_enabled".into(), Value::Bool(enabled));
    out.insert("boot_recovery".into(), Value::Bool(boot_recovery));
    out.insert("last_error".into(), Value::String(last_error));
    Value::Object(out)
}

/// Semantic version used by the in-app update checker. Accepts an optional
/// leading `v`, 1–3 numeric core components and SemVer-style prerelease/build
/// suffixes. Build metadata is ignored for ordering, as SemVer specifies.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SemVer {
    core: [u64; 3],
    pre: Vec<String>,
}

impl SemVer {
    fn parse(input: &str) -> Option<Self> {
        let trimmed = input.trim();
        let trimmed = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        let without_build = trimmed.split('+').next().unwrap_or(trimmed);
        let (core_part, pre_part) = match without_build.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (without_build, None),
        };
        let parts: Vec<&str> = core_part.split('.').collect();
        if parts.is_empty() || parts.len() > 3 {
            return None;
        }
        let mut core = [0u64; 3];
        for (i, part) in parts.iter().enumerate() {
            if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            core[i] = part.parse::<u64>().ok()?;
        }
        let pre = if let Some(raw) = pre_part {
            if raw.is_empty() {
                return None;
            }
            let mut ids = Vec::new();
            for id in raw.split('.') {
                if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                    return None;
                }
                ids.push(id.to_string());
            }
            ids
        } else {
            Vec::new()
        };
        Some(Self { core, pre })
    }

    fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }

    fn cmp_prerelease_id(a: &str, b: &str) -> CmpOrdering {
        let a_numeric = a.chars().all(|c| c.is_ascii_digit());
        let b_numeric = b.chars().all(|c| c.is_ascii_digit());
        match (a_numeric, b_numeric) {
            (true, true) => {
                let a = a.trim_start_matches('0');
                let b = b.trim_start_matches('0');
                a.len().cmp(&b.len()).then_with(|| a.cmp(b))
            }
            (true, false) => CmpOrdering::Less,
            (false, true) => CmpOrdering::Greater,
            (false, false) => a.cmp(b),
        }
    }
}

impl std::fmt::Display for SemVer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.core[0], self.core[1], self.core[2])?;
        if self.is_prerelease() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> CmpOrdering {
        self.core
            .cmp(&other.core)
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => CmpOrdering::Equal,
                (true, false) => CmpOrdering::Greater,
                (false, true) => CmpOrdering::Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(other.pre.iter()) {
                        let ord = SemVer::cmp_prerelease_id(a, b);
                        if ord != CmpOrdering::Equal {
                            return ord;
                        }
                    }
                    self.pre.len().cmp(&other.pre.len())
                }
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<CmpOrdering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone)]
struct ReleaseCandidate {
    version: SemVer,
    tag: String,
    name: String,
    published_at: String,
    prerelease: bool,
    apk_name: Option<String>,
    apk_url: Option<String>,
    apk_size: Option<u64>,
}

fn release_candidate(release: &Value) -> Option<ReleaseCandidate> {
    if release.get("draft").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let tag = release
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if tag.is_empty() {
        return None;
    }
    let version = SemVer::parse(&tag)?;
    if !tag
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return None;
    }
    let prerelease = version.is_prerelease()
        || release
            .get("prerelease")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let name = release
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&tag)
        .to_string();
    let published_at = release
        .get("published_at")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut apk: Option<(bool, String, String, Option<u64>)> = None;
    if let Some(assets) = release.get("assets").and_then(Value::as_array) {
        for asset in assets {
            let Some(asset_name) = asset.get("name").and_then(Value::as_str) else {
                continue;
            };
            if !asset_name.to_ascii_lowercase().ends_with(".apk") {
                continue;
            }
            let Some(url) = asset.get("browser_download_url").and_then(Value::as_str) else {
                continue;
            };
            if !url.starts_with("https://github.com/beyondreasonn/SecretVault/releases/download/") {
                continue;
            }
            let size = asset.get("size").and_then(Value::as_u64);
            let preferred = asset_name.to_ascii_lowercase().contains("arm64");
            if apk.is_none() || (preferred && !apk.as_ref().is_some_and(|a| a.0)) {
                apk = Some((preferred, asset_name.to_string(), url.to_string(), size));
                if preferred {
                    break;
                }
            }
        }
    }
    let (apk_name, apk_url, apk_size) = match apk {
        Some((_, name, url, size)) => (Some(name), Some(url), size),
        None => (None, None, None),
    };
    Some(ReleaseCandidate {
        version,
        tag,
        name,
        published_at,
        prerelease,
        apk_name,
        apk_url,
        apk_size,
    })
}

/// Evaluates GitHub releases (as returned by the public releases API) against
/// the installed app version. Prefers the highest stable semver release; if a
/// repository has only prereleases, the highest prerelease is used. Draft
/// releases are ignored and links are restricted to the official repository.
pub fn evaluate_releases(current_version: &str, releases: &Value) -> Result<Value> {
    let current = SemVer::parse(current_version).ok_or_else(|| {
        SvError::invalid(format!(
            "current_version is not a semantic version: {current_version}"
        ))
    })?;
    let list = releases
        .as_array()
        .ok_or_else(|| SvError::invalid("releases must be a JSON array"))?;
    let mut candidates: Vec<ReleaseCandidate> = list.iter().filter_map(release_candidate).collect();
    let stable = candidates.iter().any(|c| !c.prerelease);
    if stable {
        candidates.retain(|c| !c.prerelease);
    }
    let latest = candidates.into_iter().max_by(|a, b| {
        a.version
            .cmp(&b.version)
            .then_with(|| a.published_at.cmp(&b.published_at))
    });
    let mut out = Map::new();
    out.insert("current_version".into(), Value::String(current.to_string()));
    let Some(latest) = latest else {
        out.insert("update_available".into(), Value::Bool(false));
        out.insert("status".into(), Value::String("no_release".into()));
        out.insert("latest_version".into(), Value::Null);
        out.insert("latest_tag".into(), Value::Null);
        out.insert("latest_name".into(), Value::Null);
        out.insert("release_url".into(), Value::Null);
        out.insert("published_at".into(), Value::Null);
        out.insert("prerelease".into(), Value::Null);
        out.insert("apk_name".into(), Value::Null);
        out.insert("apk_url".into(), Value::Null);
        out.insert("apk_size".into(), Value::Null);
        out.insert(
            "message".into(),
            Value::String("No published GitHub releases were found yet.".into()),
        );
        return Ok(Value::Object(out));
    };
    let update_available = latest.version > current;
    let status = if update_available {
        "update_available"
    } else if latest.version == current {
        "up_to_date"
    } else {
        "ahead"
    };
    let release_url = format!(
        "https://github.com/beyondreasonn/SecretVault/releases/tag/{}",
        latest.tag
    );
    let message = match status {
        "update_available" => format!(
            "Update available: v{latest} is the latest public release.",
            latest = latest.version
        ),
        "up_to_date" => format!(
            "Up to date: v{latest} is the latest public release.",
            latest = latest.version
        ),
        _ => format!(
            "Installed v{current} is newer than the latest public release (v{latest}).",
            latest = latest.version
        ),
    };
    out.insert("update_available".into(), Value::Bool(update_available));
    out.insert("status".into(), Value::String(status.into()));
    out.insert(
        "latest_version".into(),
        Value::String(latest.version.to_string()),
    );
    out.insert("latest_tag".into(), Value::String(latest.tag));
    out.insert("latest_name".into(), Value::String(latest.name));
    out.insert("release_url".into(), Value::String(release_url));
    out.insert("published_at".into(), Value::String(latest.published_at));
    out.insert("prerelease".into(), Value::Bool(latest.prerelease));
    out.insert(
        "apk_name".into(),
        latest.apk_name.map(Value::String).unwrap_or(Value::Null),
    );
    out.insert(
        "apk_url".into(),
        latest.apk_url.map(Value::String).unwrap_or(Value::Null),
    );
    out.insert(
        "apk_size".into(),
        latest
            .apk_size
            .map(|n| Value::Number(n.into()))
            .unwrap_or(Value::Null),
    );
    out.insert("message".into(), Value::String(message));
    Ok(Value::Object(out))
}

/// Moves a fully written sibling temp file into place. Without overwrite, an
/// existing destination is never replaced: a hard link is created atomically
/// (fails with AlreadyExists if the name exists), with a create-new copy
/// fallback for filesystems that do not support hard links.
pub(crate) fn finalize_export_file(
    temp_path: &Path,
    dest_path: &Path,
    overwrite: bool,
) -> Result<()> {
    let conflict = || {
        SvError::conflict(
            "a file already exists at that destination; choose another name or approve overwrite",
        )
    };
    if overwrite {
        return fs::rename(temp_path, dest_path).map_err(SvError::io);
    }
    match fs::hard_link(temp_path, dest_path) {
        Ok(()) => {
            let _ = fs::remove_file(temp_path);
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(conflict()),
        Err(_) => {
            let mut input = fs::File::open(temp_path)?;
            let mut opts = fs::OpenOptions::new();
            opts.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let mut output = match opts.open(dest_path) {
                Ok(file) => file,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    return Err(conflict());
                }
                Err(e) => return Err(SvError::io(e)),
            };
            if let Err(e) = std::io::copy(&mut input, &mut output) {
                drop(output);
                let _ = fs::remove_file(dest_path);
                return Err(SvError::io(e));
            }
            output.sync_all().ok();
            drop(output);
            let _ = fs::remove_file(temp_path);
            Ok(())
        }
    }
}

pub fn dispatch_data(op: &str, args: &Value) -> Result<Value> {
    match op {
        "util.operation_id" | "operation.new_id" => {
            let prefix = arg_str(args, "prefix").unwrap_or("op");
            let id = new_operation_id(prefix);
            Ok(json!({"id": id, "operation_id": id}))
        }
        "util.sanitize_filename" => {
            let raw = arg_str(args, "filename")
                .or_else(|| arg_str(args, "suggested"))
                .unwrap_or("");
            let fallback = arg_str(args, "fallback").unwrap_or("file");
            Ok(json!({"filename": sanitize_export_filename(raw, fallback)}))
        }
        "util.unique_export_path" => {
            let dir = required_str(args, "dir")?;
            let suggested = arg_str(args, "suggested")
                .or_else(|| arg_str(args, "filename"))
                .unwrap_or("");
            let fallback = arg_str(args, "fallback").unwrap_or("file");
            let prefix = arg_str(args, "prefix").unwrap_or("");
            let extension = arg_str(args, "extension").unwrap_or("");
            let path = unique_path_in(Path::new(&dir), suggested, fallback, prefix, extension)?;
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("file")
                .to_string();
            Ok(json!({"path": path.display().to_string(), "filename": name}))
        }
        "util.temp_path" => {
            let dir = required_str(args, "dir")?;
            let prefix = arg_str(args, "prefix").unwrap_or("tmp");
            let extension = arg_str(args, "extension").unwrap_or("");
            let path = temp_path(Path::new(&dir), prefix, extension)?;
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("tmp")
                .to_string();
            Ok(json!({"path": path.display().to_string(), "filename": name}))
        }
        "util.cancel_marker" => {
            let cache_dir = required_str(args, "cache_dir")?;
            let path = cancel_marker_path(Path::new(&cache_dir))?;
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("cancel")
                .to_string();
            Ok(json!({"path": path.display().to_string(), "filename": name}))
        }
        "cache.cleanup" => {
            let cache_dir = required_str(args, "cache_dir")?;
            let max_age_ms = opt_i64(args, "max_age_ms", 24 * 60 * 60 * 1000);
            let all = opt_bool(args, "all", false);
            cleanup_cache(Path::new(&cache_dir), max_age_ms, all)
        }
        "settings.normalize" => {
            let input = args.get("settings").unwrap_or(args);
            Ok(normalize_settings(input))
        }
        "mcp.service_status" => Ok(compose_mcp_service_status(args)),
        "updates.evaluate" => {
            let current = arg_str(args, "current_version")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(env!("CARGO_PKG_VERSION"));
            let parsed;
            let releases = if let Some(raw) = args.get("releases_json").and_then(Value::as_str) {
                parsed = serde_json::from_str::<Value>(raw)
                    .map_err(|_| SvError::invalid("releases_json is not valid JSON"))?;
                &parsed
            } else if let Some(value) = args.get("releases") {
                value
            } else {
                return Err(SvError::invalid("releases_json or releases is required"));
            };
            evaluate_releases(current, releases)
        }
        _ => Err(SvError::new(
            "unknown_operation",
            format!("unknown utility operation: {op}"),
        )),
    }
}

pub fn dispatch(op: &str, args: &Value) -> Value {
    match dispatch_data(op, args) {
        Ok(data) => json!({"ok": true, "data": data}),
        Err(e) => json!({"ok": false, "error": e.body()}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_names_are_single_safe_segments() {
        assert_eq!(sanitize_export_filename("../../etc/passwd", "x"), "passwd");
        assert_eq!(
            sanitize_export_filename("My report (final).pdf", "x"),
            "My_report__final_.pdf"
        );
        assert_eq!(
            sanitize_export_filename("..", "fallback.txt"),
            "fallback.txt"
        );
        assert_eq!(sanitize_export_filename("", ""), "file");
        assert!(!sanitize_export_filename("a/b\\c", "f").contains('/'));
        let long = format!("{}.txt", "a".repeat(300));
        let clean = sanitize_export_filename(&long, "f");
        assert!(clean.chars().count() <= 120);
        assert!(clean.ends_with(".txt"));
    }

    #[test]
    fn operation_and_cancel_ids_are_valid_and_unique() {
        let a = new_operation_id("file capture/../../");
        let b = new_operation_id("file capture/../../");
        assert_ne!(a, b);
        assert!(a.len() <= 128);
        assert!(a
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        assert!(new_operation_id("").starts_with("op_"));
    }

    #[test]
    fn unique_export_paths_do_not_collide() {
        let dir = tempfile::tempdir().unwrap();
        let first = unique_path_in(dir.path(), "My Project", "project", "export_", ".zip").unwrap();
        fs::write(&first, b"x").unwrap();
        let second =
            unique_path_in(dir.path(), "My Project", "project", "export_", ".zip").unwrap();
        assert_ne!(first, second);
        assert!(!second.exists());
        assert!(second.to_string_lossy().ends_with(".zip"));
        assert!(!second.to_string_lossy().contains("My Project"));
    }

    #[test]
    fn cache_cleanup_respects_age_prefix_and_all_mode() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("import_old"), b"12345").unwrap();
        fs::write(root.join("keep.txt"), b"keep").unwrap();
        fs::create_dir_all(root.join("exported")).unwrap();
        fs::write(root.join("exported").join("old.bin"), b"old").unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(48 * 3600);
        let set_old = |p: &Path| {
            let f = fs::File::options().write(true).open(p).unwrap();
            f.set_modified(old).unwrap();
        };
        set_old(&root.join("import_old"));
        set_old(&root.join("exported").join("old.bin"));
        let stats = cleanup_cache(root, 24 * 3600 * 1000, false).unwrap();
        assert_eq!(stats["removed_files"], 2);
        assert!(!root.join("import_old").exists());
        assert!(!root.join("exported").join("old.bin").exists());
        assert!(root.join("keep.txt").exists());
        fs::write(root.join("keep.txt"), b"still here").unwrap();
        let all = cleanup_cache(root, 24 * 3600 * 1000, true).unwrap();
        assert!(all["removed_files"].as_u64().unwrap() >= 1);
        assert!(!root.join("keep.txt").exists());
    }

    #[test]
    fn semantic_version_ordering_handles_prefixes_prereleases_and_build() {
        assert_eq!(SemVer::parse(" v0.2.0 ").unwrap().to_string(), "0.2.0");
        assert_eq!(SemVer::parse("0.2").unwrap().to_string(), "0.2.0");
        assert_eq!(SemVer::parse("0.2.0+build.5").unwrap().to_string(), "0.2.0");
        assert!(SemVer::parse("0.3.0").unwrap() > SemVer::parse("0.2.9").unwrap());
        assert!(SemVer::parse("0.2.0").unwrap() > SemVer::parse("0.2.0-rc.1").unwrap());
        assert!(SemVer::parse("0.2.0-beta.2").unwrap() > SemVer::parse("0.2.0-beta.1").unwrap());
        assert!(SemVer::parse("0.2.0-beta.10").unwrap() > SemVer::parse("0.2.0-beta.2").unwrap());
        assert!(SemVer::parse("0.2.0-alpha").unwrap() < SemVer::parse("0.2.0-beta").unwrap());
        assert!(SemVer::parse("not-a-version").is_none());
        assert!(SemVer::parse("0.2.0-").is_none());
        assert!(SemVer::parse("1.2.3.4").is_none());
    }

    #[test]
    fn release_evaluation_reports_update_up_to_date_ahead_and_prerelease() {
        let releases = json!([
            {
                "tag_name": "v0.4.0-beta.1",
                "name": "0.4.0 beta",
                "draft": false,
                "prerelease": true,
                "published_at": "2026-04-01T00:00:00Z"
            },
            {
                "tag_name": "v0.3.0",
                "name": "SecretVault v0.3.0",
                "draft": false,
                "prerelease": false,
                "published_at": "2026-03-01T00:00:00Z",
                "assets": [{
                    "name": "SecretVault-0.3.0-arm64-release.apk",
                    "browser_download_url": "https://github.com/beyondreasonn/SecretVault/releases/download/v0.3.0/SecretVault-0.3.0-arm64-release.apk",
                    "size": 5123456
                }]
            },
            {
                "tag_name": "v0.5.0",
                "name": "Draft",
                "draft": true,
                "prerelease": false,
                "published_at": "2026-05-01T00:00:00Z"
            }
        ]);
        let available = evaluate_releases("0.2.0", &releases).unwrap();
        assert_eq!(available["update_available"], true);
        assert_eq!(available["status"], "update_available");
        assert_eq!(available["latest_version"], "0.3.0");
        assert_eq!(available["latest_tag"], "v0.3.0");
        assert_eq!(
            available["release_url"],
            "https://github.com/beyondreasonn/SecretVault/releases/tag/v0.3.0"
        );
        assert_eq!(
            available["apk_url"],
            "https://github.com/beyondreasonn/SecretVault/releases/download/v0.3.0/SecretVault-0.3.0-arm64-release.apk"
        );
        assert_eq!(available["apk_size"], 5_123_456);

        let current = evaluate_releases("0.3.0", &releases).unwrap();
        assert_eq!(current["update_available"], false);
        assert_eq!(current["status"], "up_to_date");

        let ahead = evaluate_releases("0.4.0", &releases).unwrap();
        assert_eq!(ahead["update_available"], false);
        assert_eq!(ahead["status"], "ahead");
        assert!(ahead["message"].as_str().unwrap().contains("newer"));

        let prerelease_only = json!([{
            "tag_name": "v0.2.1-rc.1",
            "name": "RC",
            "draft": false,
            "prerelease": true,
            "published_at": "2026-02-01T00:00:00Z",
            "assets": [{
                "name": "SecretVault-0.2.1-rc.1.apk",
                "browser_download_url": "https://evil.example/SecretVault.apk",
                "size": 1
            }]
        }]);
        let pre = evaluate_releases("0.2.0", &prerelease_only).unwrap();
        assert_eq!(pre["update_available"], true);
        assert_eq!(pre["latest_version"], "0.2.1-rc.1");
        assert!(pre["apk_url"].is_null());
        assert_eq!(pre["prerelease"], true);

        let none = evaluate_releases("0.2.0", &json!([])).unwrap();
        assert_eq!(none["status"], "no_release");
        assert_eq!(none["update_available"], false);
        assert_eq!(none["latest_version"], Value::Null);
        assert!(evaluate_releases("0.2.0", &json!({"message": "rate limited"})).is_err());
        assert!(evaluate_releases("bad", &releases).is_err());
    }

    #[test]
    fn updates_dispatch_accepts_github_api_json_string() {
        let raw = r#"[{"tag_name":"v0.2.0","name":"SecretVault v0.2.0","draft":false,"prerelease":false,"published_at":"2026-12-25T00:00:00Z","assets":[]}]"#;
        let res = dispatch(
            "updates.evaluate",
            &json!({"current_version": "0.2.0", "releases_json": raw}),
        );
        assert_eq!(res["ok"], true, "{res}");
        assert_eq!(res["data"]["status"], "up_to_date");
        assert_eq!(res["data"]["latest_tag"], "v0.2.0");
        let bad = dispatch(
            "updates.evaluate",
            &json!({"current_version": "0.2.0", "releases_json": "not json"}),
        );
        assert_eq!(bad["ok"], false);
        assert_eq!(bad["error"]["code"], "invalid_input");
    }

    #[test]
    fn settings_normalization_defaults_and_drops_unknown() {
        let out =
            normalize_settings(&json!({"theme": " LIGHT ", "haptics": false, "sounds": true}));
        assert_eq!(out["theme"], "light");
        assert_eq!(out["haptics"], false);
        assert_eq!(out["large_text"], false);
        assert_eq!(out["reduce_motion"], false);
        assert_eq!(out["privacy_mode"], true);
        assert!(out.get("sounds").is_none());
        let bad = normalize_settings(&json!({"theme": 9, "haptics": "yes"}));
        assert_eq!(bad["theme"], "dark");
        assert_eq!(bad["haptics"], true);
    }

    #[test]
    fn mcp_status_note_is_honest_about_stale_enabled_state() {
        let stopped = compose_mcp_service_status(&json!({
            "native": {"ok": true, "data": {"running": false, "port": 8765, "endpoint": "http://127.0.0.1:8765/mcp"}},
            "enabled": true,
            "boot_recovery": true,
            "last_error": ""
        }));
        assert_eq!(stopped["running"], false);
        assert_eq!(stopped["port"], 0);
        assert_eq!(stopped["endpoint"], "");
        assert_eq!(stopped["service_enabled"], true);
        assert_eq!(stopped["boot_recovery"], true);
        assert!(stopped["note"]
            .as_str()
            .unwrap()
            .contains("starting or was stopped"));

        let failed = compose_mcp_service_status(&json!({
            "native": {},
            "enabled": false,
            "last_error": "keystore unavailable"
        }));
        assert!(failed["note"]
            .as_str()
            .unwrap()
            .contains("keystore unavailable"));

        let live = compose_mcp_service_status(&json!({
            "native": {"ok": true, "data": {"running": true, "port": 9000, "endpoint": "http://127.0.0.1:9000/mcp", "active_clients": 2}},
            "enabled": true,
            "boot_recovery": false,
            "last_error": ""
        }));
        assert_eq!(live["running"], true);
        assert_eq!(live["port"], 9000);
        assert_eq!(live["active_clients"], 2);
        assert_eq!(live["service_enabled"], true);
    }
}
