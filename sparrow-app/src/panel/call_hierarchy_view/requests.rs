use floem::{
    ext_event::create_ext_action,
    reactive::{Scope, batch},
};
use lsp_types::{CallHierarchyIncomingCall, MessageType, ShowMessageParams};
use sparrow_core::rope_text_pos::RopeTextPosition;
use sparrow_rpc::{RpcError, proxy::ProxyResponse};

use super::*;
use crate::{editor::EditorData, panel::kind::PanelKind};

impl CallHierarchyItemData {
    fn node(
        scope: Scope,
        item: Rc<CallHierarchyItem>,
        site: Option<Range>,
        dart: bool,
    ) -> RwSignal<Self> {
        scope.create_rw_signal(Self {
            view_id: ViewId::new(),
            from_range: site.unwrap_or(item.selection_range),
            item,
            dart,
            state: CallerState::Unloaded,
            open: scope.create_rw_signal(site.is_none()),
            children: scope.create_rw_signal(Vec::new()),
        })
    }
}

impl WindowTabData {
    fn hierarchy_message(&self, message: String) {
        crate::panel::workflow_tools::announce(
            self.notifications,
            self.messages,
            "Call Hierarchy",
            &ShowMessageParams {
                typ: MessageType::INFO,
                message,
            },
        );
    }

    pub(crate) fn show_call_hierarchy(&self, editor: &EditorData) {
        let doc = editor.doc();
        let path = doc
            .content
            .with_untracked(|content| content.path().cloned());
        let Some(path) = path.filter(|_| doc.loaded()) else {
            return;
        };
        let offset = editor.cursor().with_untracked(|cursor| cursor.offset());
        let position = doc
            .buffer
            .with_untracked(|buffer| buffer.offset_to_position(offset));
        let dart =
            crate::dart::is_dart_path(&path) && self.common.dart_lsp.is_available();
        let hierarchy = &self.call_hierarchy_data;
        hierarchy.request.update(|id| *id += 1);
        let request = hierarchy.request.get_untracked();
        let revision = doc.rev();
        let window = self.clone();
        let send = create_ext_action(
            self.scope,
            move |result: Result<Vec<CallHierarchyItem>, String>| {
                let hierarchy = &window.call_hierarchy_data;
                if hierarchy.request.try_get_untracked() != Some(request)
                    || doc.rev() != revision
                {
                    return;
                }
                let items = match result {
                    Ok(items) => items,
                    Err(error) => return window.hierarchy_message(error),
                };
                let Some(item) = items
                    .into_iter()
                    .find(|item| item.uri.to_file_path().is_ok())
                else {
                    window.hierarchy_message(
                        "Place the caret on a function, method, or constructor."
                            .into(),
                    );
                    return;
                };
                let root = CallHierarchyItemData::node(
                    window.scope,
                    Rc::new(item),
                    None,
                    dart,
                );
                hierarchy.root.set(Some(root));
                hierarchy.scroll_to_line.set(Some(0.0));
                window.show_panel(PanelKind::CallHierarchy);
                window.call_hierarchy_incoming(root.get_untracked().view_id);
            },
        );
        if dart {
            self.common
                .dart_lsp
                .prepare_call_hierarchy(&path, position, send);
        } else {
            self.common.proxy.show_call_hierarchy(
                path,
                position,
                move |response: Result<_, RpcError>| {
                    send(match response {
                        Ok(ProxyResponse::ShowCallHierarchyResponse { items }) => {
                            Ok(items.unwrap_or_default())
                        }
                        Err(error) => Err(error.message),
                        _ => Err("Unexpected call hierarchy response.".into()),
                    });
                },
            );
        }
    }

    pub(crate) fn call_hierarchy_incoming(&self, item_id: ViewId) {
        let current = self.call_hierarchy_data.root;
        let Some(root) = current.get_untracked() else {
            return;
        };
        let Some(node) = CallHierarchyItemData::find_by_id(root, item_id) else {
            return;
        };
        let row = node.get_untracked();
        if row.state != CallerState::Unloaded {
            return;
        }
        let Ok(path) = row.item.uri.to_file_path() else {
            return;
        };
        node.update(|row| row.state = CallerState::Loading);
        let window = self.clone();
        let dart = row.dart;
        let send = create_ext_action(
            self.scope,
            move |result: Result<Vec<CallHierarchyIncomingCall>, String>| {
                if current.try_get_untracked().flatten() != Some(root) {
                    return;
                }
                let calls = match result {
                    Ok(calls) => calls,
                    Err(message) => {
                        node.update(|row| row.state = CallerState::Unloaded);
                        window.hierarchy_message(message);
                        return;
                    }
                };
                let children = caller_rows(window.scope, calls, dart);
                batch(|| {
                    row.children.set(children);
                    node.update(|row| row.state = CallerState::Ready);
                });
            },
        );
        if dart {
            self.common
                .dart_lsp
                .call_hierarchy_incoming(&row.item, send);
        } else {
            self.common.proxy.call_hierarchy_incoming(
                path,
                (*row.item).clone(),
                move |response: Result<_, RpcError>| {
                    send(match response {
                        Ok(ProxyResponse::CallHierarchyIncomingResponse {
                            items,
                        }) => Ok(items.unwrap_or_default()),
                        Err(error) => Err(error.message),
                        _ => Err("Unexpected incoming calls response.".into()),
                    });
                },
            );
        }
    }
}

fn caller_rows(
    scope: Scope,
    calls: Vec<CallHierarchyIncomingCall>,
    dart: bool,
) -> Vec<RwSignal<CallHierarchyItemData>> {
    let mut children = Vec::new();
    for call in calls {
        if call.from.uri.to_file_path().is_err() {
            continue;
        }
        let caller = Rc::new(call.from);
        for site in call.from_ranges {
            children.push(CallHierarchyItemData::node(
                scope,
                caller.clone(),
                Some(site),
                dart,
            ));
        }
    }
    children
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::Position;

    #[test]
    fn tree_keeps_declaration_and_repeated_calls_distinct() {
        let scope = Scope::new();
        let symbol = |name: &str| CallHierarchyItem {
            name: name.into(),
            detail: None,
            kind: lsp_types::SymbolKind::FUNCTION,
            tags: None,
            uri: url::Url::from_file_path(
                std::env::temp_dir().join(format!("{name}.dart")),
            )
            .unwrap(),
            range: Range::default(),
            selection_range: Range::new(Position::new(0, 5), Position::new(0, 11)),
            data: None,
        };
        let root = CallHierarchyItemData::node(
            scope,
            Rc::new(symbol("target")),
            None,
            true,
        );
        let sites = [16, 26]
            .map(|col| Range::new(Position::new(1, col), Position::new(1, col + 6)));
        let calls = vec![CallHierarchyIncomingCall {
            from: symbol("caller"),
            from_ranges: sites.to_vec(),
        }];
        root.get_untracked()
            .children
            .set(caller_rows(scope, calls, true));
        let mut tree = VirtualList::new(Some(root));
        assert_eq!(tree.total_len(), 3);
        let rows: Vec<_> = tree
            .slice(0..3)
            .map(|(_, _, node)| node.get_untracked())
            .collect();
        assert_eq!(rows[0].from_range.start, Position::new(0, 5));
        assert_eq!(rows[1].from_range, sites[0]);
        assert_eq!(rows[2].from_range, sites[1]);
        assert_ne!(rows[1].view_id, rows[2].view_id);
        rows[0].open.set(false);
        assert_eq!(tree.total_len(), 1);
        scope.dispose();
    }
}
