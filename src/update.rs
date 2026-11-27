use crate::branding;
use crate::commands::Execution;
use crate::error::{ObsxError, Result};
use semver::Version;
use serde::Deserialize;
use serde_json::{Value, json};
#[cfg(all(windows, target_arch = "x86_64"))]
use sha2::{Digest, Sha256};
#[cfg(all(windows, target_arch = "x86_64"))]
use std::fs::{self, File};
#[cfg(all(windows, target_arch = "x86_64"))]
use std::io::Read;
#[cfg(all(windows, target_arch = "x86_64"))]
use std::path::{Path, PathBuf};
use std::time::Duration;

const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/Sagenza/obsx/releases/latest";
const WINDOWS_ASSET: &str = "obsx-windows-x86_64-setup.exe";
#[cfg(all(windows, target_arch = "x86_64"))]
const MAX_ASSET_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    assets: Vec<Asset>,
}

#[derive(Clone, Debug, Deserialize)]
struct Asset {
    name: String,
    #[cfg(all(windows, target_arch = "x86_64"))]
    browser_download_url: String,
    digest: Option<String>,
    size: u64,
}

fn update_unavailable(message: impl Into<String>) -> ObsxError {
    ObsxError::new("UPDATE_UNAVAILABLE", message, 503, 6)
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn update_io(action: &str, path: &Path, error: std::io::Error) -> ObsxError {
    ObsxError::new(
        "UPDATE_IO_ERROR",
        format!("{action} {}: {error}", path.display()),
        500,
        7,
    )
}

fn github_request(agent: &ureq::Agent, url: &str) -> ureq::Request {
    let request = agent
        .get(url)
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", concat!("obsx/", env!("CARGO_PKG_VERSION")))
        .set("X-GitHub-Api-Version", "2022-11-28");

    let token = ["OBSX_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"]
        .into_iter()
        .find_map(|name| {
            std::env::var(name)
                .ok()
                .filter(|value| !value.trim().is_empty())
        });

    match token {
        Some(token) => request.set("Authorization", &format!("Bearer {token}")),
        None => request,
    }
}

fn map_ureq_error(action: &str, error: ureq::Error) -> ObsxError {
    let message = match error {
        ureq::Error::Status(status, _) => {
            format!(
                "{action}: GitHub returned HTTP {status}. For a private repository, set GH_TOKEN or OBSX_GITHUB_TOKEN."
            )
        }
        ureq::Error::Transport(error) => format!("{action}: {error}"),
    };
    update_unavailable(message)
}

fn latest_release() -> Result<Release> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .timeout_write(Duration::from_secs(30))
        .build();
    let response = github_request(&agent, LATEST_RELEASE_URL)
        .call()
        .map_err(|error| map_ureq_error("Cannot query the latest release", error))?;
    serde_json::from_reader(response.into_reader())
        .map_err(|error| update_unavailable(format!("GitHub returned an invalid release: {error}")))
}

fn release_version(tag: &str) -> Result<Version> {
    Version::parse(tag.strip_prefix(['v', 'V']).unwrap_or(tag)).map_err(|error| {
        update_unavailable(format!(
            "Release tag {tag:?} is not a semantic version: {error}"
        ))
    })
}

fn windows_asset(release: &Release) -> Result<Asset> {
    release
        .assets
        .iter()
        .find(|asset| asset.name == WINDOWS_ASSET)
        .cloned()
        .ok_or_else(|| {
            update_unavailable(format!(
                "The latest release does not contain {WINDOWS_ASSET}; wait for packaging to finish"
            ))
        })
}

