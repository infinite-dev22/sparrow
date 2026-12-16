pub(crate) mod view;

use std::{borrow::Cow, path::PathBuf, str::FromStr, sync::Arc};

use floem::{
    peniko::kurbo::Rect,
    reactive::{ReadSignal, RwSignal, Scope, SignalGet, SignalUpdate, SignalWith},
    views::editor::{id::EditorId, text::Document},
};
use lsp_types::{
    CompletionItem, CompletionResponse, CompletionTextEdit, InsertTextFormat,
    Position,
};
use nucleo::Utf32Str;
use sparrow_core::{
    buffer::rope_text::RopeText, movement::Movement, rope_text_pos::RopeTextPosition,
};
use sparrow_rpc::{plugin::PluginId, proxy::ProxyRpcHandler};

use crate::{config::SparrowConfig, editor::EditorData, snippet::Snippet};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CompletionStatus {
    Inactive,
    Started,
    Done,
}

#[derive(Clone, PartialEq)]
pub struct ScoredCompletionItem {
    pub item: CompletionItem,
    pub plugin_id: PluginId,
    pub score: u32,
    pub label_score: u32,
    pub indices: Vec<usize>,
}

#[derive(Clone)]
struct DirectCompletionRequest {
    request_id: usize,
    revision: u64,
    editor_id: EditorId,
    path: PathBuf,
    offset: usize,
    is_incomplete: bool,
}

impl DirectCompletionRequest {
    fn should_retrigger(
        &self,
        current_request_id: usize,
        editor_id: EditorId,
        path: &PathBuf,
        offset: usize,
    ) -> bool {
        self.request_id == current_request_id
            && self.is_incomplete
            && self.editor_id == editor_id
            && self.path == *path
            && self.offset == offset
    }
}

pub(crate) fn direct_completion_trigger_kind(
    invoked: bool,
    has_trigger_character: bool,
    previous_response_incomplete: bool,
) -> u32 {
    if invoked {
        1
    } else if previous_response_incomplete {
        3
    } else if has_trigger_character {
        2
    } else {
        1
    }
}

#[derive(Clone)]
pub struct CompletionData {
    pub status: CompletionStatus,
    /// The current request id. This is used to discard old requests.
    pub request_id: usize,
    direct_request: Option<DirectCompletionRequest>,
    /// An input id that is used for keeping track of whether the input has changed.
    pub input_id: usize,
    // TODO: A `PathBuf` has the issue that the proxy may not have the same format.
    // TODO(minor): It might be nice to not require a path. LSPs cannot operate on scratch buffers
    // as of now, but they might be allowed in the future.
    pub path: PathBuf,
    /// The offset that the completion is/was started at. Used for positioning the completion elem
    pub offset: usize,
    /// The active completion index in the list of filtered items
    pub active: RwSignal<usize>,
    /// The current input that the user has typed which is being sent for consideration by the LSP
    pub input: String,
    /// `(Input, CompletionItems)`
    pub input_items: im::HashMap<String, im::Vector<ScoredCompletionItem>>,
    /// The filtered items that are being displayed to the user
    pub filtered_items: im::Vector<ScoredCompletionItem>,
    /// The size of the completion element.  
    /// This is used for positioning the element.  
    /// As well, it is needed for some movement commands like page up/down that need to know the
    /// height to compute how far to move.
    pub layout_rect: Rect,
    /// The editor id that was most recently used to trigger a completion.
    pub latest_editor_id: Option<EditorId>,
    /// Matcher for filtering the completion items
    matcher: RwSignal<nucleo::Matcher>,
    config: ReadSignal<Arc<SparrowConfig>>,
}

impl CompletionData {
    pub fn new(cx: Scope, config: ReadSignal<Arc<SparrowConfig>>) -> Self {
        let active = cx.create_rw_signal(0);
        Self {
            status: CompletionStatus::Inactive,
            request_id: 0,
            direct_request: None,
            input_id: 0,
            path: PathBuf::new(),
            offset: 0,
            active,
            input: "".to_string(),
            input_items: im::HashMap::new(),
            filtered_items: im::Vector::new(),
            layout_rect: Rect::ZERO,
            matcher: cx
                .create_rw_signal(nucleo::Matcher::new(nucleo::Config::DEFAULT)),
            latest_editor_id: None,
            config,
        }
    }

