use floem::{
    ext_event::create_ext_action,
    reactive::{Scope, batch},
};
use lsp_types::{
    CallHierarchyIncomingCall, CallHierarchyOutgoingCall, MessageType,
    ShowMessageParams,
};
use sparrow_core::rope_text_pos::RopeTextPosition;
use sparrow_rpc::{RpcError, proxy::ProxyResponse};

use super::*;
use crate::{editor::EditorData, panel::kind::PanelKind};

enum Calls {
    Incoming(Vec<CallHierarchyIncomingCall>),
    Outgoing(Vec<CallHierarchyOutgoingCall>),
}

enum Node {
    Root(Direction),
    Caller(Range),
    Callee(usize),
}

impl CallHierarchyItemData {
    fn node(
        scope: Scope,
        item: Rc<CallHierarchyItem>,
        node: Node,
        dart: bool,
    ) -> RwSignal<Self> {
        let (direction, jump_range, call_count) = match node {
            Node::Root(direction) => (direction, item.selection_range, 0),
            Node::Caller(site) => (Direction::Callers, site, 1),
            Node::Callee(count) => (Direction::Callees, item.selection_range, count),
        };
        scope.create_rw_signal(Self {
            view_id: ViewId::new(),
            direction,
            jump_range,
            call_count,
            item,
            dart,
            state: CallState::Unloaded,
            open: scope.create_rw_signal(matches!(node, Node::Root(_))),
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
                    Node::Root(Direction::Callers),
                    dart,
                );
                hierarchy.other_root.set(None);
                hierarchy.root.set(Some(root));
                hierarchy.scroll_to_line.set(Some(0.0));
                window.show_panel(PanelKind::CallHierarchy);
                window.expand_call_hierarchy(root.get_untracked().view_id);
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

    pub(super) fn switch_call_direction(&self) {
        let hierarchy = &self.call_hierarchy_data;
        let Some(current) = hierarchy.root.get_untracked() else {
            return;
        };
        let row = current.get_untracked();
        if !row.dart {
            return;
        }
        let next = hierarchy.other_root.get_untracked().unwrap_or_else(|| {
            CallHierarchyItemData::node(
                self.scope,
                row.item,
                Node::Root(Direction::Callees),
                true,
            )
        });
        batch(|| {
            hierarchy.other_root.set(Some(current));
            hierarchy.root.set(Some(next));
            hierarchy.scroll_to_line.set(Some(0.0));
        });
        self.expand_call_hierarchy(next.get_untracked().view_id);
    }

    pub(crate) fn expand_call_hierarchy(&self, item_id: ViewId) {
        let current = self.call_hierarchy_data.root;
        let Some(root) = current.get_untracked() else {
            return;
        };
        let Some(node) = CallHierarchyItemData::find_by_id(root, item_id) else {
            return;
        };
        let row = node.get_untracked();
        if row.state != CallState::Unloaded {
            return;
        }
        let Ok(path) = row.item.uri.to_file_path() else {
            return;
        };
        node.update(|row| row.state = CallState::Loading);
        let window = self.clone();
        let dart = row.dart;
        let send =
            create_ext_action(self.scope, move |result: Result<Calls, String>| {
                if current.try_get_untracked().flatten() != Some(root)
                    && window
                        .call_hierarchy_data
                        .other_root
                        .try_get_untracked()
                        .flatten()
                        != Some(root)
                {
                    return;
                }
                let calls = match result {
                    Ok(calls) => calls,
                    Err(message) => {
                        node.update(|row| row.state = CallState::Unloaded);
                        window.hierarchy_message(message);
                        return;
                    }
                };
                let children = match calls {
                    Calls::Incoming(calls) => caller_rows(window.scope, calls, dart),
                    Calls::Outgoing(calls) => callee_rows(window.scope, calls),
                };
                batch(|| {
                    row.children.set(children);
                    node.update(|row| row.state = CallState::Ready);
                });
            });
        if row.direction == Direction::Callees {
            self.common
                .dart_lsp
                .call_hierarchy_outgoing(&row.item, move |result| {
                    send(result.map(Calls::Outgoing))
                });
        } else if dart {
            self.common
                .dart_lsp
                .call_hierarchy_incoming(&row.item, move |result| {
                    send(result.map(Calls::Incoming))
                });
        } else {
            self.common.proxy.call_hierarchy_incoming(
                path,
                (*row.item).clone(),
                move |response: Result<_, RpcError>| {
                    send(match response {
                        Ok(ProxyResponse::CallHierarchyIncomingResponse {
                            items,
                        }) => Ok(Calls::Incoming(items.unwrap_or_default())),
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
                Node::Caller(site),
                dart,
            ));
        }
    }
    children
}

fn callee_rows(
    scope: Scope,
    calls: Vec<CallHierarchyOutgoingCall>,
) -> Vec<RwSignal<CallHierarchyItemData>> {
    calls
        .into_iter()
        .filter(|call| call.to.uri.to_file_path().is_ok())
        .map(|call| {
            // Outgoing ranges belong to the parent file. Navigate to the callee's declaration.
            CallHierarchyItemData::node(
                scope,
                Rc::new(call.to),
                Node::Callee(call.from_ranges.len()),
                true,
            )
        })
        .collect()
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
            Node::Root(Direction::Callers),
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
        assert_eq!(rows[0].jump_range.start, Position::new(0, 5));
        assert_eq!(rows[1].jump_range, sites[0]);
        assert_eq!(rows[2].jump_range, sites[1]);
        assert_ne!(rows[1].view_id, rows[2].view_id);
        let callees = callee_rows(
            scope,
            vec![CallHierarchyOutgoingCall {
                to: symbol("target"),
                from_ranges: sites.to_vec(),
            }],
        );
        assert_eq!(callees.len(), 1);
        let callee = callees[0].get_untracked();
        assert_eq!(callee.direction, Direction::Callees);
        assert_eq!(callee.call_count, 2);
        assert_eq!(callee.jump_range, rows[0].item.selection_range);
        assert_eq!(callee.item.uri, rows[0].item.uri);
        assert!(!callee.open.get_untracked());
        rows[0].open.set(false);
        assert_eq!(tree.total_len(), 1);
        scope.dispose();
    }
}
