//! Who is vanished (`vanish.json`, as the SMP wrote it), so it lasts over a restart and a rejoin.
//! The game hides them from everyone without `staff-tools.vanish.see`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{observer::Original, store};

/// `vanish.json`: the vanished players by UUID, with the name last seen.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Data {
    vanished: BTreeMap<String, String>,
    /// Written before entering spectator, including on the first join after an upgrade.
    original: BTreeMap<String, Original>,
}

pub struct Vanish {
    path: PathBuf,
    data: Data,
    /// Return modes read at the start and not yet checked against the player: a change whose
    /// write failed before the restart would leave an older mode in the file.
    loaded: BTreeSet<String>,
    /// Memory is ahead of the file: written again until it takes.
    unsaved: bool,
}

impl Vanish {
    /// `vanish.json` in `dir`; an error when it exists but can't be read.
    pub fn open(dir: &Path) -> Result<Self, String> {
        let path = dir.join("vanish.json");
        // A damaged file keeps everyone in it vanished: the UUIDs that can still be read.
        let data = store::read_json_or_salvage(&path, |text| Data {
            vanished: store::uuids_in(text)
                .into_iter()
                .map(|u| (store::uuid_string(u), "?".to_owned()))
                .collect(),
            ..Data::default()
        })?;
        let loaded = data.original.keys().cloned().collect();
        Ok(Self {
            path,
            data,
            loaded,
            unsaved: false,
        })
    }

    /// Whether the saved return mode still comes from the file, unchecked against the player.
    pub fn unconfirmed(&self, uuid: u128) -> bool {
        self.loaded.contains(&store::uuid_string(uuid))
    }

    /// The saved return mode is checked or replaced.
    pub fn confirm(&mut self, uuid: u128) {
        self.loaded.remove(&store::uuid_string(uuid));
    }

    fn write(&mut self) -> Result<(), String> {
        let written = store::write_json(&self.path, &self.data);
        self.unsaved = written.is_err();
        written
    }

    /// Writes again what an earlier write left only in memory.
    pub fn retry(&mut self) {
        if self.unsaved && self.write().is_ok() {
            println!("[staff-tools] vanish.json is saved again");
        }
    }

    pub fn is(&self, uuid: u128) -> bool {
        self.data.vanished.contains_key(&store::uuid_string(uuid))
    }

    pub fn is_empty(&self) -> bool {
        self.data.vanished.is_empty()
    }

    pub fn names(&self) -> Vec<&str> {
        self.data.vanished.values().map(String::as_str).collect()
    }

    pub fn original(&self, uuid: u128) -> Option<Original> {
        self.data.original.get(&store::uuid_string(uuid)).copied()
    }

    /// The server already applied a manual change. Even if persistence fails, never
    /// restore the previous (possibly more privileged) mode when the player appears.
    pub fn remember_mode(&mut self, uuid: u128, mode: Original) -> Result<(), String> {
        let key = store::uuid_string(uuid);
        self.confirm(uuid);
        self.data.original.insert(key, mode);
        self.write()
    }

    /// Revocation takes effect in memory even if the disk is unavailable. An
    /// original without membership is a pending safe return, including after restart.
    pub fn revoke(&mut self, uuid: u128) {
        self.data.vanished.remove(&store::uuid_string(uuid));
        if let Err(error) = self.write() {
            eprintln!("[staff-tools] revoking vanish: {error}");
        }
    }

    pub fn finish_return(&mut self, uuid: u128) {
        self.confirm(uuid);
        if self
            .data
            .original
            .remove(&store::uuid_string(uuid))
            .is_some()
            && let Err(error) = self.write()
        {
            eprintln!("[staff-tools] clearing saved mode: {error}");
        }
    }

    /// Commit the visibility and return mode in the same atomic write.
    pub fn set(
        &mut self,
        uuid: u128,
        name: &str,
        original: Option<Original>,
    ) -> Result<(), String> {
        self.confirm(uuid);
        let key = store::uuid_string(uuid);
        let mut next = self.data.clone();
        let changed = key.clone();
        if let Some(original) = original {
            next.vanished.insert(key.clone(), name.to_owned());
            next.original.insert(key, original);
        } else {
            next.vanished.remove(&key);
            next.original.remove(&key);
        }
        store::write_json(&self.path, &next)?;
        self.data = next;
        self.loaded.remove(&changed);
        self.unsaved = false;
        Ok(())
    }
}
