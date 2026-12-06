# AI commit messages

Select files in Commit and press `Ctrl+\` or click the **Suggest commit message** lightbulb next to **Amend last commit**. Configure the provider, discover models, and manage repository opt-out in **Settings → Tools → AI → AI Commit Messages**.

| Provider | Setup |
| --- | --- |
| Local Ollama | Use an installed model on this machine. The endpoint must be HTTP loopback. |
| Google Gemini | Apply the provider, then use **Paste and save API key** with a Gemini API key from Google AI Studio. In AI settings, click **Refresh models**, choose a model, and apply it. [Gemini OpenAI compatibility](https://ai.google.dev/gemini-api/docs/openai) |
| Custom HTTPS provider | Apply an OpenAI-compatible HTTPS base URL, including its version path. Paste your provider's API key. **Refresh models** uses `GET /models` when the service supports it. |

Sparrow stores API keys in the OS credential store under the normalized HTTPS endpoint. **Paste and save API key** reads the clipboard when clicked. **Remove saved key** removes the local credential.

Existing configurations that used a retired preset will prompt for a supported provider. If you previously selected Gemini, save a Google API key and choose a direct Gemini model ID. Credentials are scoped to the endpoint.

## Generate a suggestion

1. Save and check the files to include, then click **Suggest commit message**. Sparrow builds a diff from the checked paths, excludes configured sensitive and generated files, redacts common secret formats, and applies the character cap. **Match recent** includes up to five redacted local commit subjects as style examples.
2. Ollama generates the suggestion on this machine. For a cloud provider, review the redacted diff, check the endpoint and model, turn on **Approve sending the diff**, and click **Send reviewed prompt**. Changes to the checked files require a new review and approval. Provider charges and retention policies apply.
3. Sparrow fills an empty commit message. If you already have a draft, choose **Replace message** or **Append message**. You can edit the result in the commit-message editor.
4. Use **Commit** or **Commit and Push** when the selection and message are ready.

HTTP redirects are disabled for completion requests and model discovery. Sparrow filters common secrets and removes a matching configured API key from the serialized prompt and displayed result. Review the checked files and prompt before sending because automated redaction can miss credentials in unusual formats. **Cancel generation** and closing the preview cancel the active request.

**Test connection** in cloud settings sends a trivial prompt using the configured model. It includes no project data and can use provider credits. Repository-level opt-out lives in the local Git config and is checked again before generation. The global enable flag and per-repository preference apply to every provider.

## Review selected changes

Click **Review Selected Changes with AI** beside the suggestion lightbulb. Sparrow sends only the redacted diff from the checked files. Cloud reviews show the destination and prompt and require fresh approval and an explicit send. Ollama reviews run against your local endpoint. The review appears below the commit message and leaves the draft, files, and Git history alone.

## Verification

Automated tests cover endpoint selection, legacy preset handling, consent, local HTTP requests, redaction, model-list parsing, and provider error mapping. Live cloud inference requires a provider account and key.