    /// Handle the response to a completion request.
    pub fn receive(
        &mut self,
        request_id: usize,
        input: &str,
        resp: &CompletionResponse,
        plugin_id: PluginId,
    ) {
        // If we've been canceled or the request id is old, ignore the response.
        if self.status == CompletionStatus::Inactive || self.request_id != request_id
        {
            return;
        }

        let items = match resp {
            CompletionResponse::Array(items) => items,
            // TODO: Possibly handle the 'is_incomplete' field on List.
            CompletionResponse::List(list) => &list.items,
        };
        let items: im::Vector<ScoredCompletionItem> = items
            .iter()
            .map(|i| ScoredCompletionItem {
                item: i.to_owned(),
                plugin_id,
                score: 0,
                label_score: 0,
                indices: Vec::new(),
            })
            .collect();
        self.input_items.insert(input.to_string(), items);
        self.filter_items();
    }

    pub(crate) fn begin_direct(
        &mut self,
        editor: EditorId,
        path: PathBuf,
        offset: usize,
        input: String,
        revision: u64,
    ) -> (usize, bool) {
        let retrigger_incomplete =
            self.direct_request.as_ref().is_some_and(|request| {
                request.should_retrigger(self.request_id, editor, &path, offset)
            });
        self.request_id = self.request_id.wrapping_add(1);
        self.direct_request = Some(DirectCompletionRequest {
            request_id: self.request_id,
            revision,
            editor_id: editor,
            path: path.clone(),
            offset,
            is_incomplete: false,
        });
        self.status = CompletionStatus::Started;
        self.path = path;
        self.offset = offset;
        self.input = input;
        self.filtered_items.clear();
        self.input_items.clear();
        self.active.set(0);
        self.latest_editor_id = Some(editor);
        (self.request_id, retrigger_incomplete)
    }

    pub(crate) fn matches_revision(&self, revision: u64) -> bool {
        self.direct_request.as_ref().is_none_or(|request| {
            request.request_id != self.request_id || request.revision == revision
        })
    }

    /// Feed a completion response that came from a source which has
    /// already ranked and filtered the items (e.g. a language server).
    ///
    /// Unlike [`Self::receive`], this doesn't go through the input cache or
    /// local fuzzy match. The server returned items for the position we asked
    /// about; we trust its order.
    ///
    /// Stale responses (from an older `request_id`) are dropped without
    /// touching the current state.
    pub fn receive_direct(
        &mut self,
        request_id: usize,
        items: Vec<CompletionItem>,
        plugin_id: PluginId,
    ) {
        self.receive_direct_with_incomplete(request_id, items, plugin_id, false);
    }

    pub(crate) fn receive_direct_with_incomplete(
        &mut self,
        request_id: usize,
        items: Vec<CompletionItem>,
        plugin_id: PluginId,
        is_incomplete: bool,
    ) {
        if self.status == CompletionStatus::Inactive || self.request_id != request_id
        {
            return;
        }

        if let Some(request) = self.direct_request.as_mut()
            && request.request_id == request_id
        {
            request.is_incomplete = is_incomplete;
        }

        if items.is_empty() {
            self.status = CompletionStatus::Inactive;
            self.active.set(0);
            self.filtered_items.clear();
            return;
        }

        // Preserve the server's sort order, but for equal `sortText`
        // (or equal labels), put Constructors and Functions/Methods
        // before Class items. Dart's server often sends two `Row`
        // entries: one Class kind (type reference → inserts `Row`) and
        // one Constructor kind (inserts `Row($0)`). Without this
        // tiebreak, Enter selects the class and the user gets bare
        // `Row`, not the constructor call.
        let mut items = items;
        items.sort_by(|a, b| {
            let a_sort = a.sort_text.as_deref().unwrap_or(&a.label);
            let b_sort = b.sort_text.as_deref().unwrap_or(&b.label);
            a_sort.cmp(b_sort).then_with(|| {
                Self::kind_priority(a.kind).cmp(&Self::kind_priority(b.kind))
            })
        });

        self.filtered_items = items
            .into_iter()
            .map(|item| ScoredCompletionItem {
                item,
                plugin_id,
                score: 0,
                label_score: 0,
                indices: Vec::new(),
            })
            .collect();
        self.active.set(0);
        self.status = CompletionStatus::Done;
    }

