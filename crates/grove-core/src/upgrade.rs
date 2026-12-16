//! In-place self-update for Grove. Named `upgrade`, not `update`, to avoid confusion with `gui::update`.

use fs_err as fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum UpgradeError {
    #[error("parse release json")]
    ParseReleaseJson(#[source] serde_json::Error),
    #[error("release json missing tag_name")]
    MissingTagName,
    #[error("parse semver from tag {tag}")]
    Semver {
        tag: String,
        #[source]
        source: semver::Error,
    },
    #[error("github releases request failed")]
    ReleasesRequest(#[source] Box<ureq::Error>),
    #[error("read github response body")]
    ReadReleaseBody(#[source] std::io::Error),
    #[error("releases json is not an array")]
    ReleasesNotArray,
    #[error("parse releases json")]
    ParseReleasesJson(#[source] serde_json::Error),
    #[error("github releases list request failed")]
    ReleasesListRequest(#[source] Box<ureq::Error>),
    #[error("read github releases list body")]
    ReadReleasesListBody(#[source] std::io::Error),
    #[error("unknown install method — cannot self-update")]
    UnknownInstallMethod,
    #[error(
        "git and cargo are required to update from source. Reinstall with:\n  \
         curl -fsSL https://raw.githubusercontent.com/gitfudge0/grove/main/install.sh | sh"
    )]
    MissingBuildTools,
    #[error("create temp dir")]
    CreateTempDir(#[source] std::io::Error),
    /// A tag was moved between the API response and the clone.
    #[error(
        "release {tag} points at commit {expected} but the clone is at {actual} — refusing to build"
    )]
    CommitMismatch {
        tag: String,
        expected: String,
        actual: String,
    },
    #[error("release asset url is not https: {0}")]
    AssetUrlNotHttps(String),
    #[error("refusing to download release asset from {0}")]
    AssetHostNotAllowed(String),
    #[error("download release asset")]
    DownloadAsset(#[source] Box<ureq::Error>),
    #[error("redirect without a Location header")]
    RedirectWithoutLocation,
    #[error("read release asset body")]
    ReadAssetBody(#[source] std::io::Error),
    #[error("too many redirects downloading release asset")]
    TooManyRedirects,
    #[error("empty .sha256 file")]
    EmptyChecksumFile,
    #[error("malformed sha256 digest in checksum file")]
    MalformedChecksum,
    #[error("release has no .dmg asset")]
    NoDmgAsset,
    #[error("Could not replace the installed Grove executable. Update it using your package manager. {0}")]
    ReplaceBinary(#[source] std::io::Error),
    #[error("current_exe")]
    CurrentExe(#[source] std::io::Error),
    #[error("could not resolve running .app bundle from {0}")]
    NoAppBundle(String),
    #[error("download dmg")]
    DownloadDmg(#[source] Box<UpgradeError>),
    #[error("download dmg checksum")]
    DownloadDmgChecksum(#[source] Box<UpgradeError>),
    #[error("downloaded dmg does not match its published sha256 — refusing to install")]
    ChecksumMismatch,
    #[error("write dmg file")]
    WriteDmg(#[source] std::io::Error),
    #[error("read mounted volume")]
    ReadMountedVolume(#[source] std::io::Error),
    #[error("no .app found in mounted dmg")]
    NoAppInDmg,
    #[error("failed to spawn {what}")]
    Spawn {
        what: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{what} failed: {stderr}")]
    Command { what: String, stderr: String },
}

pub type Result<T, E = UpgradeError> = std::result::Result<T, E>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallMethod {
    Source,
    Dmg,
    /// Upgraded via the same source-rebuild path as `Source`.
    Deb,
    Unknown,
}

#[derive(Debug, Clone)]
pub struct Release {
    pub version: semver::Version,
    pub tag: String,
    pub html_url: String,
    pub body: String,
    pub dmg_url: Option<String>,
    /// `None` means the release has no checksum to verify against (see `apply_dmg`).
    pub dmg_sha256_url: Option<String>,
    /// A 40-char hex SHA is verified against the cloned HEAD in `apply_source`; a branch name is not.
    pub target_commitish: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Downloading,
    Building,
    Installing,
    Done,
}

/// Pure and platform-injected so it tests on any host.
fn classify_path(exe: &Path, target_os: &str) -> InstallMethod {
    let s = exe.to_string_lossy();
    if s.contains("/.cargo/bin/") {
        InstallMethod::Source
    } else if s.contains("/Contents/MacOS/") {
        InstallMethod::Dmg
    } else if target_os == "linux" {
        InstallMethod::Deb
    } else {
        InstallMethod::Unknown
    }
}

pub fn detect() -> InstallMethod {
    match std::env::current_exe() {
        Ok(p) => {
            let canonical = fs::canonicalize(&p).unwrap_or(p);
            classify_path(&canonical, std::env::consts::OS)
        }
        Err(_) => InstallMethod::Unknown,
    }
}

fn parse_release(json: &str) -> Result<Release> {
    parse_release_for_arch(json, std::env::consts::ARCH)
}

fn parse_release_for_arch(json: &str, arch: &str) -> Result<Release> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(UpgradeError::ParseReleaseJson)?;
    let tag = v
        .get("tag_name")
        .and_then(|t| t.as_str())
        .ok_or(UpgradeError::MissingTagName)?
        .to_string();
    let version = semver::Version::parse(tag.trim_start_matches('v')).map_err(|source| {
        UpgradeError::Semver {
            tag: tag.clone(),
            source,
        }
    })?;
    let html_url = v
        .get("html_url")
        .and_then(|u| u.as_str())
        .unwrap_or("")
        .to_string();
    let body = v
        .get("body")
        .and_then(|b| b.as_str())
        .unwrap_or("")
        .to_string();
    let target_commitish = v
        .get("target_commitish")
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .to_string();
    let empty = Vec::new();
    let assets = v.get("assets").and_then(|a| a.as_array()).unwrap_or(&empty);
    let url_of = |want: &str| -> Option<String> {
        assets.iter().find_map(|asset| {
            let name = asset.get("name").and_then(|n| n.as_str())?;
            (name == want)
                .then(|| asset.get("browser_download_url").and_then(|u| u.as_str()))
                .flatten()
                .map(String::from)
        })
    };
    // Prefer the current CPU's package; never offer the other architecture's DMG.
    let arch_suffix = match arch {
        "aarch64" => "-macos-arm64.dmg",
        "x86_64" => "-macos-x86_64.dmg",
        _ => "-unsupported-architecture.dmg",
    };
    let dmg_name = assets
        .iter()
        .filter_map(|asset| asset.get("name").and_then(|name| name.as_str()))
        .find(|name| name.ends_with(arch_suffix))
        .or_else(|| {
            assets
                .iter()
                .filter_map(|asset| asset.get("name").and_then(|name| name.as_str()))
                .find(|name| name.ends_with(".dmg") && !name.contains("-macos-"))
        })
        .map(String::from);
    let dmg_url = dmg_name.as_deref().and_then(url_of);
    // Only counts when it sits beside the exact file we're about to download.
    let dmg_sha256_url = dmg_name
        .as_deref()
        .and_then(|n| url_of(&format!("{n}.sha256")));
    Ok(Release {
        version,
        tag,
        html_url,
        body,
        dmg_url,
        dmg_sha256_url,
        target_commitish,
    })
}

/// Whether this install can apply the attached assets through its existing update path.
pub fn release_installable(method: InstallMethod, release: &Release) -> bool {
    match method {
        InstallMethod::Dmg => release
            .dmg_url
            .as_deref()
            .is_some_and(|url| check_asset_url(url).is_ok()),
        // These methods rebuild the tagged source instead of downloading a package.
        InstallMethod::Source | InstallMethod::Deb => true,
        InstallMethod::Unknown => false,
    }
}

pub fn update_available(current: &str, release: &Release, skipped: Option<&str>) -> bool {
    let Ok(cur) = semver::Version::parse(current.trim_start_matches('v')) else {
        return false;
    };
    if release.version <= cur {
        return false;
    }
    if skipped == Some(release.tag.as_str()) {
        return false;
    }
    true
}

/// Blocks the calling thread — call from a background thread, never the UI thread.
pub fn latest() -> Result<Release> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(5)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(30)))
        .build()
        .into();
    let body = agent
        .get("https://api.github.com/repos/gitfudge0/grove/releases/latest")
        .header("User-Agent", "grove")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| {
            tracing::warn!(error = %e, "upgrade: github releases request failed");
            UpgradeError::ReleasesRequest(Box::new(e))
        })?
        .body_mut()
        .read_to_string()
        .map_err(|e| UpgradeError::ReadReleaseBody(e.into_io()))?;
    let release = parse_release(&body);
    match &release {
        Ok(r) => {
            tracing::info!(current = env!("CARGO_PKG_VERSION"), latest = %r.version, "upgrade: version check result");
        }
        Err(e) => tracing::warn!(error = %e, "upgrade: failed to parse latest release"),
    }
    release
}

/// Runs on a background thread (blocking).
pub fn apply(
    method: InstallMethod,
    release: &Release,
    progress: &(dyn Fn(Stage) + Send + Sync),
) -> Result<()> {
    tracing::info!(method = ?method, tag = %release.tag, "upgrade: applying update");
    let result = match method {
        InstallMethod::Source | InstallMethod::Deb => apply_source(release, progress),
        InstallMethod::Dmg => apply_dmg(release, progress),
        InstallMethod::Unknown => Err(UpgradeError::UnknownInstallMethod),
    };
    match &result {
        Ok(()) => tracing::info!(tag = %release.tag, "upgrade: update applied successfully"),
        Err(e) => tracing::warn!(error = %e, tag = %release.tag, "upgrade: update failed"),
    }
    result
}

fn have(bin: &str) -> bool {
    Command::new(bin)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

// Stage beside the running executable so the launcher, desktop and next
// local server all resolve to the same build. Never truncate a running image.
fn replace_binary(source: &Path, destination: &Path) -> std::io::Result<()> {
    let directory = destination
        .parent()
        .ok_or(std::io::ErrorKind::InvalidInput)?;
    let staged = tempfile::NamedTempFile::new_in(directory)?;
    fs::copy(source, staged.path())?;
    staged.as_file().sync_all()?;
    staged.persist(destination).map_err(|err| err.error)?;
    Ok(())
}

fn apply_source(release: &Release, progress: &(dyn Fn(Stage) + Send + Sync)) -> Result<()> {
    if !have("git") || !have("cargo") {
        return Err(UpgradeError::MissingBuildTools);
    }

    // Unpredictable name: a predictable `/tmp/grove-upgrade-{pid}` path is pre-creatable by any other local user.
    let tmp_dir = tempfile::Builder::new()
        .prefix("grove-upgrade-")
        .tempdir()
        .map_err(UpgradeError::CreateTempDir)?;
    let tmp = tmp_dir.path();
    let result = (|| -> Result<()> {
        progress(Stage::Downloading);
        run(
            Command::new("git").args([
                "clone",
                "--depth",
                "1",
                "--branch",
                &release.tag,
                "https://github.com/gitfudge0/grove.git",
                &tmp.to_string_lossy(),
            ]),
            "git clone",
        )?;

        // A tag is mutable on the server, so when the release names an immutable commit, pin to it.
        if let Some(expected) = commit_to_verify(&release.target_commitish) {
            let head = capture(
                Command::new("git").args(["-C", &tmp.to_string_lossy(), "rev-parse", "HEAD"]),
                "git rev-parse HEAD",
            )?;
            let head = head.trim();
            if !head.eq_ignore_ascii_case(expected) {
                return Err(UpgradeError::CommitMismatch {
                    tag: release.tag.clone(),
                    expected: expected.to_string(),
                    actual: head.to_string(),
                });
            }
        }

        progress(Stage::Building);
        run(
            Command::new("cargo")
                .args(["install", "--path"])
                .arg(tmp)
                .arg("--root")
                .arg(tmp.join("installed"))
                .args(["--bin", "grove", "--locked"]),
            "cargo install",
        )?;

        progress(Stage::Installing);
        let exe = std::env::current_exe().map_err(UpgradeError::CurrentExe)?;
        replace_binary(
            &tmp.join("installed/bin")
                .join(format!("grove{}", std::env::consts::EXE_SUFFIX)),
            &exe,
        )
        .map_err(UpgradeError::ReplaceBinary)?;
        progress(Stage::Done);
        Ok(())
    })();
    result
}

/// A branch name (e.g. `main`) says nothing about which commit the tag resolves to, so those are skipped rather than failed.
fn commit_to_verify(target_commitish: &str) -> Option<&str> {
    let s = target_commitish.trim();
    (s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())).then_some(s)
}

/// GitHub serves release assets from `github.com`, which redirects to one of its asset hosts.
const ALLOWED_ASSET_HOSTS: [&str; 3] = [
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

/// `None` for anything that isn't plain `https://`.
fn https_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    let host = host.split(':').next()?;
    if host.is_empty() {
        None
    } else {
        Some(host.to_ascii_lowercase())
    }
}

fn check_asset_url(url: &str) -> Result<()> {
    let host = https_host(url).ok_or_else(|| UpgradeError::AssetUrlNotHttps(url.to_string()))?;
    if !ALLOWED_ASSET_HOSTS.contains(&host.as_str()) {
        return Err(UpgradeError::AssetHostNotAllowed(host));
    }
    Ok(())
}

const MAX_REDIRECTS: usize = 5;

fn download_agent(timeout_read: Duration) -> ureq::Agent {
    // ureq 3 bounds each receive stage, rather than resetting a socket timeout
    // after each read. Downloads therefore have this total body budget.
    ureq::Agent::config_builder()
        .proxy(None)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(timeout_read))
        .timeout_recv_body(Some(timeout_read))
        .max_redirects(0)
        .max_redirects_will_error(false)
        .build()
        .into()
}

/// Follows redirects manually so every hop is re-checked against the host allowlist.
fn download_checked(url: &str, timeout_read: Duration) -> Result<Vec<u8>> {
    let agent = download_agent(timeout_read);
    let mut url = url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        check_asset_url(&url)?;
        let resp = agent
            .get(&url)
            .header("User-Agent", "grove")
            .call()
            .map_err(|e| {
                tracing::warn!(error = %e, "upgrade: asset download failed");
                UpgradeError::DownloadAsset(Box::new(e))
            })?;
        if resp.status().is_redirection() {
            let location = resp
                .headers()
                .get("Location")
                .and_then(|value| value.to_str().ok())
                .ok_or(UpgradeError::RedirectWithoutLocation)?;
            url = resolve_location(&url, location);
            continue;
        }
        let mut buf = Vec::new();
        std::io::copy(&mut resp.into_body().into_reader(), &mut buf)
            .map_err(UpgradeError::ReadAssetBody)?;
        return Ok(buf);
    }
    Err(UpgradeError::TooManyRedirects)
}

/// Anything besides an absolute URL or root-relative path is returned verbatim so the next hop's check rejects it.
fn resolve_location(base: &str, location: &str) -> String {
    if location.contains("://") {
        return location.to_string();
    }
    if let Some(rest) = location.strip_prefix('/') {
        if let Some(host) = https_host(base) {
            return format!("https://{host}/{rest}");
        }
    }
    location.to_string()
}

fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    digest.as_ref().iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// Either a bare hex digest or the `sha256sum` format (`<digest>  <filename>`).
fn parse_sha256_file(raw: &str) -> Result<String> {
    let token = raw
        .split_whitespace()
        .next()
        .ok_or(UpgradeError::EmptyChecksumFile)?;
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(UpgradeError::MalformedChecksum);
    }
    Ok(token.to_ascii_lowercase())
}

fn apply_dmg(release: &Release, progress: &(dyn Fn(Stage) + Send + Sync)) -> Result<()> {
    let url = release.dmg_url.as_deref().ok_or(UpgradeError::NoDmgAsset)?;
    check_asset_url(url)?;

    // Resolve the running .app bundle: strip "/Contents/MacOS/<bin>".
    let exe = std::env::current_exe().map_err(UpgradeError::CurrentExe)?;
    let exe = fs::canonicalize(&exe).unwrap_or(exe);
    let exe_str = exe.to_string_lossy();
    let app_path = exe_str
        .split("/Contents/MacOS/")
        .next()
        .filter(|p| p.ends_with(".app"))
        .ok_or_else(|| UpgradeError::NoAppBundle(exe_str.to_string()))?
        .to_string();

    // Same reasoning as `apply_source`: unpredictable, holds both the image and the mount point.
    let tmp_dir = tempfile::Builder::new()
        .prefix("grove-upgrade-")
        .tempdir()
        .map_err(UpgradeError::CreateTempDir)?;
    let dmg_path = tmp_dir.path().join("grove.dmg");
    let mnt = tmp_dir.path().join("mnt");

    let result = (|| -> Result<()> {
        progress(Stage::Downloading);
        let payload = download_checked(url, Duration::from_mins(5))
            .map_err(|e| UpgradeError::DownloadDmg(Box::new(e)))?;

        // The digest is fetched through the same allowlisted, redirect-checked path as the payload.
        if let Some(sha_url) = release.dmg_sha256_url.as_deref() {
            let raw = download_checked(sha_url, Duration::from_secs(30))
                .map_err(|e| UpgradeError::DownloadDmgChecksum(Box::new(e)))?;
            let expected = parse_sha256_file(&String::from_utf8_lossy(&raw))?;
            let actual = sha256_hex(&payload);
            if actual != expected {
                tracing::warn!(expected, actual, "upgrade: dmg checksum mismatch");
                return Err(UpgradeError::ChecksumMismatch);
            }
            tracing::info!("upgrade: dmg checksum verified");
        } else {
            tracing::warn!(
                "upgrade: release publishes no .sha256 for the dmg — installing unverified"
            );
        }

        fs::write(&dmg_path, &payload).map_err(|e| {
            tracing::warn!(error = %e, path = %dmg_path.display(), "upgrade: write dmg file failed");
            UpgradeError::WriteDmg(e)
        })?;

        progress(Stage::Installing);
        fs::create_dir_all(&mnt).ok();
        run(
            Command::new("hdiutil").args([
                "attach",
                "-nobrowse",
                "-mountpoint",
                &mnt.to_string_lossy(),
                &dmg_path.to_string_lossy(),
            ]),
            "hdiutil attach",
        )?;

        // Find the .app inside the mounted volume.
        let app_in_dmg = fs::read_dir(&mnt)
            .map_err(UpgradeError::ReadMountedVolume)?
            .filter_map(std::result::Result::ok)
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|x| x == "app"))
            .ok_or(UpgradeError::NoAppInDmg)?;

        // Replace the running bundle. `ditto` preserves macOS metadata.
        let app_in_dmg_str = app_in_dmg.to_string_lossy().into_owned();
        run(
            Command::new("ditto").args([app_in_dmg_str.as_str(), app_path.as_str()]),
            "ditto copy",
        )?;

        progress(Stage::Done);
        Ok(())
    })();

    // Always detach, even on error; `tmp_dir` removes the rest on drop.
    let _ = run(
        Command::new("hdiutil").args(["detach", &mnt.to_string_lossy()]),
        "hdiutil detach",
    );
    result
}

#[derive(Debug, Clone)]
pub struct ReleaseNote {
    pub tag: String,
    pub name: String,
    pub date: String,
    pub body: String,
}

/// Elements missing `tag_name` are skipped rather than failing the whole list.
fn parse_releases(json: &str, limit: usize) -> Result<Vec<ReleaseNote>> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(UpgradeError::ParseReleasesJson)?;
    let arr = v.as_array().ok_or(UpgradeError::ReleasesNotArray)?;
    let mut out = Vec::new();
    for el in arr {
        let Some(tag) = el.get("tag_name").and_then(|t| t.as_str()) else {
            continue; // skip malformed element
        };
        let tag = tag.to_string();
        let name = el
            .get("name")
            .and_then(|n| n.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&tag)
            .to_string();
        let date = el
            .get("published_at")
            .and_then(|p| p.as_str())
            .filter(|s| s.len() >= 10)
            .map_or_default(|s| s[..10].to_string());
        let body = el
            .get("body")
            .and_then(|b| b.as_str())
            .unwrap_or("")
            .to_string();
        out.push(ReleaseNote {
            tag,
            name,
            date,
            body,
        });
        if out.len() >= limit {
            break;
        }
    }
    Ok(out)
}

/// Blocks the calling thread — call from a background thread, never the UI thread.
pub fn releases(limit: usize) -> Result<Vec<ReleaseNote>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(5)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(30)))
        .build()
        .into();
    let url = format!("https://api.github.com/repos/gitfudge0/grove/releases?per_page={limit}");
    let body = agent
        .get(&url)
        .header("User-Agent", "grove")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| UpgradeError::ReleasesListRequest(Box::new(e)))?
        .body_mut()
        .read_to_string()
        .map_err(|e| UpgradeError::ReadReleasesListBody(e.into_io()))?;
    parse_releases(&body, limit)
}

