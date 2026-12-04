//! Reuse Codex's platform sandbox without exposing the provider login or config.
//! The helper must enforce the policy or refuse execution; there is no raw fallback.
use super::{Result, configured};
use crate::tools::{e, policy::Grant};
use serde_json::{Value, json};
use std::{ffi::OsString, fs, path::PathBuf, time::Duration};

pub(in crate::tools) fn scoped(grant: &Grant, args: &[String]) -> Result<Value> {
    // Recheck the pathname used by an external process against the approved handle.
    let _verified =
        crate::tools::policy::open_verified(grant.path.clone(), grant.identity.clone())?;
    let profile = code_one_protocol::profile()
        .map_err(e)?
        .canonicalize()
        .map_err(e)?;
    let cache = profile.join("build-cache");
    fs::create_dir_all(&cache).map_err(e)?;
    if cache.canonicalize().map_err(e)? != cache {
        return Err("The build cache changed. Remove its symlink before running commands.".into());
    }
    // Cache contents are writable by previous commands. Never follow a cached
    // tmp symlink in the privileged host when preparing the next command.
    let tmp = tempfile::Builder::new()
        .prefix("run-")
        .tempdir_in(&cache)
        .map_err(e)?;
    let config = tempfile::tempdir().map_err(e)?;
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .ok_or("Cannot locate the installed developer tools")?;
    let private = [
        profile,
        home.join(".ssh"),
        home.join(".aws"),
        home.join(".codex"),
        home.join("Library/Keychains"),
    ];
    let mut paths = vec![
        home.join(".cargo/bin"),
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ];
    paths.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    let search = std::env::join_paths(&paths).map_err(e)?;
    let mut policy = String::from(
        "[permissions.code-one]\nextends = \":workspace\"\n[permissions.code-one.filesystem]\n\":root\" = \"deny\"\n\":minimal\" = \"read\"\n\":tmpdir\" = \"deny\"\n\":slash_tmp\" = \"deny\"\n",
    );
    // JSON string escaping is also valid for these TOML basic strings. Canonicalize
    // tool paths so installing a tool through a symlink does not widen its grant.
    let mut reads = std::collections::BTreeSet::new();
    for path in paths.into_iter().chain([
        home.join(".rustup"),
        PathBuf::from("/opt/homebrew"),
        PathBuf::from("/usr/local"),
        PathBuf::from("/Library/Developer"),
        PathBuf::from("/Library/Frameworks"),
        PathBuf::from("/Applications/Xcode.app"),
    ]) {
        if path.is_absolute()
            && path.is_dir()
            && let Ok(path) = path.canonicalize()
            && path != home
            && path.parent().is_some()
            && !home.starts_with(&path)
            && !private
                .iter()
                .any(|p| p.starts_with(&path) || path.starts_with(p))
            && !grant.path.starts_with(&path)
            && !path.starts_with(&grant.path)
        {
            reads.insert(path);
        }
    }
    for path in reads {
        policy.push_str(&format!(
            "{} = \"read\"\n",
            json!(path.to_str().ok_or("Invalid tool path")?)
        ));
    }
    for path in private {
        policy.push_str(&format!(
            "{} = \"deny\"\n",
            json!(path.to_str().ok_or("Invalid private path")?)
        ));
    }
    policy.push_str(&format!(
        "{} = \"write\"\n[permissions.code-one.network]\nenabled = true\n",
        json!(cache.to_str().ok_or("Invalid build cache path")?)
    ));
    fs::write(config.path().join("config.toml"), policy).map_err(e)?;
    let mut command = vec![
        crate::provider::sandbox_executable()
            .into_os_string()
            .into_string()
            .map_err(|_| "Invalid sandbox helper path")?,
        "sandbox".into(),
        "-P".into(),
        "code-one".into(),
        "-C".into(),
        grant
            .path
            .to_str()
            .ok_or("Invalid working directory")?
            .into(),
        "--".into(),
    ];
    command.extend_from_slice(args);
    let env: Vec<(OsString, OsString)> = vec![
        ("CODEX_HOME".into(), config.path().into()),
        ("HOME".into(), cache.clone().into()),
        ("USERPROFILE".into(), cache.clone().into()),
        ("CARGO_HOME".into(), cache.join("cargo").into()),
        ("RUSTUP_HOME".into(), home.join(".rustup").into()),
        ("TMPDIR".into(), tmp.path().into()),
        ("TEMP".into(), tmp.path().into()),
        ("TMP".into(), tmp.path().into()),
        ("PATH".into(), search),
    ];
    configured(&grant.path, &command, &env, Duration::from_secs(300)).map_err(|reason| format!(
        "Build command failed in the sandbox: {reason}. If Codex is unavailable, install a current CLI or set CODE_ONE_CODEX_BIN. No unrestricted fallback was used."
    ))
}
