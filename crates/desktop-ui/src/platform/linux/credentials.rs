use crate::jellyfin::{Account, CredentialStore};
use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    process::{Command, Stdio},
};

const ACCOUNTS: &str = "Jellyfin accounts";

fn secret_tool(action: &str, name: &str) -> Command {
    let mut command = Command::new("secret-tool");
    command.arg(action);
    if action == "store" {
        command.arg("--label=RustyFin");
    }
    command.args(["application", "RustyFin", "entry", name]);
    command
}

pub fn read_secret<T: DeserializeOwned>(name: &str) -> Result<Option<T>> {
    let result = secret_tool("lookup", name)
        .output()
        .context("Opening the desktop credential service with secret-tool")?;
    if result.status.code() == Some(1) && result.stderr.is_empty() {
        return Ok(None);
    }
    ensure!(
        result.status.success(),
        "Could not read the desktop credential service."
    );
    Ok(Some(serde_json::from_slice(&result.stdout)?))
}

pub fn write_secret<T: Serialize>(name: &str, value: &T) -> Result<()> {
    let data = serde_json::to_vec(value)?;
    let mut child = secret_tool("store", name)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("Opening the desktop credential service with secret-tool")?;
    let written = child
        .stdin
        .take()
        .context("Opening the credential input")?
        .write_all(&data);
    let status = child.wait()?;
    written?;
    ensure!(
        status.success(),
        "Could not save to the desktop credential service."
    );
    Ok(())
}

pub fn remove_secret(name: &str) -> Result<()> {
    let result = secret_tool("clear", name)
        .output()
        .context("Opening the desktop credential service")?;
    ensure!(
        result.status.success() || (result.status.code() == Some(1) && result.stderr.is_empty()),
        "Could not remove a desktop credential."
    );
    Ok(())
}

#[derive(Default, Serialize, serde::Deserialize)]
struct SavedAccounts {
    active: Option<String>,
    records: BTreeMap<String, Vec<u8>>,
}

impl SavedAccounts {
    fn read() -> Result<Self> {
        Ok(read_secret(ACCOUNTS)?.unwrap_or_default())
    }

    fn lock() -> Result<File> {
        let dir = crate::preferences::directory()?;
        fs::create_dir_all(&dir)?;
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("credentials.lock"))?;
        file.lock()?;
        Ok(file)
    }
}

pub struct DesktopCredentials;
impl DesktopCredentials {
    pub(crate) fn save_profile(&self, account: &Account) -> Result<()> {
        self.store(account, false)
    }

    fn store(&self, account: &Account, activate: bool) -> Result<()> {
        let _lock = SavedAccounts::lock()?;
        let mut saved = SavedAccounts::read()?;
        // Existing vault records are indexed by the address saved in the record.
        let key = crate::preferences::item_key(&format!("{}\0{}", account.server, account.user));
        saved
            .records
            .insert(key.clone(), account.encode_for_vault()?);
        if activate {
            saved.active = Some(key);
        }
        write_secret(ACCOUNTS, &saved)
    }
}
impl CredentialStore for DesktopCredentials {
    fn load(&self) -> Result<Option<Account>> {
        let saved = SavedAccounts::read()?;
        saved
            .active
            .as_ref()
            .and_then(|key| saved.records.get(key))
            .map(|bytes| Account::decode_from_vault(bytes))
            .transpose()
    }

    fn save(&self, account: &Account) -> Result<()> {
        self.store(account, true)
    }

    fn clear(&self) -> Result<()> {
        let _lock = SavedAccounts::lock()?;
        let mut saved = SavedAccounts::read()?;
        if let Some(active) = saved.active.take() {
            saved.records.remove(&active);
            if saved.records.is_empty() {
                remove_secret(ACCOUNTS)?;
            } else {
                write_secret(ACCOUNTS, &saved)?;
            }
        }
        Ok(())
    }

    fn profiles(&self) -> Result<Vec<Account>> {
        SavedAccounts::read()?
            .records
            .values()
            .map(|bytes| Account::decode_from_vault(bytes))
            .collect()
    }
}
