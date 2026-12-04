# AI commit messages

Select files in Source Control and click **AI ✦**. Choose a provider in **Settings → Version Control → AI Commit Messages**.

| Provider | Setup |
| --- | --- |
| Local Ollama | Use an installed model on this machine. The endpoint must be HTTP loopback. |
| Google Gemini | Apply the provider, then use **Paste and save API key** with a Gemini API key from Google AI Studio. Use **Refresh models** in Commit and pick a model. [Gemini OpenAI compatibility](https://ai.google.dev/gemini-api/docs/openai) |
| Custom HTTPS provider | Apply an OpenAI-compatible HTTPS base URL, including its version path. Paste your provider's API key. **Refresh models** uses `GET /models` when the service supports it. |

Sparrow stores API keys in the OS credential store under the normalized HTTPS endpoint. **Paste and save API key** reads the clipboard when clicked. **Remove saved key** removes the local credential.

Existing configurations that used a retired preset will prompt for a supported provider. If you previously selected Gemini, save a Google API key and choose a direct Gemini model ID. Credentials are scoped to the endpoint.

## Review before sending

1. Select the files to include in Source Control and click **AI ✦**. Sparrow builds a diff from the checked paths, excludes configured sensitive and generated files, redacts common secret formats, and applies the character cap. **Match recent** includes up to five redacted local commit subjects as style examples.
2. Review the prompt. Ollama receives it on this machine after you click **Generate on local Ollama**. For a cloud provider, check the endpoint and model, approve sending the reviewed prompt off this machine, and click **Send reviewed prompt**. Approval is cleared after submission and when settings, selection, or prompt change. Provider charges and retention policies apply.
3. Edit the suggestion if necessary. **Replace message** and **Append message** change only the commit-message editor.
4. Use **Commit** or **Commit and Push** when the selection and message are ready.

HTTP redirects are disabled for completion requests and model discovery. Sparrow filters common secrets and removes a matching configured API key from the serialized prompt and displayed result. Review the checked files and prompt before sending because automated redaction can miss credentials in unusual formats. **Cancel generation** and closing the preview cancel the active request.

**Test connection** in cloud settings sends a trivial prompt using the configured model. It includes no project data and can use provider credits. Repository-level opt-out lives in the local Git config and is checked again before generation. The global enable flag and per-repository preference apply to every provider.

## Verification

Automated tests cover endpoint selection, legacy preset handling, consent, local HTTP requests, redaction, model-list parsing, and provider error mapping. Live cloud inference requires a provider account and key.