fn expected_sha256(asset: &Asset) -> Result<&str> {
    let digest = asset.digest.as_deref().ok_or_else(|| {
        update_unavailable("GitHub did not provide a SHA-256 digest for the installer")
    })?;
    let digest = digest.strip_prefix("sha256:").ok_or_else(|| {
        update_unavailable("GitHub provided an unsupported installer digest algorithm")
    })?;
    if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(update_unavailable(
            "GitHub provided a malformed SHA-256 installer digest",
        ));
    }
    Ok(digest)
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn download_asset(asset: &Asset) -> Result<PathBuf> {
    if asset.size == 0 || asset.size > MAX_ASSET_BYTES {
        return Err(update_unavailable(format!(
            "Unexpected installer size: {} bytes",
            asset.size
        )));
    }

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| update_unavailable(format!("System clock error: {error}")))?
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("obsx-update-{}-{nonce}", std::process::id()));
    fs::create_dir_all(&directory)
        .map_err(|error| update_io("Cannot create", &directory, error))?;
    let path = directory.join(WINDOWS_ASSET);

    let result = (|| {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(120))
            .build();
        let response = github_request(&agent, &asset.browser_download_url)
            .call()
            .map_err(|error| map_ureq_error("Cannot download the installer", error))?;
        let mut reader = response.into_reader();
        let mut file =
            File::create(&path).map_err(|error| update_io("Cannot create", &path, error))?;
        let downloaded = std::io::copy(&mut reader, &mut file)
            .map_err(|error| update_io("Cannot write", &path, error))?;
        file.sync_all()
            .map_err(|error| update_io("Cannot sync", &path, error))?;
        if downloaded != asset.size {
            return Err(update_unavailable(format!(
                "Installer size mismatch: expected {}, downloaded {downloaded}",
                asset.size
            )));
        }
        verify_sha256(&path, expected_sha256(asset)?)?;
        Ok(path.clone())
    })();

    if result.is_err() {
        let _ = fs::remove_dir_all(&directory);
    }
    result
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn verify_sha256(path: &Path, expected: &str) -> Result<()> {
    let mut file = File::open(path).map_err(|error| update_io("Cannot open", path, error))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| update_io("Cannot read", path, error))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let actual = format!("{:x}", hasher.finalize());
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(ObsxError::new(
            "UPDATE_CHECKSUM_MISMATCH",
            "Installer SHA-256 mismatch; the download was discarded",
            502,
            7,
        ));
    }
    Ok(())
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn schedule_installer(installer: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let directory = installer
        .parent()
        .ok_or_else(|| update_unavailable("The downloaded installer has no parent directory"))?;
    let script_path = directory.join("update.ps1");
    let status_path = directory.join("update.status");
    let quote = |path: &Path| path.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference = 'Stop'\n\
         $installer = '{}'\n\
         $status = '{}'\n\
         try {{\n\
           Wait-Process -Id {} -ErrorAction SilentlyContinue\n\
           $process = Start-Process -FilePath $installer -ArgumentList @('/VERYSILENT','/NORESTART','/SUPPRESSMSGBOXES') -Wait -PassThru\n\
           if ($process.ExitCode -ne 0) {{ throw \"Installer exited with code $($process.ExitCode)\" }}\n\
           'updated' | Set-Content -LiteralPath $status -Encoding ascii\n\
         }} catch {{\n\
           $_.Exception.Message | Set-Content -LiteralPath $status -Encoding utf8\n\
         }} finally {{\n\
           Remove-Item -LiteralPath $installer -Force -ErrorAction SilentlyContinue\n\
         }}\n",
        quote(installer),
        quote(&status_path),
        std::process::id(),
    );
    fs::write(&script_path, script)
        .map_err(|error| update_io("Cannot write", &script_path, error))?;

    Command::new("powershell.exe")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|error| update_io("Cannot launch", &script_path, error))?;
    Ok(())
}

pub fn run(check_only: bool) -> Result<Execution> {
    let release = latest_release()?;
    let current = Version::parse(branding::VERSION)
        .map_err(|error| update_unavailable(format!("Invalid current version: {error}")))?;
    let latest = release_version(&release.tag_name)?;
    let update_available = latest > current;
    let mut data = json!({
        "currentVersion": branding::VERSION,
        "latestVersion": latest.to_string(),
        "updateAvailable": update_available,
        "releaseUrl": release.html_url,
        "repository": branding::REPOSITORY,
        "status": if update_available { "check" } else { "current" },
    });

    if check_only || !update_available {
        return Ok(Execution::new("update", data));
    }

    let asset = windows_asset(&release)?;
    data["asset"] = json!({
        "name": &asset.name,
        "size": asset.size,
        "sha256": expected_sha256(&asset)?,
    });

    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        Err(ObsxError::unsupported(
            "Automatic updates currently support Windows x86_64 releases only",
        ))
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        let installer = download_asset(&asset)?;
        schedule_installer(&installer)?;
        data["sha256Verified"] = Value::Bool(true);
        data["status"] = Value::String("scheduled".to_string());
        Ok(Execution::new("update", data))
    }
}

pub fn render_human(data: &Value) -> String {
    let current = data["currentVersion"].as_str().unwrap_or("unknown");
    let latest = data["latestVersion"].as_str().unwrap_or("unknown");
    match data["status"].as_str().unwrap_or("") {
        "current" => format!("obsx is up to date · v{current}"),
        "check" => {
            format!("Update available: v{current} → v{latest}\nRun `obsx update` to install it.")
        }
        "scheduled" => format!(
            "obsx v{latest} is downloaded and SHA-256 verified.\nThe update will finish as soon as this command exits."
        ),
        _ => format!("obsx v{current}; latest release v{latest}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release_fixture() -> Release {
        serde_json::from_value(json!({
            "tag_name": "v9.1.2",
            "html_url": "https://github.com/Sagenza/obsx/releases/tag/v9.1.2",
            "assets": [
                {
                    "name": "obsx-windows-x86_64.zip",
                    "browser_download_url": "https://github.com/Sagenza/obsx/releases/download/v9.1.2/obsx-windows-x86_64.zip",
                    "digest": null,
                    "size": 10
                },
                {
                    "name": WINDOWS_ASSET,
                    "browser_download_url": "https://github.com/Sagenza/obsx/releases/download/v9.1.2/obsx-windows-x86_64-setup.exe",
                    "digest": format!("sha256:{}", "a".repeat(64)),
                    "size": 20
                }
            ]
        }))
        .unwrap()
    }

    #[test]
    fn parses_release_tags_and_compares_versions() {
        assert_eq!(release_version("v0.4.0").unwrap(), Version::new(0, 4, 0));
        assert!(release_version("v0.4.0").unwrap() > Version::new(0, 3, 9));
        assert!(release_version("latest").is_err());
    }

    #[test]
    fn selects_the_signed_windows_installer() {
        let release = release_fixture();
        let asset = windows_asset(&release).unwrap();
        assert_eq!(asset.name, WINDOWS_ASSET);
        assert_eq!(asset.size, 20);
        assert_eq!(expected_sha256(&asset).unwrap(), "a".repeat(64));
    }

    #[test]
    fn rejects_missing_or_malformed_digests() {
        let release = release_fixture();
        let mut asset = windows_asset(&release).unwrap();
        asset.digest = None;
        assert!(expected_sha256(&asset).is_err());
        asset.digest = Some("sha256:short".to_string());
        assert!(expected_sha256(&asset).is_err());
    }
}
