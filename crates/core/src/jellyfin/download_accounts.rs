//! Verified address aliases for local download storage. Credentials and catalog
//! ownership remain scoped to the address the user signed in to.
use super::AccountProfile;
use crate::preferences;
use anyhow::{Result, ensure};
use std::{
    collections::BTreeMap,
    fs,
    fs::File,
    path::{Path, PathBuf},
};

type Bindings = BTreeMap<String, String>;
const FILE: &str = "download-accounts.json";

pub(super) fn lock(root: &Path) -> Result<File> {
    fs::create_dir_all(root)?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("download-accounts.lock"))?;
    lock.lock()?;
    Ok(lock)
}

pub(super) fn bound(root: &Path, account: &AccountProfile) -> Result<bool> {
    Ok(preferences::load::<Bindings>(&root.join(FILE))?.contains_key(&account.key))
}

pub(super) fn bind(root: &Path, account: &AccountProfile, instance: &str) -> Result<()> {
    if instance.trim().is_empty() {
        ensure!(
            !bound(root, account)?,
            "Jellyfin did not identify this server. Retry sign-in before using this linked profile."
        );
        return Ok(());
    }
    let group = preferences::account_key(instance.trim(), &account.user);
    let path = root.join(FILE);
    let matches = |map: &Bindings| map.get(&account.key) == Some(&group);
    if matches(&preferences::load(&path)?) {
        return Ok(());
    }
    let _lock = lock(root)?;
    let mut map: Bindings = preferences::load(&path)?;
    // A reused address must never grant another instance access to the old files.
    ensure!(
        map.get(&account.key).is_none_or(|known| known == &group),
        "This address now identifies a different Jellyfin server. Use a separate address for this account."
    );
    map.insert(account.key.clone(), group);
    preferences::save(&path, &map)
}

/// All physical profile directories for the same authenticated instance and user.
pub(super) fn profiles(profile: &Path) -> Result<Vec<PathBuf>> {
    let Some(root) = profile.parent() else {
        return Ok(vec![profile.into()]);
    };
    let map: Bindings = preferences::load(&root.join(FILE))?;
    let active = profile
        .file_name()
        .and_then(|key| key.to_str())
        .unwrap_or("");
    let mut profiles = vec![profile.to_owned()];
    if let Some(group) = map.get(active) {
        for (key, _) in map
            .iter()
            .filter(|(key, value)| key.as_str() != active && *value == group)
        {
            ensure!(
                key.len() == 64 && key.bytes().all(|c| c.is_ascii_hexdigit()),
                "Invalid download account key."
            );
            profiles.push(root.join(key));
        }
    }
    Ok(profiles)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_require_both_identifiers_and_survive_concurrent_sign_ins() -> Result<()> {
        let root = tempfile::tempdir()?;
        let account = |address: &str, user: &str| AccountProfile {
            server: address.to_owned(),
            user: user.to_owned(),
            username: Some("same name".to_owned()),
            key: preferences::account_key(address, user),
        };
        let lan = account("http://lan", "first");
        let remote = account("https://remote", "first");
        let other_user = account("https://remote", "second");
        let other_instance = account("https://different", "first");
        let path = |a: &AccountProfile| root.path().join(&a.key);
        bind(root.path(), &lan, "instance")?;
        bind(root.path(), &remote, "")?;
        assert_eq!(profiles(&path(&remote))?, [path(&remote)]);
        std::thread::scope(|scope| -> Result<()> {
            let one = scope.spawn(|| bind(root.path(), &remote, "instance"));
            let two = scope.spawn(|| bind(root.path(), &other_user, "instance"));
            bind(root.path(), &other_instance, "different-instance")?;
            one.join().unwrap()?;
            two.join().unwrap()?;
            Ok(())
        })?;
        assert_eq!(profiles(&path(&remote))?, [path(&remote), path(&lan)]);
        assert_eq!(profiles(&path(&other_user))?, [path(&other_user)]);
        assert_eq!(profiles(&path(&other_instance))?, [path(&other_instance)]);
        assert!(bind(root.path(), &lan, "different-instance").is_err());
        assert!(bind(root.path(), &lan, "").is_err());
        assert_eq!(profiles(&path(&lan))?, [path(&lan), path(&remote)]);
        Ok(())
    }
}
