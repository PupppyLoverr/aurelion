use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenAiCompatibleConfig {
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
    pub system_prompt: Option<String>,
}

impl OpenAiCompatibleConfig {
    pub fn openrouter(model: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            base_url: "https://openrouter.ai/api/v1".into(),
            model: model.into(),
            api_key: Some(api_key.into()),
            system_prompt: None,
        }
    }

    pub fn local_llama(base_url: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            model: model.into(),
            api_key: None,
            system_prompt: None,
        }
    }

    pub fn ollama(model: impl Into<String>) -> Self {
        Self::local_llama("http://127.0.0.1:11434/v1", model)
    }

    pub fn chat(&self, prompt: &str) -> Result<String, ProviderError> {
        if self.base_url.trim().is_empty() || self.model.trim().is_empty() {
            return Err(ProviderError::InvalidConfig);
        }
        if prompt.trim().is_empty() {
            return Err(ProviderError::EmptyPrompt);
        }
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let mut messages = Vec::new();
        if let Some(system) = &self.system_prompt
            && !system.trim().is_empty()
        {
            messages.push(json!({ "role": "system", "content": system }));
        }
        messages.push(json!({ "role": "user", "content": prompt }));
        let body = json!({
            "model": self.model,
            "messages": messages,
            "temperature": 0.2,
        });

        let mut request = ureq::post(&url).header("Content-Type", "application/json");
        if let Some(api_key) = &self.api_key
            && !api_key.trim().is_empty()
        {
            request = request.header("Authorization", &format!("Bearer {api_key}"));
        }
        let response_text = request
            .send(
                &serde_json::to_string(&body)
                    .map_err(|error| ProviderError::Decode(error.to_string()))?,
            )
            .map_err(|error| ProviderError::Http(error.to_string()))?
            .body_mut()
            .read_to_string()
            .map_err(|error| ProviderError::Http(error.to_string()))?;

        let value: Value = serde_json::from_str(&response_text)
            .map_err(|error| ProviderError::Decode(error.to_string()))?;
        value["choices"][0]["message"]["content"]
            .as_str()
            .map(str::trim)
            .map(str::to_string)
            .ok_or_else(|| ProviderError::Decode("missing choices[0].message.content".into()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposioConfig {
    pub endpoint: String,
    pub api_key: Option<String>,
}

impl Default for ComposioConfig {
    fn default() -> Self {
        Self {
            endpoint: "https://connect.composio.dev/mcp".into(),
            api_key: None,
        }
    }
}

impl ComposioConfig {
    pub fn rpc(&self, method: &str, params: Value) -> Result<Value, ProviderError> {
        let mut request = ureq::post(&self.endpoint)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream");
        if let Some(api_key) = &self.api_key
            && !api_key.trim().is_empty()
        {
            request = request.header("x-api-key", api_key);
        }
        let payload = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": method,
            "params": params,
        });
        let text = request
            .send(
                &serde_json::to_string(&payload)
                    .map_err(|error| ProviderError::Decode(error.to_string()))?,
            )
            .map_err(|error| ProviderError::Http(error.to_string()))?
            .body_mut()
            .read_to_string()
            .map_err(|error| ProviderError::Http(error.to_string()))?;
        serde_json::from_str(&text).map_err(|error| ProviderError::Decode(error.to_string()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstaBoxClient {
    pub base_url: String,
    pub api_key: String,
}

impl InstaBoxClient {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            base_url: "https://api.instabox.sh/v1".into(),
            api_key: api_key.into(),
        }
    }

    pub fn list_machines(&self) -> Result<Value, ProviderError> {
        self.get_json("/machines")
    }

    pub fn create_machine(
        &self,
        name: &str,
        vcpus: u8,
        memory_mib: u32,
    ) -> Result<Value, ProviderError> {
        if name.trim().is_empty() || vcpus == 0 || memory_mib < 512 {
            return Err(ProviderError::InvalidConfig);
        }
        self.post_json(
            "/machines",
            json!({
                "name": name,
                "vcpus": vcpus,
                "memory_mb": memory_mib,
            }),
        )
    }

    pub fn resume_machine(&self, machine_id: &str) -> Result<Value, ProviderError> {
        if machine_id.trim().is_empty() {
            return Err(ProviderError::InvalidConfig);
        }
        self.post_json(&format!("/machines/{machine_id}/resume"), json!({}))
    }

    pub fn create_ssh_connection(&self, machine_id: &str) -> Result<Value, ProviderError> {
        if machine_id.trim().is_empty() {
            return Err(ProviderError::InvalidConfig);
        }
        self.post_json(&format!("/machines/{machine_id}/connections"), json!({}))
    }

    pub fn snapshot_machine(&self, machine_id: &str, label: &str) -> Result<Value, ProviderError> {
        if machine_id.trim().is_empty() || label.trim().is_empty() {
            return Err(ProviderError::InvalidConfig);
        }
        self.post_json(
            &format!("/machines/{machine_id}/snapshots"),
            json!({ "name": label }),
        )
    }

    fn get_json(&self, path: &str) -> Result<Value, ProviderError> {
        if self.api_key.trim().is_empty() {
            return Err(ProviderError::InvalidConfig);
        }
        let url = format!("{}{}", self.base_url.trim_end_matches('/'), path);
        let text = ureq::get(&url)
            .header("Authorization", &format!("Bearer {}", self.api_key))
            .call()
            .map_err(|error| ProviderError::Http(error.to_string()))?
            .body_mut()
            .read_to_string()
            .map_err(|error| ProviderError::Http(error.to_string()))?;
        serde_json::from_str(&text).map_err(|error| ProviderError::Decode(error.to_string()))
    }

    fn post_json(&self, path: &str, payload: Value) -> Result<Value, ProviderError> {
        if self.api_key.trim().is_empty() {
            return Err(ProviderError::InvalidConfig);
        }
        let url = format!("{}{}", self.base_url.trim_end_matches('/'), path);
        let text = ureq::post(&url)
            .header("Authorization", &format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .send(
                &serde_json::to_string(&payload)
                    .map_err(|error| ProviderError::Decode(error.to_string()))?,
            )
            .map_err(|error| ProviderError::Http(error.to_string()))?
            .body_mut()
            .read_to_string()
            .map_err(|error| ProviderError::Http(error.to_string()))?;
        serde_json::from_str(&text).map_err(|error| ProviderError::Decode(error.to_string()))
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ProviderError {
    #[error("provider base_url, model, or api_key is invalid")]
    InvalidConfig,
    #[error("prompt cannot be empty")]
    EmptyPrompt,
    #[error("HTTP request failed: {0}")]
    Http(String),
    #[error("failed to decode provider response: {0}")]
    Decode(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructs_openrouter_and_ollama_configs() {
        let or = OpenAiCompatibleConfig::openrouter("openai/gpt-5-mini", "sk-test");
        assert_eq!(or.base_url, "https://openrouter.ai/api/v1");
        let local = OpenAiCompatibleConfig::ollama("qwen2.5:0.5b");
        assert_eq!(local.base_url, "http://127.0.0.1:11434/v1");
        assert!(local.api_key.is_none());
    }

    #[test]
    fn rejects_empty_prompts_before_network() {
        let local = OpenAiCompatibleConfig::ollama("qwen2.5:0.5b");
        assert_eq!(local.chat("   "), Err(ProviderError::EmptyPrompt));
    }

    #[test]
    fn rejects_missing_instabox_key_before_network() {
        let client = InstaBoxClient::new("");
        assert_eq!(client.list_machines(), Err(ProviderError::InvalidConfig));
    }
}
