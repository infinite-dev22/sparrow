//! Commit-message provider routing and credentials.

use std::{io::Read, time::Duration};

use reqwest::StatusCode;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use url::Url;
use zeroize::Zeroizing;

use crate::config::ai_commit::AiCommitConfig;

const OPENROUTER_BASE: &str = "https://openrouter.ai/api/v1/";
const KEYRING_SERVICE: &str = "dev.sparrow.sparrow.ai-commit";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Provider {
    Ollama,
    OpenRouter(Option<&'static str>),
    Compatible(CloudEndpoint),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CloudEndpoint(Url);

impl CloudEndpoint {
    fn parse(input: &str) -> Result<Self, String> {
        let mut url = Url::parse(input.trim())
            .map_err(|_| "Enter a valid HTTPS API base URL.".to_owned())?;
        if url.scheme() != "https"
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err("Cloud providers require an HTTPS API base URL without credentials, a query, or a fragment.".into());
        }
        if !url.path().ends_with('/') {
            let mut segments = url
                .path_segments_mut()
                .map_err(|_| "Enter a valid HTTPS API base URL.".to_owned())?;
            segments.push("");
        }
        Ok(Self(url))
    }

    pub(super) fn openrouter() -> Self {
        Self(Url::parse(OPENROUTER_BASE).expect("valid OpenRouter API base"))
    }

    pub(crate) fn label(&self) -> &str {
        self.0.as_str()
    }

    fn keyring_identity(&self) -> String {
        format!("{:x}", Sha256::digest(self.0.as_str().as_bytes()))
    }

    fn with_keyring<T>(
        &self,
        operation: impl FnOnce(keyring::Entry) -> Result<T, String>,
    ) -> Result<T, String> {
        crate::vcs_credentials::with_keyring_lock(|| {
            let entry =
                keyring::Entry::new(KEYRING_SERVICE, &self.keyring_identity())
                    .map_err(|_| {
                        "The operating-system credential store is unavailable."
                            .to_owned()
                    })?;
            operation(entry)
        })
    }

    pub(crate) fn save_key(&self, key: &str) -> Result<(), String> {
        validate_key(key)?;
        self.with_keyring(|entry| {
            entry.set_password(key).map_err(|_| {
                "The operating-system credential store rejected the API key.".into()
            })
        })
    }

    fn key(&self) -> Result<Zeroizing<String>, String> {
        self.with_keyring(|entry| {
            let key = entry.get_password().map(Zeroizing::new).map_err(|_| {
                "No API key is available for this endpoint. Connect it in AI Commit Messages settings.".to_owned()
            })?;
            validate_key(&key)?;
            Ok(key)
        })
    }

    fn list_models(&self) -> Result<Vec<String>, String> {
        const MAX_MODEL_LIST_BYTES: u64 = 8 * 1024 * 1024;
        let key = self.key()?;
        let url = self
            .0
            .join("models")
            .map_err(|_| "Invalid HTTPS API base URL.".to_owned())?;
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|_| "Unable to prepare the model-list request.".to_owned())?;
        let response =
            client
                .get(url)
                .bearer_auth(key.as_str())
                .send()
                .map_err(|_| {
                    "Could not retrieve models from this endpoint.".to_owned()
                })?;
        if !response.status().is_success() {
            return Err(self.status_message(response.status()));
        }
        let mut bytes = Vec::new();
        response
            .take(MAX_MODEL_LIST_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Unable to read the provider model list.".to_owned())?;
        if bytes.len() as u64 > MAX_MODEL_LIST_BYTES {
            return Err(
                "The provider model list exceeded the response size limit.".into()
            );
        }
        parse_models(&bytes, &key)
    }

    pub(crate) fn remove_key(&self) -> Result<(), String> {
        self.with_keyring(|entry| match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => {
                Err("Unable to remove the key from the operating-system store."
                    .into())
            }
        })
    }
}

