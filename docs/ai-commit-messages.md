# AI Commit Messages

Sparrow's current AI commit-message integration supports local Ollama only. No cloud endpoint, provider key, OAuth flow, or shared API credential is configured or embedded. If Ollama is not installed/running, use **Settings → Version Control → AI Commit Messages** to configure its loopback URL and a model already installed in Ollama; use **Refresh local models** in the Source Control preview to discover models.

## Review-before-send workflow

1. Select the files you intend to commit in Source Control.
2. Click **AI ✦**. Sparrow builds a diff only for the checked paths, excludes configured sensitive/generated patterns, redacts common credential/private-key forms, and applies the configured character cap. If the style setting is `match-recent`, it also reads up to five recent local commit subject lines, never their diffs.
3. Review the exact system and user prompt shown in the preview, including its selected-path list, diff size, truncation status, redaction count, and any recent subjects included only as style examples. They are bounded, secret-redacted, and explicitly treated as untrusted text; nothing is sent until you click **Generate on local Ollama**.
4. Edit the generated subject if needed, then choose **Replace message** or **Append message**. This only changes the commit-message editor; it does not stage, commit, or push anything.
5. Review the files and message, then use the existing Commit or Commit and Push actions.

The service accepts only HTTP loopback hosts (`localhost`, `127.0.0.1`, or `::1`), disables proxy use, limits diff and response sizes, and does not send unselected files. Exclusion globs are configurable; no automated redactor can guarantee detection of every secret, so inspect the preview before generating. Local inference may take up to 90 seconds; **Cancel generation** or closing the preview interrupts the active HTTP request, and closing the Source Control panel also cancels it. Cancellation stops Sparrow's request/connection; the local model server may take time to release inference resources.

The preview also has a repository-specific enable/disable action. It stores `sparrow.ai-commit.enabled` in that repository's `.git/config` (unset means enabled), writes no tracked project file, and is separate from the machine-wide setting. Sparrow checks the preference while building the preview and again immediately before generation; disabling it also cancels an active request.

## Settings and current limitations

The `ai-commit` settings group contains the enable flag, loopback Ollama URL, installed model, subject style, language, maximum diff characters, and comma-separated exclusions. Set style to `match-recent` to match up to five redacted local commit subjects; all other styles do not read recent history. Common environment files, private keys, credentials, build outputs, generated sources, maps, and lockfiles are excluded by default.

This is a partial provider implementation: OpenRouter PKCE, user-configured cloud endpoints and consent, and streaming are not available. Cancellation is implemented for the current local non-streaming request; cloud request cancellation and streaming have not been implemented. No live Ollama service or desktop UI was used for acceptance testing; local HTTP mocks cover model discovery, completion, and connection cancellation, while temporary Git repositories cover repository preference and style examples.

GitHub Models is intentionally not listed as an available implementation target: GitHub's official changelog says the playground, model catalog, inference API, and BYOK service were fully retired on July 30, 2026. This supersedes that provider item in the older master prompt. See [GitHub's retirement announcement](https://github.blog/changelog/2026-07-30-github-models-is-now-retired).