    /// Ranking within equal sort-keys. Lower = earlier.
    fn kind_priority(kind: Option<lsp_types::CompletionItemKind>) -> u8 {
        use lsp_types::CompletionItemKind as K;
        match kind {
            Some(K::CONSTRUCTOR) => 0,
            Some(K::FUNCTION) | Some(K::METHOD) => 1,
            Some(K::CLASS) | Some(K::STRUCT) => 2,
            Some(K::ENUM) | Some(K::ENUM_MEMBER) => 3,
            Some(K::VARIABLE) | Some(K::FIELD) | Some(K::PROPERTY) => 4,
            Some(K::SNIPPET) | Some(K::KEYWORD) => 5,
            _ => 6,
        }
    }

    /// Request for completion items wit the current request id.
    pub fn request(
        &mut self,
        editor_id: EditorId,
        proxy_rpc: &ProxyRpcHandler,
        path: PathBuf,
        input: String,
        position: Position,
    ) {
        self.latest_editor_id = Some(editor_id);
        self.input_items.insert(input.clone(), im::Vector::new());
        proxy_rpc.completion(self.request_id, path, input, position);
    }

    /// Close the completion, clearing all the data.
    pub fn cancel(&mut self) {
        if self.status == CompletionStatus::Inactive {
            self.direct_request = None;
            return;
        }
        self.status = CompletionStatus::Inactive;
        self.input_id = 0;
        self.latest_editor_id = None;
        self.direct_request = None;
        self.active.set(0);
        self.input.clear();
        self.input_items.clear();
        self.filtered_items.clear();
    }

    pub fn update_input(&mut self, input: String) {
        if self.status == CompletionStatus::Inactive {
            return;
        }
        self.input = input;
        // TODO: If the user types a letter that continues the current active item, we should
        // try keeping that item active. Possibly give this a setting.
        // ex: `p` has `print!` and `println!` has options. If you select the second, then type
        // `r` then it should stay on `println!` even as the overall filtering of the list changes.
        self.active.set(0);
        self.filter_items();
    }

    fn all_items(&self) -> im::Vector<ScoredCompletionItem> {
        self.input_items
            .get(&self.input)
            .cloned()
            .filter(|items| !items.is_empty())
            .unwrap_or_else(move || {
                self.input_items.get("").cloned().unwrap_or_default()
            })
    }