fn parse_models(bytes: &[u8], key: &str) -> Result<Vec<String>, String> {
    #[derive(Deserialize)]
    struct List {
        data: Vec<Model>,
    }
    #[derive(Deserialize)]
    struct Model {
        id: String,
    }
    let mut models = serde_json::from_slice::<List>(bytes)
        .map_err(|_| {
            "The endpoint did not return an OpenAI-compatible model list.".to_owned()
        })?
        .data
        .into_iter()
        .map(|model| model.id)
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 256
                && id.bytes().all(|byte| byte.is_ascii_graphic())
                && !id.contains(key)
        })
        .collect::<Vec<_>>();
    models.sort_unstable();
    models.dedup();
    Ok(models)
}

fn validate_key(key: &str) -> Result<(), String> {
    if key.is_empty()
        || key.len() > 4096
        || !key.bytes().all(|byte| byte.is_ascii_graphic())
    {
        return Err("Enter a valid API key without whitespace.".into());
    }
    Ok(())
}

impl Provider {
    pub(crate) fn configured(config: &AiCommitConfig) -> Result<Self, String> {
        match config.provider.as_str() {
            "ollama" => Ok(Self::Ollama),
            "openrouter" => Ok(Self::OpenRouter(None)),
            "compatible" => {
                CloudEndpoint::parse(&config.cloud_base_url).map(Self::Compatible)
            }
            id => AiCommitConfig::openrouter_model_prefix(id)
                .map(|prefix| Self::OpenRouter(Some(prefix)))
                .ok_or_else(|| "Choose a supported AI commit provider in Settings.".into()),
        }
    }

    pub(crate) fn uses_openrouter(&self) -> bool {
        matches!(self, Self::OpenRouter(_))
    }

    pub(crate) fn accepts_model(&self, model: &str) -> bool {
        match self {
            Self::OpenRouter(Some(prefix)) => model
                .trim()
                .strip_prefix(prefix)
                .is_some_and(|name| !name.is_empty()),
            _ => true,
        }
    }

    pub(crate) fn discover_models(&self, local_url: &str) -> Result<Vec<String>, String> {
        let Some(endpoint) = self.cloud_endpoint() else {
            return super::list_models(local_url);
        };
        let mut models = endpoint.list_models()?;
        models.retain(|model| self.accepts_model(model));
        Ok(models)
    }

    pub(crate) fn cloud_endpoint(&self) -> Option<CloudEndpoint> {
        match self {
            Self::Ollama => None,
            Self::OpenRouter(_) => Some(CloudEndpoint::openrouter()),
            Self::Compatible(endpoint) => Some(endpoint.clone()),
        }
    }
}

pub(super) trait ChatProvider {
    fn completion_url(&self) -> Result<Url, String>;
    fn credential(&self) -> Result<Option<Zeroizing<String>>, String>;
    fn status_message(&self, status: StatusCode) -> String;
}

pub(super) struct LocalChat<'a>(pub &'a str);

impl ChatProvider for LocalChat<'_> {
    fn completion_url(&self) -> Result<Url, String> {
        super::local_base(self.0)?
            .join("v1/chat/completions")
            .map_err(|_| "Invalid local Ollama endpoint.".to_owned())
    }

    fn credential(&self) -> Result<Option<Zeroizing<String>>, String> {
        Ok(None)
    }

    fn status_message(&self, status: StatusCode) -> String {
        format!(
            "Ollama returned HTTP {} while generating a commit subject.",
            status.as_u16()
        )
    }
}

impl ChatProvider for CloudEndpoint {
    fn completion_url(&self) -> Result<Url, String> {
        self.0
            .join("chat/completions")
            .map_err(|_| "Invalid HTTPS API base URL.".to_owned())
    }

    fn credential(&self) -> Result<Option<Zeroizing<String>>, String> {
        self.key().map(Some)
    }

