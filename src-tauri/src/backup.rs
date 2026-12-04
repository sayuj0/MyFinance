use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    XChaCha20Poly1305, XNonce,
};
use rusqlite::{
    backup::{Backup, StepResult},
    Connection,
};
use serde::Serialize;
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::workspace::{self, Workspace, WorkspaceStatus, CURRENT_SCHEMA};

const MAGIC: &[u8; 8] = b"MFNBKP01";
const SALT_START: usize = MAGIC.len();
const NONCE_START: usize = SALT_START + 16;
const HEADER_LEN: usize = NONCE_START + 24;
const TAG_LEN: usize = 16;
const MAX_DB_SIZE: usize = 256 * 1024 * 1024;
const MAX_ARCHIVE_SIZE: usize = MAX_DB_SIZE + HEADER_LEN + TAG_LEN;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreResult {
    pub workspace: WorkspaceStatus,
    pub safety_copy_name: String,
}

pub fn export(workspace: &Workspace, path: &Path, passphrase: &str) -> Result<(), String> {
    validate_passphrase(passphrase)?;
    let snapshot = {
        let db = workspace
            .connection
            .lock()
            .map_err(|_| "Workspace storage is unavailable.")?;
        snapshot(&db)?
    };
    write_archive(&snapshot, path, passphrase)
}

pub fn restore(
    workspace: &Workspace,
    path: &Path,
    recovery_folder: &Path,
    passphrase: &str,
) -> Result<RestoreResult, String> {
    validate_passphrase(passphrase)?;
    let mut incoming = read_archive(path, passphrase)?;
    workspace::validate_snapshot(&incoming)?;
    workspace::migrate(&mut incoming, CURRENT_SCHEMA)?;
    let restored = workspace::status(&incoming)?;

    let mut live = workspace
        .connection
        .lock()
        .map_err(|_| "Workspace storage is unavailable.")?;
    let previous = snapshot(&live)?;
    fs::create_dir_all(recovery_folder).map_err(|_| "Could not create the recovery folder.")?;
    let name = format!("before-restore-{}.mfbackup", Uuid::new_v4());
    write_archive(&previous, &recovery_folder.join(&name), passphrase)?;
    copy_database(&incoming, &mut live)?;
    Ok(RestoreResult {
        workspace: restored,
        safety_copy_name: name,
    })
}

fn validate_passphrase(passphrase: &str) -> Result<(), String> {
    if passphrase.len() > 1024 || passphrase.chars().count() < 12 {
        return Err(
            "Use a backup passphrase of at least 12 characters and at most 1024 bytes.".into(),
        );
    }
    Ok(())
}

fn snapshot(source: &Connection) -> Result<Connection, String> {
    let page_count: usize = source
        .pragma_query_value(None, "page_count", |row| row.get(0))
        .map_err(|_| "Could not determine workspace size.")?;
    let page_size: usize = source
        .pragma_query_value(None, "page_size", |row| row.get(0))
        .map_err(|_| "Could not determine workspace page size.")?;
    if page_count.saturating_mul(page_size) > MAX_DB_SIZE {
        return Err("This workspace exceeds the 256 MiB backup limit.".into());
    }
    let mut target =
        Connection::open_in_memory().map_err(|_| "Could not create a workspace snapshot.")?;
    copy_database(source, &mut target)?;
    Ok(target)
}

fn copy_database(source: &Connection, target: &mut Connection) -> Result<(), String> {
    // Completing all pages in one step gives SQLite one destination transaction.
    // Dropping an unfinished backup rolls back the destination.
    let backup =
        Backup::new(source, target).map_err(|_| "Could not start the SQLite snapshot copy.")?;
    match backup
        .step(-1)
        .map_err(|_| "SQLite could not finish the snapshot copy.")?
    {
        StepResult::Done => Ok(()),
        _ => Err("The workspace is busy. Close other writers and try again.".into()),
    }
}

