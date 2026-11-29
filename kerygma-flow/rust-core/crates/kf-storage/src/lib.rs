//! 100% pure-Rust local persistence backed by `redb` (theme presets, active theme, sermon library).

use std::path::Path;

use kf_domain::{Sermon, ThemeConfig};
use redb::{Database, ReadableTable, TableDefinition};
use thiserror::Error;

const KV_META: TableDefinition<&str, &[u8]> = TableDefinition::new("kv_meta");
const THEME_PRESETS: TableDefinition<&str, &[u8]> = TableDefinition::new("theme_presets");
const SERMONS: TableDefinition<&str, &[u8]> = TableDefinition::new("sermons");

const KEY_ACTIVE_THEME: &str = "active_theme";

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("redb database error: {0}")]
    Db(#[from] redb::DatabaseError),
    #[error("redb transaction error: {0}")]
    Transaction(#[from] redb::TransactionError),
    #[error("redb table error: {0}")]
    Table(#[from] redb::TableError),
    #[error("redb storage error: {0}")]
    Storage(#[from] redb::StorageError),
    #[error("redb commit error: {0}")]
    Commit(#[from] redb::CommitError),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
}

pub struct KerygmaStorage {
    db: Database,
}

impl KerygmaStorage {
    /// Opens or creates a `redb` database file and initializes all tables.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        if let Some(parent) = path.as_ref().parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let db = Database::create(path)?;
        let write_txn = db.begin_write()?;
        {
            let _ = write_txn.open_table(KV_META)?;
            let _ = write_txn.open_table(THEME_PRESETS)?;
            let _ = write_txn.open_table(SERMONS)?;
        }
        write_txn.commit()?;
        Ok(Self { db })
    }

    pub fn save_active_theme(&self, theme: &ThemeConfig) -> Result<(), StorageError> {
        let bytes = serde_json::to_vec(&theme.sanitized())?;
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(KV_META)?;
            table.insert(KEY_ACTIVE_THEME, bytes.as_slice())?;
        }
        write_txn.commit()?;
        Ok(())
    }

    pub fn load_active_theme(&self) -> Result<Option<ThemeConfig>, StorageError> {
        let read_txn = self.db.begin_read()?;
        let table = read_txn.open_table(KV_META)?;
        match table.get(KEY_ACTIVE_THEME)? {
            Some(guard) => {
                let theme: ThemeConfig = serde_json::from_slice(guard.value())?;
                Ok(Some(theme.sanitized()))
            }
            None => Ok(None),
        }
    }

    pub fn save_theme_preset(&self, name: &str, theme: &ThemeConfig) -> Result<(), StorageError> {
        let bytes = serde_json::to_vec(&theme.sanitized())?;
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(THEME_PRESETS)?;
            table.insert(name, bytes.as_slice())?;
        }
        write_txn.commit()?;
        Ok(())
    }

    pub fn list_theme_presets(&self) -> Result<Vec<(String, ThemeConfig)>, StorageError> {
        let read_txn = self.db.begin_read()?;
        let table = read_txn.open_table(THEME_PRESETS)?;
        let mut out = Vec::new();
        for entry in table.iter()? {
            let (k, v) = entry?;
            let theme: ThemeConfig = serde_json::from_slice(v.value())?;
            out.push((k.value().to_string(), theme.sanitized()));
        }
        Ok(out)
    }

    pub fn save_sermon(&self, sermon: &Sermon) -> Result<(), StorageError> {
        let bytes = serde_json::to_vec(sermon)?;
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(SERMONS)?;
            table.insert(sermon.id.as_str(), bytes.as_slice())?;
        }
        write_txn.commit()?;
        Ok(())
    }

    pub fn load_sermon(&self, sermon_id: &str) -> Result<Option<Sermon>, StorageError> {
        let read_txn = self.db.begin_read()?;
        let table = read_txn.open_table(SERMONS)?;
        match table.get(sermon_id)? {
            Some(guard) => Ok(Some(serde_json::from_slice(guard.value())?)),
            None => Ok(None),
        }
    }

    pub fn list_sermons(&self) -> Result<Vec<Sermon>, StorageError> {
        let read_txn = self.db.begin_read()?;
        let table = read_txn.open_table(SERMONS)?;
        let mut out = Vec::new();
        for entry in table.iter()? {
            let (_, v) = entry?;
            out.push(serde_json::from_slice(v.value())?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use kf_domain::{HighlightStyle, TemplateId};
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn persists_active_theme_presets_and_sermons_in_redb() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("kerygma.redb");

        let mut custom = ThemeConfig::for_template(TemplateId::ExpositoryEditorial);
        custom.font_scale = 1.25;
        custom.highlight_style = HighlightStyle::UnderlineAnimated;

        {
            let store = KerygmaStorage::open(&db_path).unwrap();
            assert_eq!(store.load_active_theme().unwrap(), None);
            store.save_active_theme(&custom).unwrap();
            store.save_theme_preset("Domingo Mañana", &custom).unwrap();
            store
                .save_sermon(&Sermon {
                    id: "s-1".to_string(),
                    title: "Sermón de Prueba".to_string(),
                    speaker: "Pastor".to_string(),
                    default_theme: custom,
                    scenes: vec![],
                })
                .unwrap();
        }

        // Reopen from disk to prove durability
        let reopened = KerygmaStorage::open(&db_path).unwrap();
        assert_eq!(reopened.load_active_theme().unwrap(), Some(custom));
        let presets = reopened.list_theme_presets().unwrap();
        assert_eq!(presets.len(), 1);
        assert_eq!(presets[0].0, "Domingo Mañana");
        assert_eq!(presets[0].1, custom);
        assert_eq!(reopened.list_sermons().unwrap().len(), 1);
    }
}
