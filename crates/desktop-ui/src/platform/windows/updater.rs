use anyhow::{Context, Result, bail};
use rustyfin_core::updater::{ReleaseUpdate, UpdateClient, UpdateTarget};
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

pub(super) fn check() -> Result<Option<ReleaseUpdate>> {
    UpdateClient::new()?.check(UpdateTarget::WindowsX64Inno, crate::app_version())
}

pub(super) fn install(update: &ReleaseUpdate) -> Result<()> {
    let app = std::env::current_exe().context("Could not identify this RustyFin installation.")?;
    let staging = crate::preferences::storage_roots()?.cache.join("updates");
    std::fs::create_dir_all(&staging).context("Could not create the update directory.")?;
    let package = UpdateClient::new()?.download(update, &staging, |_, _| {})?;
    verify_signer(&app, package.path())?;

    // Run the normal interactive Inno flow. It can prompt to close the running app.
    let status = Command::new(package.path())
        .current_dir(&staging)
        .status()
        .context("Could not open the verified RustyFin installer.")?;
    if !status.success() {
        bail!("RustyFin Setup closed before completing the update.");
    }
    Ok(())
}

fn verify_signer(app: &Path, installer: &Path) -> Result<()> {
    let powershell = PathBuf::from(
        std::env::var_os("SystemRoot").context("Could not locate Windows PowerShell.")?,
    )
    .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let verify = r#"
$ErrorActionPreference = 'Stop'
Import-Module ($PSHOME + '/Modules/Microsoft.PowerShell.Security/Microsoft.PowerShell.Security.psd1')
$app = Get-AuthenticodeSignature -LiteralPath $env:RUSTYFIN_UPDATE_APP
if ($app.Status -ne 'Valid' -or $null -eq $app.SignerCertificate) { exit 2 }
$setup = Get-AuthenticodeSignature -LiteralPath $env:RUSTYFIN_UPDATE_SETUP
if ($setup.Status -ne 'Valid' -or $null -eq $setup.SignerCertificate) { exit 3 }
$sha = [Security.Cryptography.SHA256]::Create()
try {
    $appHash = [Convert]::ToBase64String($sha.ComputeHash($app.SignerCertificate.RawData))
    $setupHash = [Convert]::ToBase64String($sha.ComputeHash($setup.SignerCertificate.RawData))
    if ($appHash -cne $setupHash) { exit 4 }
} finally { $sha.Dispose() }
exit 0
"#;
    let output = Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-Command", verify])
        .env_remove("PSModulePath")
        .env("RUSTYFIN_UPDATE_APP", app)
        .env("RUSTYFIN_UPDATE_SETUP", installer)
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .context("Could not verify the RustyFin release signature.")?;
    match output.status.code() {
        Some(0) => Ok(()),
        Some(2) => bail!(
            "In-app installation requires a signed RustyFin release. Open GitHub Releases to install manually."
        ),
        Some(3) => bail!("The update installer does not have a valid Windows signature."),
        Some(4) => bail!("The update installer is signed with a different certificate."),
        _ => bail!("Windows could not verify the update installer."),
    }
}

#[cfg(test)]
mod tests {
    use super::verify_signer;

    #[test]
    fn unsigned_local_build_cannot_launch_a_downloaded_installer() {
        let mut unsigned = tempfile::Builder::new()
            .suffix(" 'unsigned test'.exe")
            .tempfile()
            .unwrap();
        let mut source = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
        std::io::copy(&mut source, unsigned.as_file_mut()).unwrap();
        let unsigned = unsigned.into_temp_path();
        let error = verify_signer(unsigned.as_ref(), unsigned.as_ref()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("requires a signed RustyFin release"),
            "{error:#}"
        );
    }
}