fn write_archive(db: &Connection, path: &Path, passphrase: &str) -> Result<(), String> {
    let image = db
        .serialize("main")
        .map_err(|_| "Could not serialize the workspace snapshot.")?;
    if image.len() > MAX_DB_SIZE {
        return Err("This workspace exceeds the 256 MiB backup limit.".into());
    }
    let mut header = [0_u8; HEADER_LEN];
    header[..SALT_START].copy_from_slice(MAGIC);
    getrandom::fill(&mut header[SALT_START..])
        .map_err(|_| "Could not generate backup encryption randomness.")?;
    let key = cipher(passphrase, &header[SALT_START..NONCE_START])?;
    let nonce_bytes: [u8; 24] = header[NONCE_START..].try_into().expect("fixed nonce size");
    let nonce = XNonce::from(nonce_bytes);
    let encrypted = key
        .encrypt(
            &nonce,
            Payload {
                msg: &image,
                aad: &header,
            },
        )
        .map_err(|_| "Could not encrypt the workspace backup.")?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or("Choose a backup destination folder.")?;
    let mut pending = tempfile::NamedTempFile::new_in(parent)
        .map_err(|_| "Could not create a backup file in the selected folder.")?;
    pending
        .write_all(&header)
        .and_then(|_| pending.write_all(&encrypted))
        .and_then(|_| pending.as_file().sync_all())
        .map_err(|_| "Could not finish writing the encrypted backup.")?;
    pending.persist_noclobber(path).map_err(|error| {
        if error.error.kind() == std::io::ErrorKind::AlreadyExists {
            "A backup already exists at that path. Choose a new filename."
        } else {
            "Could not finalize the encrypted backup at the selected path."
        }
    })?;
    Ok(())
}

