use crate::{BridgeError, action};
use rustyfin_core::updater::{ReleaseUpdate, UpdateClient, UpdateTarget, VerifiedPackage};
use std::{path::Path, sync::Arc};

#[derive(uniffi::Object)]
pub struct AndroidUpdate(ReleaseUpdate);

#[derive(uniffi::Object)]
pub struct AndroidVerifiedApk(VerifiedPackage);

#[uniffi::export(callback_interface)]
pub trait AndroidUpdateProgress: Send + Sync {
    fn transferred(&self, bytes: u64, expected: u64);
}

#[uniffi::export]
pub fn check_android_update(
    installed_version: String,
) -> Result<Option<Arc<AndroidUpdate>>, BridgeError> {
    let message = "Could not check GitHub Releases for Android updates.";
    let client = action(UpdateClient::new(), message)?;
    let update = action(
        client.check(UpdateTarget::AndroidApk, &installed_version),
        message,
    )?;
    Ok(update.map(|update| Arc::new(AndroidUpdate(update))))
}

#[uniffi::export]
impl AndroidUpdate {
    pub fn version(&self) -> String {
        self.0.version().to_owned()
    }

    pub fn size_bytes(&self) -> u64 {
        self.0.size_bytes()
    }

    pub fn download(
        &self,
        staging: String,
        progress: Box<dyn AndroidUpdateProgress>,
    ) -> Result<Arc<AndroidVerifiedApk>, BridgeError> {
        let message = "Could not download and verify the RustyFin update.";
        let client = action(UpdateClient::new(), message)?;
        let package = action(
            client.download(&self.0, Path::new(&staging), |bytes, expected| {
                progress.transferred(bytes, expected);
            }),
            message,
        )?;
        Ok(Arc::new(AndroidVerifiedApk(package)))
    }
}

#[uniffi::export]
impl AndroidVerifiedApk {
    pub fn path(&self) -> String {
        self.0.path().to_string_lossy().into_owned()
    }
}
