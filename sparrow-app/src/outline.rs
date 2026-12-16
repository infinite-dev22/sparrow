//! Reactive state for the Dart outline panel.
//!
//! Tree nodes are `RwSignal`s so individual chevrons can toggle without
//! rebuilding the whole tree. Re-analysis is debounced (300 ms) so typing
//! doesn't spam `documentSymbol`; the tree reflects the file within ~300 ms
//! of the last keystroke.

use std::{
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

use floem::{
    action::{TimerToken, exec_after},
    reactive::{
        ReadSignal, RwSignal, Scope, SignalGet, SignalUpdate, SignalWith, batch,
    },
};
use lsp_types::{DocumentSymbol, Position, SymbolKind};
use sparrow_rpc::buffer::BufferId;

use crate::{
    config::SparrowConfig,
    dart::DartLspService,
    doc::{Doc, DocContent},
    editor::EditorData,
    window_tab::CommonData,
};

const DEBOUNCE: Duration = Duration::from_millis(300);
type OutlineUpdate = (OutlineSource, Vec<DocumentSymbol>);
type OutlineSender = Arc<Mutex<std::sync::mpsc::Sender<OutlineUpdate>>>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct OutlineSource {
    buffer: BufferId,
    revision: u64,
}

impl OutlineSource {
    pub(crate) fn new(doc: &Doc) -> Self {
        Self {
            buffer: doc.buffer_id,
            revision: doc.rev(),
        }
    }
}

pub(crate) fn dart_outline_path(doc: &Doc) -> Option<PathBuf> {
    if !doc.loaded() {
        return None;
    }
    doc.content.with_untracked(|content| match content {
        DocContent::File { path, .. } if crate::dart::is_dart_path(path) => {
            Some(path.clone())
        }
        _ => None,
    })
}

fn callable_position(symbol: &DocumentSymbol) -> Option<Position> {
    let position = symbol.selection_range.start;
    (matches!(
        symbol.kind,
        SymbolKind::FUNCTION
            | SymbolKind::METHOD
            | SymbolKind::CONSTRUCTOR
            | SymbolKind::PROPERTY
            | SymbolKind::OPERATOR
    ) && symbol.range.start <= position
        && position <= symbol.range.end)
        .then_some(position)
}

fn method_positions(symbols: &[DocumentSymbol]) -> Vec<Position> {
    let mut positions = Vec::new();
    let mut pending = symbols.iter().collect::<Vec<_>>();
    while let Some(symbol) = pending.pop() {
        positions.extend(callable_position(symbol));
        pending.extend(symbol.children.as_deref().unwrap_or_default());
    }
    positions.sort_unstable();
    positions.dedup();
    positions
}

fn method_separator_lines(symbols: &[DocumentSymbol]) -> Vec<usize> {
    fn collect(symbols: &[DocumentSymbol], lines: &mut Vec<usize>) {
        let mut siblings = symbols.iter().collect::<Vec<_>>();
        siblings.sort_by_key(|symbol| symbol.range.start);
        let mut has_callable = siblings
            .first()
            .is_some_and(|symbol| callable_position(symbol).is_some());
        for pair in siblings.windows(2) {
            if callable_position(pair[1]).is_some() {
                let previous_end = pair[0].range.end.line;
                if has_callable && previous_end < pair[1].range.start.line {
                    // Dart symbol ranges omit documentation and annotations.
                    // Draw after the preceding sibling to keep that metadata together.
                    lines.push(previous_end as usize + 1);
                }
                has_callable = true;
            }
        }
        for symbol in symbols {
            if matches!(
                symbol.kind,
                SymbolKind::CLASS
                    | SymbolKind::ENUM
                    | SymbolKind::STRUCT
                    | SymbolKind::INTERFACE
                    | SymbolKind::NAMESPACE
            ) && let Some(children) = &symbol.children
            {
                collect(children, lines);
            }
        }
    }

    let mut lines = Vec::new();
    collect(symbols, &mut lines);
    lines.sort_unstable();
    lines.dedup();
    lines
}

pub(crate) fn adjacent_method(
    methods: &[Position],
    caret: Position,
    direction: sparrow_core::syntax::MoveDirection,
) -> Option<Position> {
    use sparrow_core::syntax::MoveDirection;
    match direction {
        MoveDirection::Earlier => {
            let boundary = methods.partition_point(|position| *position < caret);
            boundary.checked_sub(1).map(|index| methods[index])
        }
        MoveDirection::Later => {
            let boundary = methods.partition_point(|position| *position <= caret);
            methods.get(boundary).copied()
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DeclarationContext {
    pub name: String,
    pub position: Position,
}

fn enclosing_declarations(
    symbols: &[DocumentSymbol],
    caret: Position,
) -> Vec<DeclarationContext> {
    let Some(symbol) = symbols
        .iter()
        .find(|symbol| symbol.range.start <= caret && caret < symbol.range.end)
    else {
        return Vec::new();
    };
    let mut chain = enclosing_declarations(
        symbol.children.as_deref().unwrap_or_default(),
        caret,
    );
    if matches!(
        symbol.kind,
        SymbolKind::CLASS
            | SymbolKind::ENUM
            | SymbolKind::STRUCT
            | SymbolKind::INTERFACE
            | SymbolKind::NAMESPACE
            | SymbolKind::METHOD
            | SymbolKind::FUNCTION
            | SymbolKind::CONSTRUCTOR
            | SymbolKind::PROPERTY
            | SymbolKind::OPERATOR
    ) && symbol.range.start <= symbol.selection_range.start
        && symbol.selection_range.start < symbol.range.end
    {
        chain.push(DeclarationContext {
            name: symbol.name.clone(),
            position: symbol.selection_range.start,
        });
    }
    chain
}

/// One node in the outline tree.
#[derive(Clone)]
pub struct OutlineNodeData {
    pub symbol: DocumentSymbol,
    pub open: RwSignal<bool>,
    pub children: Vec<RwSignal<OutlineNodeData>>,
}

impl OutlineNodeData {
    fn from_symbol(cx: Scope, symbol: DocumentSymbol) -> RwSignal<OutlineNodeData> {
        let children: Vec<RwSignal<OutlineNodeData>> = symbol
            .children
            .clone()
            .unwrap_or_default()
            .into_iter()
            .map(|c| Self::from_symbol(cx, c))
            .collect();
        cx.create_rw_signal(OutlineNodeData {
            symbol,
            open: cx.create_rw_signal(true),
            children,
        })
    }
}

/// Build the tree from a flat list of top-level `DocumentSymbol`s.
pub fn build_outline(
    cx: Scope,
    symbols: Vec<DocumentSymbol>,
) -> Vec<RwSignal<OutlineNodeData>> {
    symbols
        .into_iter()
        .map(|s| OutlineNodeData::from_symbol(cx, s))
        .collect()
}

/// Flatten `nodes` (respecting expansion) into `(depth, node)` pairs for
/// `virtual_stack`. Tracking `.get()` on the node and its `open` signal
/// makes the caller re-run when either changes.
pub fn flatten(
    nodes: &[RwSignal<OutlineNodeData>],
    depth: usize,
    out: &mut Vec<(usize, RwSignal<OutlineNodeData>)>,
) {
    for node in nodes {
        out.push((depth, *node));
        let n = node.get();
        if n.open.get() {
            flatten(&n.children, depth + 1, out);
        }
    }
}

#[derive(Clone)]
pub struct OutlineData {
    pub roots: RwSignal<Vec<RwSignal<OutlineNodeData>>>,
    pub source_path: RwSignal<Option<PathBuf>>,
    methods: RwSignal<Option<(OutlineSource, Rc<[Position]>)>>,
    pub(crate) updates: ReadSignal<Option<OutlineUpdate>>,
    sender: OutlineSender,
    pub common: Rc<CommonData>,
    cx: Scope,
}

impl OutlineData {
    pub fn new(cx: Scope, common: Rc<CommonData>) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let updates = floem::ext_event::create_signal_from_channel(rx);
        Self {
            roots: cx.create_rw_signal(Vec::new()),
            source_path: cx.create_rw_signal(None),
            methods: cx.create_rw_signal(None),
            updates,
            sender: Arc::new(Mutex::new(tx)),
            common,
            cx,
        }
    }

    /// Request a fresh outline. Called from the debounce timer on the UI
    /// thread.
    pub fn analyze(&self, editor: &EditorData, lsp: &DartLspService) {
        let doc = editor.doc();
        let Some(path) = dart_outline_path(&doc) else {
            self.clear();
            return;
        };
        if !lsp.is_available() {
            self.clear();
            return;
        }
        if self
            .methods(&doc)
            .is_some_and(|methods| !methods.is_empty())
        {
            return;
        }
        let sender = self.sender.clone();
        let source = OutlineSource::new(&doc);
        lsp.document_symbols(&path, move |symbols| {
            if let Ok(tx) = sender.lock() {
                let _ = tx.send((source, symbols));
            }
        });
    }

    pub(crate) fn apply_update(
        &self,
        doc: &Doc,
        source: OutlineSource,
        symbols: Vec<DocumentSymbol>,
    ) {
        if OutlineSource::new(doc) != source {
            return;
        }
        let Some(path) = dart_outline_path(doc) else {
            return;
        };
        let positions = method_positions(&symbols);
        let separators = method_separator_lines(&symbols);
        let roots = build_outline(self.cx, symbols);
        batch(|| {
            self.source_path.set(Some(path));
            self.methods.set(Some((source, positions.into())));
            doc.method_separators
                .set(Some((source.revision, separators)));
            self.roots.set(roots);
        });
    }

    pub(crate) fn methods(&self, doc: &Doc) -> Option<Rc<[Position]>> {
        let source = OutlineSource::new(doc);
        self.methods.with_untracked(|cached| {
            let (cached_source, methods) = cached.as_ref()?;
            (*cached_source == source).then(|| methods.clone())
        })
    }

    pub(crate) fn context(
        &self,
        doc: &Doc,
        caret: Position,
    ) -> Option<Vec<DeclarationContext>> {
        self.methods(doc)?;
        self.roots.with_untracked(|roots| {
            if roots.is_empty() {
                return None;
            }
            let chain = roots
                .iter()
                .find_map(|root| {
                    root.with_untracked(|node| {
                        let chain = enclosing_declarations(
                            std::slice::from_ref(&node.symbol),
                            caret,
                        );
                        (!chain.is_empty()).then_some(chain)
                    })
                })
                .unwrap_or_default();
            Some(chain)
        })
    }

    pub fn clear(&self) {
        if self.methods.with_untracked(Option::is_some) {
            batch(|| {
                self.roots.set(Vec::new());
                self.source_path.set(None);
                self.methods.set(None);
            });
        }
    }

    pub fn config(&self) -> ReadSignal<Arc<SparrowConfig>> {
        self.common.config
    }

    /// Runs on the UI thread after `DEBOUNCE` of no edits. Re-reads the
    /// active editor at fire time so file switches are handled correctly.
    pub(crate) fn schedule_refresh(
        &self,
        timer: RwSignal<Option<TimerToken>>,
        main_split: crate::main_split::MainSplitData,
        lsp: DartLspService,
    ) {
        if timer.with_untracked(|t| t.is_some()) {
            return;
        }
        let outline = self.clone();
        let token = exec_after(DEBOUNCE, move |_| {
            timer.set(None);
            let Some(editor) =
                main_split.active_editor.try_get_untracked().flatten()
            else {
                return;
            };
            outline.analyze(&editor, &lsp);
        });
        timer.set(Some(token));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjacent_methods_are_strictly_before_or_after_the_caret() {
        use sparrow_core::syntax::MoveDirection::{Earlier, Later};

        let first = Position::new(3, 8);
        let second = Position::new(3, 25);
        let last = Position::new(10, 4);
        let methods = [first, second, last];
        assert_eq!(adjacent_method(&methods, first, Earlier), None);
        assert_eq!(adjacent_method(&methods, first, Later), Some(second));
        assert_eq!(adjacent_method(&methods, second, Earlier), Some(first));
        assert_eq!(
            adjacent_method(&methods, Position::new(4, 0), Earlier),
            Some(second)
        );
        assert_eq!(adjacent_method(&methods, second, Later), Some(last));
        assert_eq!(adjacent_method(&methods, last, Later), None);
        assert_eq!(adjacent_method(&[], first, Later), None);
    }

    #[test]
    fn context_prefers_inner_declarations_and_excludes_the_end_boundary() {
        use lsp_types::Range;
        let symbol = |name, kind, start, end, children| {
            let range = Range::new(Position::new(start, 0), Position::new(end, 0));
            serde_json::from_value::<DocumentSymbol>(serde_json::json!({
                "name": name,
                "kind": kind,
                "range": range,
                "selectionRange": Range::new(range.start, range.start),
                "children": children,
            }))
            .unwrap()
        };
        let method = symbol("build", SymbolKind::METHOD, 3, 8, Vec::new());
        let class = symbol("Screen", SymbolKind::CLASS, 1, 10, vec![method]);
        let names = |line| {
            enclosing_declarations(
                std::slice::from_ref(&class),
                Position::new(line, 0),
            )
            .into_iter()
            .map(|declaration| declaration.name)
            .collect::<Vec<_>>()
        };
        assert_eq!(names(4), ["build", "Screen"]);
        assert_eq!(names(8), ["Screen"]);
        assert!(names(10).is_empty());
    }

    #[test]
    #[ignore = "requires an installed Dart SDK"]
    fn methods_follow_real_dart_document_symbols_in_source_order() {
        use std::{fs, sync::mpsc};

        let workspace = tempfile::tempdir().unwrap();
        let path = workspace.path().join("main.dart");
        let source = concat!(
            "int first() => 0;\n",
            "class Counter {\n",
            "  Counter();\n",
            "  int count = 0;\n",
            "  int get value => count;\n",
            "  set value(int value) { count = value; }\n",
            "  void update() { print('🙂'); void nested() {} nested(); }\n",
            "}\n",
            "extension type SmallInt(int value) { int read() => value; }\n",
            "/// A second top-level function.\n",
            "@deprecated\n",
            "void later() {}\n",
        );
        fs::write(&path, source).unwrap();
        fs::write(
            workspace.path().join("pubspec.yaml"),
            "name: method_navigation_test\nenvironment:\n  sdk: '>=3.3.0 <4.0.0'\n",
        )
        .unwrap();
        let (service, _notifications) =
            DartLspService::spawn_for_templates(workspace.path().into());
        service.sync_document(path.clone(), Some((source.into(), 1)));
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
        service.document_symbols(&path, move |symbols| {
            let _ = send.send(symbols);
        });
        let symbols = result.recv_timeout(Duration::from_secs(20)).unwrap();
        service.shutdown_template_session();

        let lines: Vec<_> = source.lines().collect();
        let at = |line: usize, name: &str| {
            let text = lines[line];
            let column = text[..text.find(name).unwrap()].encode_utf16().count();
            Position::new(line as u32, column as u32)
        };
        assert_eq!(
            method_positions(&symbols),
            [
                at(0, "first"),
                at(2, "Counter"),
                at(4, "value"),
                at(5, "value"),
                at(6, "update"),
                at(6, "nested"),
                at(8, "read"),
                at(11, "later"),
            ]
        );
        assert_eq!(method_separator_lines(&symbols), [4, 5, 6, 9]);
        let context = enclosing_declarations(&symbols, at(6, "print"));
        assert_eq!(
            context,
            [
                DeclarationContext {
                    name: "update".into(),
                    position: at(6, "update")
                },
                DeclarationContext {
                    name: "Counter".into(),
                    position: at(1, "Counter")
                },
            ]
        );
    }
}
