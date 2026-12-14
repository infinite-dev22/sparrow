//! Signature help state — "which overload, which parameter" for the
//! current function call.

use floem::{peniko::kurbo::Rect, reactive::Scope, views::editor::id::EditorId};
use lsp_types::{SignatureHelp, SignatureInformation};
use sparrow_rpc::buffer::BufferId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureStatus {
    Inactive,
    Active,
}

#[derive(Clone)]
pub struct SignatureHelpData {
    pub status: SignatureStatus,
    /// Discards stale responses.
    pub request_id: usize,
    pub signatures: Vec<SignatureInformation>,
    pub active_signature: Option<u32>,
    pub active_parameter: Option<u32>,
    /// Measured after render, used for positioning.
    pub layout_rect: Rect,
    pub editor_id: Option<EditorId>,
    pub buffer_id: Option<BufferId>,
}

impl SignatureHelpData {
    pub fn new(_cx: Scope) -> Self {
        Self {
            status: SignatureStatus::Inactive,
            request_id: 0,
            signatures: Vec::new(),
            active_signature: None,
            active_parameter: None,
            layout_rect: Rect::ZERO,
            editor_id: None,
            buffer_id: None,
        }
    }

    pub fn receive(&mut self, request_id: usize, help: Option<SignatureHelp>) {
        if self.request_id != request_id {
            return; // stale
        }
        match help {
            Some(help) if !help.signatures.is_empty() => {
                self.signatures = help.signatures;
                self.active_signature = help.active_signature;
                self.active_parameter = help.active_parameter;
                self.status = SignatureStatus::Active;
            }
            _ => {
                self.cancel();
            }
        }
    }

    pub fn cancel(&mut self) {
        self.request_id = self.request_id.wrapping_add(1);
        self.status = SignatureStatus::Inactive;
        self.signatures.clear();
        self.active_signature = None;
        self.active_parameter = None;
    }

    pub fn is_active(&self) -> bool {
        self.status == SignatureStatus::Active && !self.signatures.is_empty()
    }

    pub fn current_signature(&self) -> Option<&SignatureInformation> {
        let idx = self.active_signature.unwrap_or(0) as usize;
        self.signatures.get(idx).or_else(|| self.signatures.first())
    }

    pub fn current_parameter(&self) -> Option<u32> {
        self.current_signature()
            .and_then(|signature| signature.active_parameter)
            .or(self.active_parameter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_signature_parameter_overrides_the_response_default() {
        let mut data = SignatureHelpData::new(Scope::new());
        data.receive(
            0,
            Some(
                serde_json::from_value(serde_json::json!({
                    "signatures": [
                        { "label": "one(int x)" },
                        { "label": "two(int x, bool y)", "activeParameter": 1 }
                    ],
                    "activeSignature": 1,
                    "activeParameter": 0
                }))
                .unwrap(),
            ),
        );
        assert_eq!(data.current_parameter(), Some(1));
        data.active_signature = Some(0);
        assert_eq!(data.current_parameter(), Some(0));
    }

    #[test]
    #[ignore = "requires an installed Dart SDK"]
    fn invoked_signature_help_uses_the_current_named_argument_in_unsaved_code() {
        use lsp_types::{Position, SignatureHelpContext, SignatureHelpTriggerKind};
        use std::{fs, sync::mpsc, time::Duration};

        let workspace = tempfile::tempdir().unwrap();
        let path = workspace.path().join("main.dart");
        let declaration =
            "void render({required String label, required bool selected}) {}\n";
        let call = "  render(label: '🙂', selected: true);";
        let unsaved = format!("{declaration}void main() {{\n{call}\n}}\n");
        fs::write(&path, declaration).unwrap();
        fs::write(
            workspace.path().join("pubspec.yaml"),
            "name: parameter_info_test\nenvironment:\n  sdk: '>=3.0.0 <4.0.0'\n",
        )
        .unwrap();
        let (service, _notifications) =
            crate::dart::DartLspService::spawn_for_templates(
                workspace.path().into(),
            );
        service.sync_document_if_needed(&path, 1, || unsaved);
        let (send, ready) = mpsc::channel();
        service.request_async(
            "dart/workspace/analysis/complete",
            serde_json::Value::Null,
            move |response| {
                let _ = send.send(response);
            },
        );
        let response = ready.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(response.get("error").is_none(), "{response}");
        let (send, result) = mpsc::channel();
        let offset = call.find("true").unwrap() + 1;
        service.signature_help(
            &path,
            Position::new(2, call[..offset].encode_utf16().count() as u32),
            SignatureHelpContext {
                trigger_kind: SignatureHelpTriggerKind::INVOKED,
                trigger_character: None,
                is_retrigger: false,
                active_signature_help: None,
            },
            move |help| {
                let _ = send.send(help);
            },
        );
        let help = result
            .recv_timeout(Duration::from_secs(20))
            .unwrap()
            .unwrap();
        service.shutdown_template_session();
        let mut data = SignatureHelpData::new(Scope::new());
        data.receive(0, Some(help));
        assert!(
            data.current_signature()
                .unwrap()
                .label
                .contains("bool selected")
        );
        assert_eq!(data.current_parameter(), Some(1));
    }

    #[test]
    fn cancel_discards_a_response_from_a_pending_request() {
        let mut data = SignatureHelpData {
            status: SignatureStatus::Inactive,
            request_id: 1,
            signatures: Vec::new(),
            active_signature: None,
            active_parameter: None,
            layout_rect: Rect::ZERO,
            editor_id: None,
            buffer_id: None,
        };

        data.cancel();
        data.receive(
            1,
            Some(
                serde_json::from_value(serde_json::json!({
                    "signatures": [{ "label": "build(int value)" }]
                }))
                .expect("minimal signature help response should deserialize"),
            ),
        );

        assert!(!data.is_active());
    }
}
