use crate::ports::market_data::ProviderError;
use serde_json::Value;
use std::time::Duration;

pub fn build_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .user_agent("folio-pulse/0.1 (personal desktop portfolio tracker)")
        .build()
}

pub fn execute_json(
    req: ureq::Request,
    provider: &'static str,
) -> Result<Value, ProviderError> {
    match req.call() {
        Ok(resp) => resp.into_json::<Value>().map_err(|e| ProviderError::Parse {
            provider,
            detail: e.to_string(),
        }),
        Err(ureq::Error::Status(404, _)) => Err(ProviderError::NotFound(provider.to_string())),
        Err(ureq::Error::Status(code, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            let snippet: String = body.chars().take(180).collect();
            Err(ProviderError::Network(format!(
                "{provider} HTTP {code}: {snippet}"
            )))
        }
        Err(ureq::Error::Transport(e)) => {
            Err(ProviderError::Network(format!("{provider}: {e}")))
        }
    }
}

pub fn execute_post_json(
    req: ureq::Request,
    body: &Value,
    provider: &'static str,
) -> Result<Value, ProviderError> {
    match req.send_json(body.clone()) {
        Ok(resp) => resp.into_json::<Value>().map_err(|e| ProviderError::Parse {
            provider,
            detail: e.to_string(),
        }),
        Err(ureq::Error::Status(404, _)) => Err(ProviderError::NotFound(provider.to_string())),
        Err(ureq::Error::Status(code, resp)) => {
            let text = resp.into_string().unwrap_or_default();
            let snippet: String = text.chars().take(180).collect();
            Err(ProviderError::Network(format!(
                "{provider} HTTP {code}: {snippet}"
            )))
        }
        Err(ureq::Error::Transport(e)) => {
            Err(ProviderError::Network(format!("{provider}: {e}")))
        }
    }
}
