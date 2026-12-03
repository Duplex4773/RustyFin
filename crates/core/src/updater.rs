//! Stable RustyFin packages from GitHub Releases. Run these blocking operations on a worker.
use anyhow::{Context, Result, ensure};
use reqwest::{Url, blocking::Client, redirect::Policy};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::Path,
    time::Duration,
};
use tempfile::TempPath;

const RELEASES_API: &str = "https://api.github.com/repos/Duplex4773/RustyFin/releases";
const RELEASES_WEB: &str = "https://github.com/Duplex4773/RustyFin/releases";
const PAGE_SIZE: usize = 50;
const MAX_PAGE_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateTarget {
    WindowsX64Inno,
    LinuxX86_64TarGz,
    AndroidApk,
}

impl UpdateTarget {
    fn tag_prefix(self) -> &'static str {
        match self {
            Self::WindowsX64Inno => "windows-v",
            Self::LinuxX86_64TarGz => "linux-v",
            Self::AndroidApk => "android-v",
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Self::WindowsX64Inno => "-windows-x64-setup.exe",
            Self::LinuxX86_64TarGz => "-linux-x86_64.tar.gz",
            Self::AndroidApk => "-android.apk",
        }
    }

    fn version(self, text: &str) -> Option<[u32; 4]> {
        fn component(text: &str) -> Option<u32> {
            if text.is_empty()
                || (text.len() > 1 && text.starts_with('0'))
                || !text.bytes().all(|byte| byte.is_ascii_digit())
            {
                return None;
            }
            text.parse().ok()
        }

        let mut parts = text.split('.');
        let mut version = [0; 4];
        for part in &mut version[..3] {
            *part = component(parts.next()?)?;
        }
        if let Some(hotfix) = parts.next() {
            version[3] = component(hotfix)?;
            if version[3] == 0 || self == Self::WindowsX64Inno {
                return None;
            }
        }
        parts.next().is_none().then_some(version)
    }
}

#[derive(Clone, Debug)]
pub struct ReleaseUpdate {
    version: String,
    target: UpdateTarget,
    size: u64,
    sha256: [u8; 32],
}

impl ReleaseUpdate {
    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn size_bytes(&self) -> u64 {
        self.size
    }

    pub fn sha256(&self) -> [u8; 32] {
        self.sha256
    }

    pub fn release_page(&self) -> String {
        format!(
            "{RELEASES_WEB}/tag/{}{}",
            self.target.tag_prefix(),
            self.version
        )
    }

    fn download_url(&self) -> String {
        format!(
            "{RELEASES_WEB}/download/{}{}/RustyFin-{}{}",
            self.target.tag_prefix(),
            self.version,
            self.version,
            self.target.suffix()
        )
    }
}

/// Owns a private, temporary package. Keep it alive while the platform reads it.
/// Verification here covers the release asset bytes. The host authenticates the
/// package identity and signer before installation.
pub struct VerifiedPackage(TempPath);

impl VerifiedPackage {
    pub fn path(&self) -> &Path {
        self.0.as_ref()
    }
}

pub struct UpdateClient(Client);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
}

type Candidate = ([u32; 4], String, Asset);

fn consider(
    latest: &mut Option<Candidate>,
    release: Release,
    target: UpdateTarget,
    installed: [u32; 4],
) {
    if release.draft || release.prerelease {
        return;
    }
    let Some(text) = release.tag_name.strip_prefix(target.tag_prefix()) else {
        return;
    };
    let Some(version) = target.version(text) else {
        return;
    };
    if version <= installed || latest.as_ref().is_some_and(|(best, _, _)| version <= *best) {
        return;
    }
    let filename = format!("RustyFin-{text}{}", target.suffix());
    if let Some(asset) = release
        .assets
        .into_iter()
        .find(|asset| asset.name == filename && asset.state == "uploaded")
    {
        *latest = Some((version, text.to_owned(), asset));
    }
}

