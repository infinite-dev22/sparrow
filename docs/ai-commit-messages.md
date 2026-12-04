# AI commit messages

With files selected in Source Control, click **AI ✦**. If you have no provider or model configured, Sparrow offers **Local Ollama**, **OpenRouter**, five OpenRouter model families, and **Custom HTTPS provider**. Selecting a provider saves the choice in IDE settings and opens the local prompt review. **Cancel** leaves settings untouched. You can change providers later in **Settings → Version Control → AI Commit Messages**. Sparrow ships without a shared API key.

| Provider | Setup |
| --- | --- |
| Ollama | Use an installed model on the machine running Sparrow. The endpoint must be HTTP loopback. |
| OpenRouter | Apply the provider setting and click **Sign in to OpenRouter** to authorize Sparrow in your default browser. If the callback is unavailable, choose **Enter browser code** or paste your own OpenRouter API key. Enter a model ID or discover models from Commit. |
| Gemini, Claude, ChatGPT models, Qwen, and DeepSeek | Pick the family, then use **OpenRouter setup** in Commit to connect your OpenRouter account. Back in Commit, use **Refresh models** and choose an ID from the filtered list. Switching families keeps the same OpenRouter credential. |
| OpenAI-compatible | Apply the provider and its HTTPS API base URL with the version path, such as `https://your-provider.example/v1`. Paste your own API key and enter a model ID. **Refresh models** works when the provider implements `GET /models`. |

The five family choices use your OpenRouter account and its usage limits. Signing in does not link a subscription from the model vendor. Model availability can change. [OpenRouter model catalog](https://openrouter.ai/models)

Sparrow stores cloud keys in the OS credential store, addressed by the normalized HTTPS endpoint. The setup actions read clipboard content only when explicitly clicked and never display the key or authorization code. A credential store failure leaves the key unsaved. **Remove saved key** removes Sparrow's copy. Revoke the credential with the provider to invalidate it elsewhere. OpenRouter browser sign-in uses PKCE S256, a loopback callback matched to a random state, and a cancellable ten-minute sign-in window. The browser-code workflow uses the documented serverless callback alternative. [OpenRouter OAuth documentation](https://openrouter.ai/docs/guides/overview/auth/oauth)

## Review before sending

1. Select the files to include in Source Control and click **AI ✦**. Sparrow builds a diff from the checked paths, excludes configured sensitive and generated files, redacts common secret formats, and applies the character cap. **Match recent** includes up to five redacted local commit subjects as style examples.
2. Review the prompt. Ollama receives it on this machine after you click **Generate on local Ollama**. For a cloud provider, check the endpoint and model, approve sending the reviewed prompt off this machine, and click **Send reviewed prompt**. Approval is cleared after submission and when settings, selection, or prompt change. Provider charges and retention policies apply. [OpenRouter terms](https://openrouter.ai/terms) · [OpenRouter privacy policy](https://openrouter.ai/privacy/)
3. Edit the suggestion if necessary. **Replace message** and **Append message** change only the commit-message editor.
4. Use **Commit** or **Commit and Push** when the selection and message are ready.

HTTP redirects are disabled for completion requests and model discovery. Sparrow filters common secrets and removes a matching configured API key from the serialized prompt and displayed result. Review the checked files and prompt before sending because automated redaction can miss credentials in unusual formats. **Cancel generation** and closing the preview cancel the active request.

**Test connection** in cloud settings sends a trivial prompt using the configured model. It includes no project data and can use provider credits. Repository-level opt-out lives in the local Git config and is checked again before generation. The global enable flag and per-repository preference apply to every provider.

## Verification and open work

Offline tests cover provider-choice defaults and compatibility with existing configurations, family filtering and shared credential endpoint routing, the RFC PKCE vector, callback state and input validation, cancellation and expiry checks, normalized endpoint routing, consent, prepared request headers, redaction, model-list parsing, and provider error mapping. The native chooser, real browser callback and exchange, credential storage by OS, and provider inference remain unverified in the unattended environment. The existing loopback HTTP integration tests require a sandbox that allows private sockets. Streaming and direct-provider API key presets remain open.

GitHub Models was retired on July 30, 2026. [GitHub retirement announcement](https://github.blog/changelog/2026-07-30-github-models-is-now-retired)