fn read_archive(path: &Path, passphrase: &str) -> Result<Connection, String> {
    let file = File::open(path).map_err(|_| "Could not open the selected backup file.")?;
    let mut bytes = Vec::new();
    file.take((MAX_ARCHIVE_SIZE + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read the selected backup file.")?;
    if bytes.len() <= HEADER_LEN + TAG_LEN
        || bytes.len() > MAX_ARCHIVE_SIZE
        || !bytes.starts_with(MAGIC)
    {
        return Err("Choose a supported MyFinance encrypted backup of up to 256 MiB.".into());
    }
    let header = &bytes[..HEADER_LEN];
    let key = cipher(passphrase, &header[SALT_START..NONCE_START])?;
    let nonce_bytes: [u8; 24] = header[NONCE_START..].try_into().expect("fixed nonce size");
    let nonce = XNonce::from(nonce_bytes);
    let plaintext = Zeroizing::new(
        key.decrypt(
            &nonce,
            Payload {
                msg: &bytes[HEADER_LEN..],
                aad: header,
            },
        )
        .map_err(|_| "The backup could not be authenticated. Check the passphrase and archive.")?,
    );
    if !plaintext.starts_with(b"SQLite format 3\0") {
        return Err("The archive does not contain a SQLite workspace.".into());
    }
    let mut db =
        Connection::open_in_memory().map_err(|_| "Could not stage the restored workspace.")?;
    db.deserialize_read_exact("main", plaintext.as_slice(), plaintext.len(), false)
        .map_err(|_| "The archive contains an unreadable database.")?;
    workspace::configure(&db).map_err(|_| "Could not validate the restored database.")?;
    Ok(db)
}

fn cipher(passphrase: &str, salt: &[u8]) -> Result<XChaCha20Poly1305, String> {
    // Format 01 fixes these parameters, so input bytes cannot raise KDF resource use.
    let params = Params::new(64 * 1024, 3, 4, Some(32)).expect("valid RFC 9106 parameters");
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0_u8; 32]);
    argon2
        .hash_password_into(passphrase.as_bytes(), salt, key.as_mut())
        .map_err(|_| "Could not derive the backup encryption key.")?;
    Ok(XChaCha20Poly1305::new((&*key).into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHRASE: &str = "synthetic orchard lantern proof";
    const ACCOUNT: &str = "Synthetic checking fixture";

    fn open_fixture(path: &Path) -> Workspace {
        let ws = Workspace::open(path).unwrap();
        let db = ws.connection.lock().unwrap();
        db.execute(
            "INSERT INTO accounts (id, name, currency) VALUES ('test', ?1, 'USD')",
            [ACCOUNT],
        )
        .unwrap();
        db.execute(
            "INSERT INTO account_valuations VALUES ('test','USD','2026-12-03',345678,'confirmed')",
            [],
        )
        .unwrap();
        drop(db);
        ws
    }

    #[test]
    fn encrypted_archive_round_trip_preserves_records_preferences_and_recovery_copy() {
        let temp = tempfile::tempdir().unwrap();
        let source_path = temp.path().join("source.sqlite");
        let destination_path = temp.path().join("destination.sqlite");
        let file = temp.path().join("export.mfbackup");
        let recovery = temp.path().join("recovery");
        let source = open_fixture(&source_path);
        source
            .update(workspace::PreferenceChange::PreferredModel(
                "gpt-6.2-sol".into(),
            ))
            .unwrap();
        export(&source, &file, PHRASE).unwrap();
        let ciphertext = fs::read(&file).unwrap();
        assert!(!ciphertext
            .windows(ACCOUNT.len())
            .any(|w| w == ACCOUNT.as_bytes()));
        assert!(export(&source, &file, PHRASE)
            .unwrap_err()
            .contains("already exists"));
        assert_eq!(fs::read(&file).unwrap(), ciphertext);
        drop(source);

        let destination = Workspace::open(&destination_path).unwrap();
        destination
            .update(workspace::PreferenceChange::PrivacyMode(true))
            .unwrap();
        let outcome = restore(&destination, &file, &recovery, PHRASE).unwrap();
        assert_eq!(outcome.workspace.preferences.preferred_model, "gpt-6.2-sol");
        drop(destination);
        let reopened = Workspace::open(&destination_path).unwrap();
        let balance: i64 = reopened
            .connection
            .lock()
            .unwrap()
            .query_row(
                "SELECT amount_minor FROM account_valuations WHERE account_id = 'test'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(balance, 345678);
        let rescue = read_archive(&recovery.join(outcome.safety_copy_name), PHRASE).unwrap();
        assert!(workspace::status(&rescue).unwrap().preferences.privacy_mode);
        let count: i64 = rescue
            .query_row("SELECT count(*) FROM accounts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn wrong_passphrase_tampering_and_failed_safety_copy_leave_live_database_intact() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("safe.mfbackup");
        let bad = temp.path().join("tampered.mfbackup");
        let recovery = temp.path().join("recovery");
        let ws = open_fixture(&temp.path().join("live.sqlite"));
        export(&ws, &file, PHRASE).unwrap();
        ws.update(workspace::PreferenceChange::PrivacyMode(true))
            .unwrap();
        let before = ws.status().unwrap().preferences;
        assert!(restore(&ws, &file, &recovery, "incorrect synthetic passphrase").is_err());
        let mut cipher = fs::read(&file).unwrap();
        let end = cipher.len() - 1;
        cipher[end] ^= 1;
        fs::write(&bad, cipher).unwrap();
        assert!(restore(&ws, &bad, &recovery, PHRASE).is_err());
        assert!(!recovery.exists());
        fs::write(&recovery, "blocks the recovery directory").unwrap();
        assert!(restore(&ws, &file, &recovery, PHRASE).is_err());
        assert_eq!(ws.status().unwrap().preferences, before);
        let count: i64 = ws
            .connection
            .lock()
            .unwrap()
            .query_row("SELECT count(*) FROM accounts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn upgrades_old_snapshots_before_restoring_and_rejects_future_versions() {
        let directory = tempfile::tempdir().unwrap();
        let archive = directory.path().join("old.mfbackup");
        let future = directory.path().join("future.mfbackup");
        let recovery = directory.path().join("rescue");
        let mut source = Connection::open_in_memory().unwrap();
        workspace::migrate(&mut source, 1).unwrap();
        source
            .execute(
                "INSERT INTO accounts VALUES ('legacy','Synthetic savings','USD')",
                [],
            )
            .unwrap();
        write_archive(&source, &archive, PHRASE).unwrap();
        source
            .pragma_update(None, "user_version", CURRENT_SCHEMA + 1)
            .unwrap();
        write_archive(&source, &future, PHRASE).unwrap();
        let dest = Workspace::open(&directory.path().join("destination.sqlite")).unwrap();
        assert!(restore(&dest, &future, &recovery, PHRASE)
            .unwrap_err()
            .contains("unsupported"));
        let result = restore(&dest, &archive, &recovery, PHRASE).unwrap();
        assert_eq!(result.workspace.schema_version, CURRENT_SCHEMA);
        let id: String = dest
            .connection
            .lock()
            .unwrap()
            .query_row("SELECT id FROM accounts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(id, "legacy");
    }
}