fn expected_hash(digest: &str) -> Option<[u8; 32]> {
    let digest = digest.strip_prefix("sha256:")?;
    if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut hash = [0; 32];
    for (index, byte) in hash.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&digest[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(hash)
}

fn release_asset_host(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && matches!(
            url.host_str(),
            Some(
                "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
                    | "github-releases.githubusercontent.com"
            )
        )
}

impl UpdateClient {
    pub fn new() -> Result<Self> {
        let client = Client::builder()
            .user_agent("RustyFin-Updater")
            .connect_timeout(Duration::from_secs(10))
            .https_only(true)
            .referer(false)
            .redirect(Policy::custom(|attempt| {
                if attempt.previous().len() <= 5
                    && attempt.previous().first().and_then(Url::host_str) == Some("github.com")
                    && release_asset_host(attempt.url())
                {
                    attempt.follow()
                } else {
                    attempt.error("Unexpected GitHub update redirect")
                }
            }))
            .build()
            .context("Could not initialize the update connection.")?;
        Ok(Self(client))
    }

    /// Find the highest stable release for this package type that is newer than the installed version.
    pub fn check(
        &self,
        target: UpdateTarget,
        installed_version: &str,
    ) -> Result<Option<ReleaseUpdate>> {
        let installed = target
            .version(installed_version)
            .context("This build does not have a supported release version.")?;
        let mut latest = None;
        for page in 1.. {
            let response = self
                .0
                .get(RELEASES_API)
                .query(&[("per_page", PAGE_SIZE), ("page", page)])
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .timeout(Duration::from_secs(20))
                .send()
                .and_then(reqwest::blocking::Response::error_for_status)
                .map_err(reqwest::Error::without_url)
                .context("Could not check GitHub Releases.")?;
            let mut body = Vec::new();
            response
                .take(MAX_PAGE_BYTES + 1)
                .read_to_end(&mut body)
                .map_err(|_| anyhow::anyhow!("Could not read the GitHub release list."))?;
            ensure!(
                body.len() as u64 <= MAX_PAGE_BYTES,
                "GitHub release list is too large."
            );
            let releases: Vec<Release> = serde_json::from_slice(&body)
                .context("GitHub returned an unreadable release list.")?;
            let last_page = releases.len() < PAGE_SIZE;
            for release in releases {
                consider(&mut latest, release, target, installed);
            }
            if last_page {
                break;
            }
        }
        let Some((_, version, asset)) = latest else {
            return Ok(None);
        };
        let sha256 = asset
            .digest
            .as_deref()
            .and_then(expected_hash)
            .context("GitHub has no SHA-256 digest for the latest RustyFin package.")?;
        ensure!(asset.size > 0, "GitHub reports an empty RustyFin package.");
        Ok(Some(ReleaseUpdate {
            version,
            target,
            size: asset.size,
            sha256,
        }))
    }

    /// Download and verify a package in an existing app-private staging directory.
    /// Reports transferred bytes and expected total. Partial or invalid files are discarded.
    pub fn download(
        &self,
        update: &ReleaseUpdate,
        staging: &Path,
        progress: impl FnMut(u64, u64),
    ) -> Result<VerifiedPackage> {
        let response = self
            .0
            .get(update.download_url())
            .timeout(Duration::from_secs(30 * 60))
            .send()
            .and_then(reqwest::blocking::Response::error_for_status)
            .map_err(reqwest::Error::without_url)
            .context("Could not download the RustyFin update from GitHub.")?;
        if let Some(length) = response.content_length() {
            ensure!(
                length == update.size,
                "The update size does not match GitHub metadata."
            );
        }
        let mut file = tempfile::Builder::new()
            .prefix("RustyFin-update-")
            .suffix(update.target.suffix())
            .tempfile_in(staging)
            .context("Could not stage the RustyFin update.")?;
        copy_verified(response, file.as_file_mut(), update, progress)?;
        file.as_file()
            .sync_all()
            .context("Could not save the RustyFin update.")?;
        Ok(VerifiedPackage(file.into_temp_path()))
    }
}

fn copy_verified(
    mut source: impl Read,
    mut dest: impl Write,
    update: &ReleaseUpdate,
    mut progress: impl FnMut(u64, u64),
) -> Result<()> {
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    let mut bytes = 0;
    loop {
        let count = source
            .read(&mut buffer)
            .map_err(|_| anyhow::anyhow!("The update download was interrupted."))?;
        if count == 0 {
            break;
        }
        bytes += count as u64;
        ensure!(
            bytes <= update.size,
            "The update exceeds the expected size."
        );
        dest.write_all(&buffer[..count])
            .context("Could not write the update file.")?;
        hash.update(&buffer[..count]);
        progress(bytes, update.size);
    }
    ensure!(bytes == update.size, "The update download is incomplete.");
    ensure!(
        <[u8; 32]>::from(hash.finalize()) == update.sha256,
        "The update SHA-256 did not match GitHub metadata."
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, file: &str) -> Release {
        serde_json::from_value(serde_json::json!({
            "tag_name": tag, "draft": false, "prerelease": false,
            "assets": [{
                "name": file, "state": "uploaded", "size": 9,
                "digest": format!("sha256:{}", "ab".repeat(32))
            }]
        }))
        .unwrap()
    }

    #[test]
    fn stable_package_selection_orders_versions_and_keeps_platforms_separate() {
        let android = UpdateTarget::AndroidApk;
        let installed = android.version("0.1.9.3").unwrap();
        let mut latest = None;
        let mut preview = release("android-v0.1.12", "RustyFin-0.1.12-android.apk");
        preview.prerelease = true;
        let mut draft = release("android-v0.1.13", "RustyFin-0.1.13-android.apk");
        draft.draft = true;
        let mut uploading = release("android-v0.1.14", "RustyFin-0.1.14-android.apk");
        uploading.assets[0].state = "starter".into();
        for row in [
            release("android-v0.1.10.2", "RustyFin-0.1.10.2-android.apk"),
            release("android-v0.1.9.3", "RustyFin-0.1.9.3-android.apk"),
            release("android-v0.1.9.10", "RustyFin-0.1.9.10-android.apk"),
            release("android-v0.1.10", "RustyFin-0.1.10-android.apk"),
            release("android-v0.1.15", "RustyFin-0.1.15-linux-x86_64.tar.gz"),
            release("android-v0.1.16", "RustyFin-0.1.16-android-debug.apk"),
            release("linux-v0.1.24.1", "RustyFin-0.1.24.1-linux-x86_64.tar.gz"),
            draft,
            preview,
            uploading,
        ] {
            consider(&mut latest, row, android, installed);
        }
        assert_eq!(latest.unwrap().1, "0.1.10.2");

        let windows = UpdateTarget::WindowsX64Inno;
        let mut latest = None;
        for row in [
            release("windows-v0.1.11", "RustyFin-0.1.11-windows-arm64-setup.exe"),
            release(
                "windows-v0.1.12.1",
                "RustyFin-0.1.12.1-windows-x64-setup.exe",
            ),
            release("windows-v0.1.10", "RustyFin-0.1.10-windows-x64-setup.exe"),
        ] {
            consider(&mut latest, row, windows, [0, 1, 9, 0]);
        }
        assert_eq!(latest.unwrap().1, "0.1.10");
        assert!(android.version("0.1.01").is_none());
        assert!(android.version("0.1.1.0").is_none());
        assert!(android.version("0.1.1.1.1").is_none());
    }

    #[test]
    fn downloads_reject_wrong_size_wrong_digest_and_untrusted_redirects() {
        let data = b"test package";
        let update = ReleaseUpdate {
            target: UpdateTarget::LinuxX86_64TarGz,
            version: "0.1.10.1".into(),
            size: data.len() as u64,
            sha256: Sha256::digest(data).into(),
        };
        let mut output = Vec::new();
        let mut last = None;
        copy_verified(&data[..], &mut output, &update, |done, total| {
            last = Some((done, total));
        })
        .unwrap();
        assert_eq!(output, data);
        assert_eq!(last, Some((update.size, update.size)));
        for corrupt in [
            &b"short"[..],
            &b"test_package"[..],
            &b"test package plus more"[..],
        ] {
            assert!(copy_verified(corrupt, Vec::new(), &update, |_, _| {}).is_err());
        }
        assert_eq!(
            expected_hash(&format!("sha256:{}", "ab".repeat(32))),
            Some([0xab; 32])
        );
        assert!(expected_hash(&format!("sha256:{}", "xy".repeat(32))).is_none());
        assert!(expected_hash(&format!("sha512:{}", "ab".repeat(32))).is_none());
        for (link, allowed) in [
            (
                "https://release-assets.githubusercontent.com/file?ticket=example",
                true,
            ),
            ("http://release-assets.githubusercontent.com/file", false),
            (
                "https://release-assets.githubusercontent.com.invalid/file",
                false,
            ),
            (
                "https://release-assets.githubusercontent.com@unrelated.invalid/file",
                false,
            ),
            (
                "https://release-assets.githubusercontent.com:444/file",
                false,
            ),
        ] {
            assert_eq!(release_asset_host(&Url::parse(link).unwrap()), allowed);
        }
        assert!(
            update
                .download_url()
                .ends_with("/linux-v0.1.10.1/RustyFin-0.1.10.1-linux-x86_64.tar.gz")
        );
    }
}
