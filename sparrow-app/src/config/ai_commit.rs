use serde::{Deserialize, Serialize};
use structdesc::FieldNames;

#[derive(FieldNames, Debug, Clone, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct AiCommitConfig {
    #[field_names(
        desc = "Enable AI commit-message generation in Source Control."
    )]
    pub enabled: bool,
    #[field_names(desc = "AI provider for commit messages.")]
    pub provider: String,
    #[field_names(skip)]
    pub provider_chosen: bool,
    #[field_names(desc = "HTTPS API base URL for a custom OpenAI-compatible service, including any version path.")]
    pub cloud_base_url: String,
    #[field_names(desc = "Model ID for OpenRouter or a custom OpenAI-compatible service.")]
    pub cloud_model: String,
    #[field_names(
        desc = "Local Ollama server URL. Sparrow only accepts loopback HTTP endpoints."
    )]
    pub base_url: String,
    #[field_names(desc = "Installed Ollama model name, as shown by `ollama list`.")]
    pub model: String,
    #[field_names(
        desc = "Preferred subject style (imperative, conventional, or match-recent for recent local examples)."
    )]
    pub style: String,
    #[field_names(desc = "Language for the generated commit subject.")]
    pub language: String,
    #[field_names(
        desc = "Maximum number of redacted diff characters sent to the selected model."
    )]
    pub max_diff_chars: usize,
    #[field_names(desc = "Comma-separated glob patterns excluded from AI context.")]
    pub exclude_globs: String,
}

impl Default for AiCommitConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            provider: "ollama".into(),
            provider_chosen: false,
            cloud_base_url: String::new(),
            cloud_model: String::new(),
            base_url: "http://127.0.0.1:11434".into(),
            model: String::new(),
            style: "imperative".into(),
            language: "English".into(),
            max_diff_chars: 20_000,
            exclude_globs: "**/.env*,**/*.pem,**/*.key,**/*.p12,**/*.pfx,**/*.keystore,**/id_rsa*,**/id_ed25519*,**/.ssh/**,**/.aws/**,**/.netrc,**/.npmrc,**/.pypirc,**/secrets/**,**/credentials.json,**/.sparrow/**,**/target/**,**/build/**,**/.dart_tool/**,**/.gradle/**,**/node_modules/**,**/vendor/**,**/Pods/**,**/DerivedData/**,**/generated/**,**/*.g.dart,**/*.min.js,**/*.map,**/Cargo.lock,**/pubspec.lock".into(),
        }
    }
}

impl AiCommitConfig {
    // Stored provider ID, display name, and optional OpenRouter model ID prefix.
    pub(crate) const PROVIDERS: [(&str, &str, Option<&str>); 8] = [
        ("ollama", "Local Ollama", None),
        ("openrouter", "OpenRouter", None),
        ("gemini", "Gemini via OpenRouter", Some("google/gemini-")),
        ("claude", "Claude via OpenRouter", Some("anthropic/")),
        ("chatgpt", "ChatGPT models via OpenRouter", Some("openai/")),
        ("qwen", "Qwen via OpenRouter", Some("qwen/")),
        ("deepseek", "DeepSeek via OpenRouter", Some("deepseek/")),
        ("compatible", "Custom HTTPS provider", None),
    ];

    pub(crate) fn provider_label(id: &str) -> String {
        Self::PROVIDERS
            .iter()
            .find(|(provider, _, _)| *provider == id)
            .map_or(id, |(_, label, _)| *label)
            .to_owned()
    }

    pub(crate) fn openrouter_model_prefix(id: &str) -> Option<&'static str> {
        Self::PROVIDERS
            .iter()
            .find(|(provider, _, _)| *provider == id)
            .and_then(|(_, _, namespace)| *namespace)
    }

    pub(crate) fn needs_provider_choice(&self) -> bool {
        match self.provider.as_str() {
            "ollama" => !self.provider_chosen && self.model.trim().is_empty(),
            id => !Self::PROVIDERS.iter().any(|(provider, _, _)| *provider == id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_choice_is_required_only_for_unconfigured_or_unknown_providers() {
        let mut config = AiCommitConfig::default();
        assert!(config.needs_provider_choice());
        config.model = "existing-local-model".into();
        assert!(!config.needs_provider_choice());
        config.model.clear();
        config.provider_chosen = true;
        assert!(!config.needs_provider_choice());
        for (provider, _, _) in &AiCommitConfig::PROVIDERS[1..] {
            config.provider_chosen = false;
            config.provider = (*provider).into();
            assert!(!config.needs_provider_choice());
        }
        config.provider = "unknown".into();
        assert!(config.needs_provider_choice());
    }

    #[test]
    fn saved_local_provider_choice_survives_configuration_reload() {
        let config: AiCommitConfig =
            toml::from_str("provider = 'ollama'\nprovider-chosen = true\n").unwrap();
        assert!(config.model.is_empty());
        assert!(!config.needs_provider_choice());
    }
}
