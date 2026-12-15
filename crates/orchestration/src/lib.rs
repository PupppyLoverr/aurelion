pub mod config;
pub mod remote;
pub mod vm_manager;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Command;
use std::thread;

pub use config::{AppConfig, DemoPayload, default_harnesses};
pub use remote::{RemoteError, SshSpace};
pub use vm_manager::{VmLifecycleError, VmManager, VmStatus};

use aurelion_integrations::{HarnessError, HarnessProfile};
use aurelion_ui_model::ExecutionSpace;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuestOs {
    Windows,
    MacOs,
    Linux,
    Omarchy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VmConfig {
    pub name: String,
    pub guest: GuestOs,
    pub cpus: u8,
    pub memory_mib: u32,
    pub storage_gib: u32,
    pub disk_image: PathBuf,
    pub shared_directory: Option<PathBuf>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum VmConfigError {
    #[error("VM name and disk image are required")]
    MissingIdentity,
    #[error("VM CPU count must be between 1 and 64")]
    InvalidCpu,
    #[error("VM memory must be between 512 MiB and 256 GiB")]
    InvalidMemory,
    #[error("VM storage must be between 8 GiB and 8 TiB")]
    InvalidStorage,
    #[error("macOS guests require an Apple Silicon macOS host")]
    UnsupportedMacGuest,
}

impl VmConfig {
    pub fn validate(&self) -> Result<(), VmConfigError> {
        if self.name.trim().is_empty() || self.disk_image.as_os_str().is_empty() {
            return Err(VmConfigError::MissingIdentity);
        }
        if !(1..=64).contains(&self.cpus) {
            return Err(VmConfigError::InvalidCpu);
        }
        if !(512..=262_144).contains(&self.memory_mib) {
            return Err(VmConfigError::InvalidMemory);
        }
        if !(8..=8_192).contains(&self.storage_gib) {
            return Err(VmConfigError::InvalidStorage);
        }
        if self.guest == GuestOs::MacOs
            && !(cfg!(target_os = "macos") && cfg!(target_arch = "aarch64"))
        {
            return Err(VmConfigError::UnsupportedMacGuest);
        }
        Ok(())
    }

    pub fn qemu_command(&self) -> Result<Command, VmConfigError> {
        self.validate()?;
        let binary = if cfg!(target_arch = "aarch64") {
            "qemu-system-aarch64"
        } else {
            "qemu-system-x86_64"
        };
        let mut command = Command::new(binary);
        command.args([
            "-name",
            &self.name,
            "-smp",
            &self.cpus.to_string(),
            "-m",
            &self.memory_mib.to_string(),
            "-drive",
            &format!("file={},if=virtio", self.disk_image.display()),
            "-nic",
            "user,model=virtio-net-pci",
        ]);
        if let Some(directory) = &self.shared_directory {
            command.args([
                "-virtfs",
                &format!(
                    "local,path={},mount_tag=aurelion,security_model=mapped-xattr",
                    directory.display()
                ),
            ]);
        }
        Ok(command)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Teammate {
    pub name: String,
    pub persona: String,
    pub voice: Option<String>,
    pub harness: HarnessProfile,
    pub preferred_space: ExecutionSpace,
    pub tags: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwarmJob {
    pub teammate: String,
    pub prompt: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwarmResult {
    pub teammate: String,
    pub response: Result<String, String>,
}

#[derive(Debug, Error)]
pub enum SwarmError {
    #[error("teammate name cannot be empty")]
    EmptyName,
    #[error("duplicate teammate: {0}")]
    Duplicate(String),
    #[error("unknown teammate: {0}")]
    Unknown(String),
    #[error("swarm must contain between 1 and 32 jobs")]
    InvalidSize,
}

#[derive(Debug, Clone, Default)]
pub struct Swarm {
    teammates: BTreeMap<String, Teammate>,
}

impl Swarm {
    pub fn add(&mut self, teammate: Teammate) -> Result<(), SwarmError> {
        let name = teammate.name.trim().to_ascii_lowercase();
        if name.is_empty() {
            return Err(SwarmError::EmptyName);
        }
        if self.teammates.contains_key(&name) {
            return Err(SwarmError::Duplicate(name));
        }
        self.teammates.insert(name, teammate);
        Ok(())
    }

    pub fn run(&self, jobs: Vec<SwarmJob>) -> Result<Vec<SwarmResult>, SwarmError> {
        if jobs.is_empty() || jobs.len() > 32 {
            return Err(SwarmError::InvalidSize);
        }
        let mut handles = Vec::with_capacity(jobs.len());
        for job in jobs {
            let teammate = self
                .teammates
                .get(&job.teammate.to_ascii_lowercase())
                .cloned()
                .ok_or_else(|| SwarmError::Unknown(job.teammate.clone()))?;
            handles.push(thread::spawn(move || SwarmResult {
                teammate: teammate.name,
                response: teammate
                    .harness
                    .run(&job.prompt)
                    .map(|response| response.text)
                    .map_err(|error: HarnessError| error.to_string()),
            }));
        }
        Ok(handles
            .into_iter()
            .map(|handle| {
                handle.join().unwrap_or_else(|_| SwarmResult {
                    teammate: "unknown".into(),
                    response: Err("teammate worker panicked".into()),
                })
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn teammate(name: &str) -> Teammate {
        Teammate {
            name: name.into(),
            persona: "Concise".into(),
            voice: None,
            harness: HarnessProfile {
                name: "echo".into(),
                program: "printf".into(),
                arguments: vec!["%s".into(), "{prompt}".into()],
                model: None,
                working_directory: None,
                environment: BTreeMap::new(),
            },
            preferred_space: ExecutionSpace::Local,
            tags: BTreeSet::new(),
        }
    }

    #[test]
    fn runs_teammates_in_parallel() {
        let mut swarm = Swarm::default();
        swarm.add(teammate("Nova")).unwrap();
        swarm.add(teammate("Atlas")).unwrap();
        let results = swarm
            .run(vec![
                SwarmJob {
                    teammate: "nova".into(),
                    prompt: "research".into(),
                },
                SwarmJob {
                    teammate: "atlas".into(),
                    prompt: "ship".into(),
                },
            ])
            .unwrap();
        assert_eq!(results[0].response.as_deref(), Ok("research"));
        assert_eq!(results[1].response.as_deref(), Ok("ship"));
    }

    #[test]
    fn validates_vm_resources() {
        let vm = VmConfig {
            name: "omarchy".into(),
            guest: GuestOs::Omarchy,
            cpus: 4,
            memory_mib: 8192,
            storage_gib: 64,
            disk_image: "omarchy.qcow2".into(),
            shared_directory: None,
        };
        assert_eq!(vm.validate(), Ok(()));
    }
}