/// Strips ATX headings, normalizes list markers to `• `, trims whitespace, collapses blank runs. No inline markup.
pub fn clean_markdown(input: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut prev_blank = false;
    for raw in input.lines() {
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        let indent = &line[..line.len() - trimmed.len()];

        let cleaned = if trimmed.starts_with('#') {
            // ATX heading only when the `#` run is followed by a space.
            let after_hashes = trimmed.trim_start_matches('#');
            if after_hashes.starts_with(' ') {
                after_hashes.trim_start().to_string()
            } else {
                line.to_string()
            }
        } else if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            format!("{indent}• {rest}")
        } else {
            line.to_string()
        };

        let is_blank = cleaned.trim().is_empty();
        if is_blank && prev_blank {
            continue;
        }
        prev_blank = is_blank;
        lines.push(cleaned);
    }
    // Trim leading/trailing blank lines.
    while lines.first().is_some_and(|l| l.trim().is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

/// Like `run`, but returns the command's stdout as a `String`.
fn capture(cmd: &mut Command, what: &str) -> Result<String> {
    let out = cmd.output().map_err(|source| UpgradeError::Spawn {
        what: what.to_string(),
        source,
    })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        tracing::warn!(status = ?out.status, stderr = %stderr, what, "upgrade: command failed");
        return Err(UpgradeError::Command {
            what: what.to_string(),
            stderr: stderr.trim().to_string(),
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Run a command, mapping non-zero exit (and spawn failure) to a contextual error.
fn run(cmd: &mut Command, what: &str) -> Result<()> {
    let out = cmd.output().map_err(|source| {
        tracing::warn!(error = %source, what, "upgrade: failed to spawn command");
        UpgradeError::Spawn {
            what: what.to_string(),
            source,
        }
    })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        tracing::warn!(status = ?out.status, stderr = %stderr, what, "upgrade: command failed");
        return Err(UpgradeError::Command {
            what: what.to_string(),
            stderr: stderr.trim().to_string(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use std::path::PathBuf;

    #[test]
    fn download_agent_preserves_redirects_errors_and_streaming() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        // This local server exercises the production agent without reaching GitHub.
        // The second redirect target is closed: following it would fail this test.
        for (status, extra_headers, payload_len) in [
            ("302 Found", "Location: http://127.0.0.1:1/forbidden\r\n", 0),
            ("404 Not Found", "", 0),
            ("200 OK", "", 10 * 1024 * 1024 + 1),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/asset", listener.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                }
                write!(stream, "HTTP/1.1 {status}\r\n{extra_headers}Content-Length: {payload_len}\r\nConnection: close\r\n\r\n").unwrap();
                stream.write_all(&vec![b'x'; payload_len]).unwrap();
            });
            let response = download_agent(Duration::from_secs(5)).get(&url).call();
            match status {
                "302 Found" => assert_eq!(response.unwrap().status(), 302),
                "404 Not Found" => assert!(matches!(response, Err(ureq::Error::StatusCode(404)))),
                _ => {
                    let mut payload = Vec::new();
                    std::io::copy(
                        &mut response.unwrap().into_body().into_reader(),
                        &mut payload,
                    )
                    .unwrap();
                    assert_eq!(payload.len(), payload_len);
                    assert!(payload.iter().all(|byte| *byte == b'x'));
                }
            }
            server.join().unwrap();
        }
    }

    fn release(tag: &str) -> Release {
        Release {
            version: semver::Version::parse(tag.trim_start_matches('v')).unwrap(),
            tag: tag.to_string(),
            html_url: String::new(),
            body: String::new(),
            dmg_url: None,
            dmg_sha256_url: None,
            target_commitish: String::new(),
        }
    }

    #[test]
    fn failed_staging_preserves_the_launcher_and_success_replaces_it() {
        let dir = tempfile::tempdir().unwrap();
        let installed = dir.path().join("grove");
        let next = dir.path().join("new");
        fs::write(&installed, "old").unwrap();
        assert!(replace_binary(&next, &installed).is_err());
        assert_eq!(fs::read(&installed).unwrap(), b"old");
        fs::write(&next, "new").unwrap();
        replace_binary(&next, &installed).unwrap();
        assert_eq!(fs::read(&installed).unwrap(), b"new");
    }

    #[test]
    fn classify_cargo_bin_is_source() {
        let p = PathBuf::from("/Users/x/.cargo/bin/grove");
        assert_eq!(classify_path(&p, "macos"), InstallMethod::Source);
    }

    #[test]
    fn classify_app_bundle_is_dmg() {
        let p = PathBuf::from("/Applications/Grove.app/Contents/MacOS/grove");
        assert_eq!(classify_path(&p, "macos"), InstallMethod::Dmg);
    }

    #[test]
    fn classify_linux_usr_is_deb() {
        let p = PathBuf::from("/usr/bin/grove");
        assert_eq!(classify_path(&p, "linux"), InstallMethod::Deb);
    }

    #[test]
    fn classify_unknown_when_unrecognized_non_linux() {
        let p = PathBuf::from("/opt/weird/grove");
        assert_eq!(classify_path(&p, "macos"), InstallMethod::Unknown);
    }

    #[test]
    fn update_available_when_strictly_newer() {
        assert!(update_available("0.24.0", &release("v0.25.0"), None));
    }

    #[test]
    fn no_update_when_equal() {
        assert!(!update_available("0.24.0", &release("v0.24.0"), None));
    }

    #[test]
    fn no_update_when_older() {
        assert!(!update_available("0.24.0", &release("v0.23.0"), None));
    }

    #[test]
    fn current_with_leading_v_is_parsed() {
        assert!(update_available("v0.24.0", &release("v0.25.0"), None));
    }

    #[test]
    fn skipped_tag_suppresses_same_release() {
        assert!(!update_available(
            "0.24.0",
            &release("v0.25.0"),
            Some("v0.25.0")
        ));
    }

    #[test]
    fn newer_than_skipped_surfaces_again() {
        // User skipped v0.25.0; v0.26.0 must still surface.
        assert!(update_available(
            "0.24.0",
            &release("v0.26.0"),
            Some("v0.25.0")
        ));
    }

    #[test]
    fn prerelease_tag_parses_but_is_not_offered_to_stable() {
        // /latest excludes prereleases, but guard the comparison regardless.
        let r = release("v0.25.0-beta.1");
        assert!(!update_available("0.25.0", &r, None));
    }

    #[test]
    fn parse_release_extracts_fields_and_dmg() {
        let json = r#"{
            "tag_name": "v0.25.0",
            "html_url": "https://github.com/gitfudge0/grove/releases/tag/v0.25.0",
            "body": "notes here",
            "assets": [
                {"name": "grove_0.25.0_amd64.deb", "browser_download_url": "https://x/d.deb"},
                {"name": "Grove.dmg", "browser_download_url": "https://x/Grove.dmg"}
            ]
        }"#;
        let r = parse_release(json).unwrap();
        assert_eq!(r.tag, "v0.25.0");
        assert_eq!(r.version, semver::Version::parse("0.25.0").unwrap());
        assert_eq!(r.body, "notes here");
        assert_eq!(r.dmg_url.as_deref(), Some("https://x/Grove.dmg"));
    }

    #[test]
    fn parse_release_no_dmg_asset_yields_none() {
        let json = r#"{"tag_name":"v0.25.0","html_url":"","body":"","assets":[]}"#;
        let r = parse_release(json).unwrap();
        assert!(r.dmg_url.is_none());
    }

    #[test]
    fn release_assets_match_current_cpu_before_update_is_offered() {
        let json = r#"{"tag_name":"v99.0.0","assets":[
            {"name":"Grove-99.0.0-macos-x86_64.dmg","browser_download_url":"https://github.com/x/intel.dmg"},
            {"name":"Grove-99.0.0-macos-arm64.dmg","browser_download_url":"https://github.com/x/arm.dmg"}
        ]}"#;
        let arm = parse_release_for_arch(json, "aarch64").unwrap();
        assert_eq!(arm.dmg_url.as_deref(), Some("https://github.com/x/arm.dmg"));
        assert!(release_installable(InstallMethod::Dmg, &arm));
        let intel = parse_release_for_arch(json, "x86_64").unwrap();
        assert_eq!(
            intel.dmg_url.as_deref(),
            Some("https://github.com/x/intel.dmg")
        );
        let unsupported = parse_release_for_arch(json, "other").unwrap();
        assert!(!release_installable(InstallMethod::Dmg, &unsupported));
    }

    #[test]
    fn incomplete_or_untrusted_package_is_not_installable() {
        let mut release = parse_release(r#"{"tag_name":"v99.0.0","assets":[]}"#).unwrap();
        assert!(!release_installable(InstallMethod::Dmg, &release));
        assert!(!release_installable(InstallMethod::Unknown, &release));
        assert!(release_installable(InstallMethod::Source, &release));
        assert!(release_installable(InstallMethod::Deb, &release));
        release.dmg_url = Some("https://evil.example/package.dmg".into());
        assert!(!release_installable(InstallMethod::Dmg, &release));
        release.dmg_url = Some("https://github.com/x/package.dmg".into());
        assert!(release_installable(InstallMethod::Dmg, &release));
    }

    #[test]
    fn parse_release_missing_tag_errors() {
        let json = r#"{"html_url":"","body":""}"#;
        assert!(parse_release(json).is_err());
    }

    #[test]
    fn asset_url_allows_github_hosts() {
        assert!(check_asset_url(
            "https://github.com/gitfudge0/grove/releases/download/v1/Grove.dmg"
        )
        .is_ok());
        assert!(check_asset_url("https://objects.githubusercontent.com/x/Grove.dmg").is_ok());
        assert!(check_asset_url(
            "https://release-assets.githubusercontent.com/github-production-release-asset/x"
        )
        .is_ok());
    }

    #[test]
    fn asset_url_rejects_other_hosts_and_schemes() {
        assert!(check_asset_url("https://evil.example/Grove.dmg").is_err());
        assert!(check_asset_url("http://github.com/Grove.dmg").is_err());
        // Userinfo must not be mistaken for the host.
        assert!(check_asset_url("https://github.com@evil.example/Grove.dmg").is_err());
        assert!(check_asset_url("not a url").is_err());
    }

    #[test]
    fn parse_release_picks_up_sibling_sha256_asset() {
        let json = r#"{
            "tag_name": "v0.25.0",
            "target_commitish": "main",
            "assets": [
                {"name": "Grove.dmg", "browser_download_url": "https://x/Grove.dmg"},
                {"name": "Grove.dmg.sha256", "browser_download_url": "https://x/Grove.dmg.sha256"}
            ]
        }"#;
        let r = parse_release(json).unwrap();
        assert_eq!(
            r.dmg_sha256_url.as_deref(),
            Some("https://x/Grove.dmg.sha256")
        );
        // A checksum for a different asset must not be picked up.
        let json = r#"{
            "tag_name": "v0.25.0",
            "assets": [
                {"name": "Grove.dmg", "browser_download_url": "https://x/Grove.dmg"},
                {"name": "grove.deb.sha256", "browser_download_url": "https://x/grove.deb.sha256"}
            ]
        }"#;
        assert!(parse_release(json).unwrap().dmg_sha256_url.is_none());
    }

    #[test]
    fn commit_to_verify_only_accepts_a_full_sha() {
        let sha = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(commit_to_verify(sha), Some(sha));
        assert_eq!(commit_to_verify("main"), None);
        assert_eq!(commit_to_verify(""), None);
        // Short SHAs and non-hex are not commits we can pin to.
        assert_eq!(commit_to_verify("0123456"), None);
        assert_eq!(
            commit_to_verify("z123456789abcdef0123456789abcdef01234567"),
            None
        );
    }

    #[test]
    fn sha256_hex_matches_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn parse_sha256_file_accepts_both_shapes() {
        let d = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(parse_sha256_file(d).unwrap(), d);
        assert_eq!(parse_sha256_file(&format!("{d}  Grove.dmg\n")).unwrap(), d);
        assert_eq!(parse_sha256_file(&d.to_uppercase()).unwrap(), d);
        assert!(parse_sha256_file("").is_err());
        assert!(parse_sha256_file("deadbeef").is_err());
    }

    #[test]
    fn resolve_location_handles_absolute_and_root_relative() {
        assert_eq!(
            resolve_location(
                "https://github.com/a/b",
                "https://objects.githubusercontent.com/x"
            ),
            "https://objects.githubusercontent.com/x"
        );
        assert_eq!(
            resolve_location("https://github.com/a/b", "/c/d"),
            "https://github.com/c/d"
        );
        // A relative hop we don't resolve stays as-is, so the allowlist check
        // on the next iteration rejects it.
        assert!(check_asset_url(&resolve_location("https://github.com/a/b", "c/d")).is_err());
    }

    #[test]
    fn https_host_strips_port_and_case() {
        assert_eq!(
            https_host("https://GitHub.com:443/x"),
            Some("github.com".into())
        );
    }

    #[test]
    fn clean_markdown_strips_headings() {
        assert_eq!(clean_markdown("## Features"), "Features");
        assert_eq!(clean_markdown("# Title"), "Title");
        // No space after # → not a heading, left as-is.
        assert_eq!(clean_markdown("#NoSpace"), "#NoSpace");
    }

    #[test]
    fn clean_markdown_normalizes_bullets() {
        assert_eq!(clean_markdown("- item"), "• item");
        assert_eq!(clean_markdown("* item"), "• item");
        assert_eq!(clean_markdown("+ item"), "• item");
        // Indentation preserved on nested bullets.
        assert_eq!(clean_markdown("  - nested"), "  • nested");
    }

    #[test]
    fn clean_markdown_trims_trailing_ws_and_collapses_blanks() {
        assert_eq!(clean_markdown("text   "), "text");
        assert_eq!(clean_markdown("a\n\n\n\nb"), "a\n\nb");
        // Leading/trailing blank lines removed.
        assert_eq!(clean_markdown("\n\nhello\n\n"), "hello");
    }

    #[test]
    fn clean_markdown_leaves_inline_markup() {
        assert_eq!(clean_markdown("**bold** and `code`"), "**bold** and `code`");
    }

    #[test]
    fn parse_releases_extracts_and_orders() {
        let json = r#"[
            {"tag_name":"v0.25.0","name":"Self-update","published_at":"2026-06-29T12:00:00Z","body":"notes"},
            {"tag_name":"v0.24.0","name":"","published_at":"2026-05-01T08:00:00Z","body":""}
        ]"#;
        let v = parse_releases(json, 10).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].tag, "v0.25.0");
        assert_eq!(v[0].name, "Self-update");
        assert_eq!(v[0].date, "2026-06-29");
        assert_eq!(v[0].body, "notes");
        // Empty name falls back to tag.
        assert_eq!(v[1].name, "v0.24.0");
    }

    #[test]
    fn parse_releases_name_null_falls_back_to_tag() {
        let json = r#"[{"tag_name":"v1.0.0","name":null,"published_at":"2026-01-01T00:00:00Z","body":""}]"#;
        let v = parse_releases(json, 10).unwrap();
        assert_eq!(v[0].name, "v1.0.0");
    }

    #[test]
    fn parse_releases_missing_published_at_yields_empty_date() {
        let json = r#"[{"tag_name":"v1.0.0","body":""}]"#;
        let v = parse_releases(json, 10).unwrap();
        assert_eq!(v[0].date, "");
    }

    #[test]
    fn parse_releases_skips_elements_without_tag() {
        let json = r#"[{"name":"no tag","body":""},{"tag_name":"v1.0.0","body":""}]"#;
        let v = parse_releases(json, 10).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].tag, "v1.0.0");
    }

    #[test]
    fn parse_releases_respects_limit() {
        let json = r#"[
            {"tag_name":"v3","body":""},
            {"tag_name":"v2","body":""},
            {"tag_name":"v1","body":""}
        ]"#;
        let v = parse_releases(json, 2).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].tag, "v3");
        assert_eq!(v[1].tag, "v2");
    }

    #[test]
    fn parse_releases_empty_array() {
        let v = parse_releases("[]", 10).unwrap();
        assert!(v.is_empty());
    }
}
