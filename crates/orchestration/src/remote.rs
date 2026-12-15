use std::process::Command;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshSpace {
    pub name: String,
    pub host: String,
    pub user: String,
    pub port: u16,
    pub identity_file: Option<String>,
    pub tailscale_hostname: Option<String>,
}

#[derive(Debug, Error)]
pub enum RemoteError {
    #[error("SSH host and user are required")]
    InvalidTarget,
    #[error("failed to start ssh: {0}")]
    Launch(#[from] std::io::Error),
    #[error("remote command failed with status {code:?}: {stderr}")]
    Failed { code: Option<i32>, stderr: String },
}

impl SshSpace {
    pub fn validate(&self) -> Result<(), RemoteError> {
        if self.host.trim().is_empty() || self.user.trim().is_empty() || self.port == 0 {
            return Err(RemoteError::InvalidTarget);
        }
        Ok(())
    }

    pub fn build_command(&self, remote_command: &str) -> Result<Command, RemoteError> {
        self.validate()?;
        let target_host = self
            .tailscale_hostname
            .as_deref()
            .filter(|host| !host.trim().is_empty())
            .unwrap_or(&self.host);
        let mut command = Command::new("ssh");
        command.args(["-o", "BatchMode=yes", "-p", &self.port.to_string()]);
        if let Some(identity) = &self.identity_file
            && !identity.trim().is_empty()
        {
            command.args(["-i", identity]);
        }
        command.arg(format!("{}@{}", self.user, target_host));
        command.arg(remote_command);
        Ok(command)
    }

    pub fn run(&self, remote_command: &str) -> Result<String, RemoteError> {
        let output = self.build_command(remote_command)?.output()?;
        if !output.status.success() {
            return Err(RemoteError::Failed {
                code: output.status.code(),
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_tailscale_hostname_when_configured() {
        let space = SshSpace {
            name: "cloud-dev".into(),
            host: "203.0.113.10".into(),
            user: "devin".into(),
            port: 2222,
            identity_file: Some("/tmp/id_ed25519".into()),
            tailscale_hostname: Some("devbox.tailnet.ts.net".into()),
        };
        let command = space.build_command("uname -a").unwrap();
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(args.contains(&"devin@devbox.tailnet.ts.net".to_string()));
        assert!(args.contains(&"2222".to_string()));
    }
}