    pub fn filter_items(&mut self) {
        self.input_id += 1;
        if self.input.is_empty() {
            self.filtered_items = self.all_items();
            return;
        }

        // Filter the items by the fuzzy matching with the input text.
        let mut items: im::Vector<ScoredCompletionItem> = self
            .matcher
            .try_update(|matcher| {
                let pattern = nucleo::pattern::Pattern::parse(
                    &self.input,
                    nucleo::pattern::CaseMatching::Ignore,
                    nucleo::pattern::Normalization::Smart,
                );
                self.all_items()
                    .iter()
                    .filter_map(|i| {
                        let filter_text =
                            i.item.filter_text.as_ref().unwrap_or(&i.item.label);
                        let shift = i
                            .item
                            .label
                            .match_indices(filter_text)
                            .next()
                            .map(|(shift, _)| shift)
                            .unwrap_or(0);
                        let mut indices = Vec::new();
                        let mut filter_text_buf = Vec::new();
                        let filter_text =
                            Utf32Str::new(filter_text, &mut filter_text_buf);
                        if let Some(score) =
                            pattern.indices(filter_text, matcher, &mut indices)
                        {
                            if shift > 0 {
                                for idx in indices.iter_mut() {
                                    *idx += shift as u32;
                                }
                            }
                            let mut item = i.clone();
                            item.score = score;
                            item.label_score = score;
                            item.indices =
                                indices.into_iter().map(|i| i as usize).collect();

                            let mut label_buf = Vec::new();
                            let label_text =
                                Utf32Str::new(&i.item.label, &mut label_buf);
                            if let Some(score) = pattern.score(label_text, matcher) {
                                item.label_score = score;
                            }
                            Some(item)
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .unwrap();
        // Sort all the items by their score, then their label score, then their length.
        items.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| b.label_score.cmp(&a.label_score))
                .then_with(|| a.item.label.len().cmp(&b.item.label.len()))
        });
        self.filtered_items = items;
    }

    /// Move down in the list of items.
    pub fn next(&mut self) {
        let active = self.active.get_untracked();
        let new =
            Movement::Down.update_index(active, self.filtered_items.len(), 1, true);
        self.active.set(new);
    }

    /// Move up in the list of items.
    pub fn previous(&mut self) {
        let active = self.active.get_untracked();
        let new =
            Movement::Up.update_index(active, self.filtered_items.len(), 1, true);
        self.active.set(new);
    }

    /// The amount of items that can be displayed in the current layout.
    fn display_count(&self) -> usize {
        let config = self.config.get_untracked();
        ((self.layout_rect.size().height / config.editor.line_height() as f64)
            .floor() as usize)
            .saturating_sub(1)
    }

    /// Move to the next page of items.
    pub fn next_page(&mut self) {
        let count = self.display_count();
        let active = self.active.get_untracked();
        let new = Movement::Down.update_index(
            active,
            self.filtered_items.len(),
            count,
            false,
        );
        self.active.set(new);
    }

    /// Move to the previous page of items.
    pub fn previous_page(&mut self) {
        let count = self.display_count();
        let active = self.active.get_untracked();
        let new = Movement::Up.update_index(
            active,
            self.filtered_items.len(),
            count,
            false,
        );
        self.active.set(new);
    }

    /// The currently selected/active item.
    pub fn current_item(&self) -> Option<&ScoredCompletionItem> {
        self.filtered_items.get(self.active.get_untracked())
    }

    /// Update the completion lens of the document with the active completion item.  
    pub fn update_document_completion(
        &self,
        editor_data: &EditorData,
        cursor_offset: usize,
    ) {
        let doc = editor_data.doc();

        if !doc.content.with_untracked(|content| content.is_file()) {
            return;
        }

        let config = self.config.get_untracked();

        if !config.editor.enable_completion_lens {
            doc.clear_completion_lens();
            return;
        }

        let completion_lens = completion_lens_text(
            doc.rope_text(),
            cursor_offset,
            self,
            doc.completion_lens().as_deref(),
        );
        match completion_lens {
            Some(Some(lens)) => {
                let offset = self.offset + self.input.len();
                // TODO: will need to be adjusted to use visual line.
                //   Could just store the offset in doc.
                let (line, col) = editor_data.editor.offset_to_line_col(offset);

                doc.set_completion_lens(lens, line, col);
            }
            // Unchanged
            Some(None) => {}
            None => {
                doc.clear_completion_lens();
            }
        }
    }
}

/// Get the text of the completion lens for the given completion item.  
/// Returns `None` if the completion lens should be hidden.
/// Returns `Some(None)` if the completion lens should be shown, but not changed.
/// Returns `Some(Some(text))` if the completion lens should be shown and changed to the given text.
fn completion_lens_text(
    rope_text: impl RopeText,
    cursor_offset: usize,
    completion: &CompletionData,
    current_completion: Option<&str>,
) -> Option<Option<String>> {
    let item = &completion.current_item()?.item;

    let item: Cow<str> = if let Some(edit) = &item.text_edit {
        // A text edit is used, because that is what will actually be inserted.

        let text_format = item
            .insert_text_format
            .unwrap_or(InsertTextFormat::PLAIN_TEXT);

        // We don't display insert and replace
        let CompletionTextEdit::Edit(edit) = edit else {
            return None;
        };
        // The completion offset can be different from the current cursor offset.
        let completion_offset = completion.offset;

        let start_offset = rope_text.prev_code_boundary(cursor_offset);
        let edit_start = rope_text.offset_of_position(&edit.range.start);

        // If the start of the edit isn't where the cursor currently is,
        // and it is not at the start of the completion, then we ignore it.
        // This captures most cases that we want, even if it skips over some
        // displayable edits.
        if start_offset != edit_start && completion_offset != edit_start {
            return None;
        }

        match text_format {
            InsertTextFormat::PLAIN_TEXT => {
                // This is not entirely correct because it assumes that the position is
                // `{start,end}_offset` when it may not necessarily be.
                Cow::Borrowed(&edit.new_text)
            }
            InsertTextFormat::SNIPPET => {
                // Parse the snippet. Bail if it's invalid.
                let snippet = Snippet::from_str(&edit.new_text).ok()?;

                let text = snippet.text();

                Cow::Owned(text)
            }
            _ => {
                // We don't know how to support this text format.
                return None;
            }
        }
    } else {
        // There's no specific text edit, so we just use the label.
        Cow::Borrowed(&item.label)
    };
    // We strip the prefix of the current input from the label.
    // So that, for example, `p` with a completion of `println` only sets the lens text to `rintln`.
    // If the text does not include a prefix in the expected position, then we do not display it.
    let item = item.as_ref().strip_prefix(&completion.input)?;

    // Get only the first line of text, because sparrow does not currently support
    // multi-line phantom text.
    let item = item.lines().next().unwrap_or(item);

    if Some(item) == current_completion {
        // If the item is the same as the current completion, then we don't display it.
        Some(None)
    } else {
        Some(Some(item.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::{DirectCompletionRequest, direct_completion_trigger_kind};
    use floem::views::editor::id::EditorId;
    use std::path::PathBuf;

    #[test]
    fn incomplete_direct_completion_retriggers_only_for_its_original_context() {
        let editor_id = EditorId::next();
        let request = DirectCompletionRequest {
            request_id: 7,
            revision: 12,
            editor_id,
            path: PathBuf::from("lib/main.dart"),
            offset: 42,
            is_incomplete: true,
        };

        assert!(request.should_retrigger(
            7,
            editor_id,
            &PathBuf::from("lib/main.dart"),
            42,
        ));
        assert!(!request.should_retrigger(
            8,
            editor_id,
            &PathBuf::from("lib/main.dart"),
            42,
        ));
        assert!(!request.should_retrigger(
            7,
            EditorId::next(),
            &PathBuf::from("lib/main.dart"),
            42,
        ));
        assert!(!request.should_retrigger(
            7,
            editor_id,
            &PathBuf::from("lib/other.dart"),
            42,
        ));
        assert!(!request.should_retrigger(
            7,
            editor_id,
            &PathBuf::from("lib/main.dart"),
            43,
        ));
        assert!(
            !DirectCompletionRequest {
                is_incomplete: false,
                ..request
            }
            .should_retrigger(
                7,
                editor_id,
                &PathBuf::from("lib/main.dart"),
                42,
            )
        );
    }

    #[test]
    fn dart_completion_uses_lsp_trigger_kinds_for_invocation_and_retriggering() {
        assert_eq!(direct_completion_trigger_kind(true, false, true), 1);
        assert_eq!(direct_completion_trigger_kind(false, false, false), 1);
        assert_eq!(direct_completion_trigger_kind(false, true, true), 3);
        assert_eq!(direct_completion_trigger_kind(false, true, false), 2);
        assert_eq!(direct_completion_trigger_kind(false, false, true), 3);
    }
}
