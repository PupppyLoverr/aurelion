use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserTarget {
    pub id: String,
    pub title: String,
    pub url: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(rename = "webSocketDebuggerUrl")]
    pub websocket_url: Option<String>,
}

#[derive(Debug, Error)]
pub enum BrowserError {
    #[error("browser CDP endpoint request failed: {0}")]
    Http(String),
    #[error("invalid browser target list: {0}")]
    Parse(#[from] serde_json::Error),
}

pub fn list_cdp_targets(endpoint: &str) -> Result<Vec<BrowserTarget>, BrowserError> {
    let url = format!("{}/json/list", endpoint.trim_end_matches('/'));
    let mut response = ureq::get(&url)
        .call()
        .map_err(|err| BrowserError::Http(err.to_string()))?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|err| BrowserError::Http(err.to_string()))?;
    let targets: Vec<BrowserTarget> = serde_json::from_str(&body)?;
    Ok(targets
        .into_iter()
        .filter(|target| target.kind == "page")
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cdp_target_json() {
        let json = r#"[{"id":"1","title":"Docs","url":"https://example.com","type":"page","webSocketDebuggerUrl":"ws://127.0.0.1:9222/devtools/page/1"}]"#;
        let targets: Vec<BrowserTarget> = serde_json::from_str(json).unwrap();
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].title, "Docs");
    }
}