    fn status_message(&self, status: StatusCode) -> String {
        match status.as_u16() {
            401 => "The API key was rejected. Reconnect this provider in Settings.".into(),
            402 => "The provider requires credits for this request. Check your balance or choose another model.".into(),
            403 => "The API key does not have permission for this request.".into(),
            404 => "The endpoint or model was not found. Check the API base URL and model ID.".into(),
            429 => "The provider rate limit was reached. Wait before trying again.".into(),
            code => format!("The provider returned HTTP {code} while generating the commit subject."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_model_list_accepts_only_ids_and_never_displays_the_key() {
        let fixture = br#"{"data":[{"id":"owner/model:free"},{"id":"fixture-key"},{"id":""},{"id":"contains space"},{"id":"owner/model:free"},{"id":"owner/alternate"}]}"#;
        assert_eq!(
            parse_models(fixture, "fixture-key").unwrap(),
            ["owner/alternate", "owner/model:free"]
        );
        assert!(parse_models(br#"{"models":[]}"#, "fixture-key").is_err());
    }

    #[test]
    fn browser_providers_share_one_endpoint_and_accept_their_own_models() {
        let catalog = [
            ("gemini", "google/gemini-fixture"),
            ("claude", "anthropic/claude-fixture"),
            ("chatgpt", "openai/gpt-fixture"),
            ("qwen", "qwen/qwen-fixture"),
            ("deepseek", "deepseek/deepseek-fixture"),
        ];
        let mut config = AiCommitConfig {
            cloud_base_url: "https://unused.example/v1".into(),
            ..AiCommitConfig::default()
        };
        for (id, expected) in catalog {
            config.provider = id.into();
            let provider = Provider::configured(&config).unwrap();
            assert!(provider.uses_openrouter());
            assert_eq!(
                provider.cloud_endpoint(),
                Some(CloudEndpoint::openrouter())
            );
            let mut models = catalog.map(|(_, model)| model).to_vec();
            models.extend(["google/gemma-fixture", "anthropic/", "qwen-other/model"]);
            models.retain(|model| provider.accepts_model(model));
            assert_eq!(models, [expected]);
            assert!(!provider.accepts_model(""));
            assert!(provider.accepts_model(&format!(" {expected}:free ")));
        }

        config.provider = "openrouter".into();
        let provider = Provider::configured(&config).unwrap();
        assert!(provider.uses_openrouter());
        assert!(provider.accepts_model("other/example"));
        config.provider = "compatible".into();
        let provider = Provider::configured(&config).unwrap();
        assert!(!provider.uses_openrouter());
        assert!(provider.accepts_model("other/example"));
    }

    #[test]
    fn endpoint_routes_preserve_path_and_bind_the_key_to_the_normalized_url() {
        let endpoint = CloudEndpoint::parse("https://Example.org/v1").unwrap();
        let normalized =
            CloudEndpoint::parse("https://example.org:443/v1/").unwrap();
        let other = CloudEndpoint::parse("https://example.org/other/").unwrap();
        assert_eq!(endpoint, normalized);
        assert_eq!(endpoint.keyring_identity(), normalized.keyring_identity());
        assert_ne!(endpoint.keyring_identity(), other.keyring_identity());
        assert_eq!(
            endpoint.completion_url().unwrap().as_str(),
            "https://example.org/v1/chat/completions"
        );
        assert_eq!(
            CloudEndpoint::openrouter()
                .completion_url()
                .unwrap()
                .as_str(),
            "https://openrouter.ai/api/v1/chat/completions"
        );
    }

    #[test]
    fn endpoint_rejects_credentials_and_unsafe_url_parts() {
        for url in [
            "http://example.org/v1",
            "https://alice:key@example.org/v1",
            "https://example.org/v1?key=value",
            "https://example.org/v1#token",
            "file:///tmp/service",
        ] {
            assert!(CloudEndpoint::parse(url).is_err(), "accepted {url}");
        }
        assert!(validate_key("test\nkey").is_err());
        assert!(validate_key("").is_err());
    }

    #[test]
    fn cloud_status_reports_actionable_errors_without_response_bodies() {
        let endpoint = CloudEndpoint::openrouter();
        for (code, text) in [
            (401, "key was rejected"),
            (402, "requires credits"),
            (403, "permission"),
            (404, "model was not found"),
            (429, "rate limit"),
        ] {
            assert!(
                endpoint
                    .status_message(StatusCode::from_u16(code).unwrap())
                    .contains(text)
            );
        }
    }
}
