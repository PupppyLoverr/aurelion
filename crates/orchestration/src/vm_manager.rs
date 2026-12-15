use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{GuestOs, VmConfig, VmConfigError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VmStatus {
    Stopped,
    Running,
}

#[derive(Debug, Error)]
pub enum VmLifecycleError {
    #[error(transparent)]
    Config(#[from] VmConfigError),
    #[error("VM not found: {0}")]
    NotFound(String),
    #[error("VM is already running: {0}")]
    AlreadyRunning(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("qemu-img failed: {0}")]
    DiskCreate(String),
}

pub struct VmManager {
    registry_path: PathBuf,
    configs: BTreeMap<String, VmConfig>,
    running: BTreeMap<String, Child>,
}

impl VmManager {
    pub fn open(registry_path: impl Into<PathBuf>) -> Result<Self, VmLifecycleError> {
        let registry_path = registry_path.into();
        let configs = if registry_path.exists() {
            let raw = std::fs::read_to_string(&registry_path)?;
            serde_json::from_str(&raw)?
        } else {
            BTreeMap::new()
        };
        Ok(Self {
            registry_path,
            configs,
            running: BTreeMap::new(),
        })
    }

    pub fn preset(name: impl Into<String>, guest: GuestOs, disk_dir: &Path) -> VmConfig {
        let name = name.into();
        let (cpus, memory_mib, storage_gib) = match guest {
            GuestOs::Omarchy => (4, 4096, 32),
            GuestOs::Linux => (2, 2048, 24),
            GuestOs::Windows => (4, 8192, 64),
            GuestOs::MacOs => (4, 8192, 64),
        };
        VmConfig {
            disk_image: disk_dir.join(format!("{name}.qcow2")),
            name,
            guest,
            cpus,
            memory_mib,
            storage_gib,
            shared_directory: None,
        }
    }

    pub fn register(&mut self, config: VmConfig) -> Result<(), VmLifecycleError> {
        config.validate()?;
        self.configs.insert(config.name.clone(), config);
        self.save()
    }

    pub fn list(&self) -> Vec<(VmConfig, VmStatus)> {
        self.configs
            .values()
            .map(|cfg| (cfg.clone(), self.status(&cfg.name)))
            .collect()
    }

    pub fn status(&self, name: &str) -> VmStatus {
        if self.running.contains_key(name) {
            VmStatus::Running
        } else {
            VmStatus::Stopped
        }
    }

    pub fn create_disk(&self, name: &str) -> Result<PathBuf, VmLifecycleError> {
        let cfg = self
            .configs
            .get(name)
            .ok_or_else(|| VmLifecycleError::NotFound(name.into()))?;
        if let Some(parent) = cfg.disk_image.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let output = Command::new("qemu-img")
            .args([
                "create",
                "-f",
                "qcow2",
                &cfg.disk_image.to_string_lossy(),
                &format!("{}G", cfg.storage_gib),
            ])
            .output()?;
        if !output.status.success() {
            return Err(VmLifecycleError::DiskCreate(
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ));
        }
        Ok(cfg.disk_image.clone())
    }

    pub fn start(&mut self, name: &str) -> Result<u32, VmLifecycleError> {
        if self.running.contains_key(name) {
            return Err(VmLifecycleError::AlreadyRunning(name.into()));
        }
        let cfg = self
            .configs
            .get(name)
            .ok_or_else(|| VmLifecycleError::NotFound(name.into()))?;
        let mut cmd = cfg.qemu_command()?;
        let child = cmd.spawn()?;
        let pid = child.id();
        self.running.insert(name.to_string(), child);
        Ok(pid)
    }

    pub fn stop(&mut self, name: &str) -> Result<bool, VmLifecycleError> {
        if let Some(mut child) = self.running.remove(name) {
            let _ = child.kill();
            let _ = child.wait();
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn save(&self) -> Result<(), VmLifecycleError> {
        if let Some(parent) = self.registry_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(
            &self.registry_path,
            serde_json::to_string_pretty(&self.configs)?,
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_and_persists_omarchy_vm_preset() {
        let dir = std::env::temp_dir().join(format!("aurelion_vm_test_{}", std::process::id()));
        let reg = dir.join("vms.json");
        let mut mgr = VmManager::open(&reg).unwrap();
        let cfg = VmManager::preset("omarchy-dev", GuestOs::Omarchy, &dir);
        mgr.register(cfg).unwrap();

        let reloaded = VmManager::open(&reg).unwrap();
        let list = reloaded.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].0.guest, GuestOs::Omarchy);
        assert_eq!(list[0].1, VmStatus::Stopped);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
