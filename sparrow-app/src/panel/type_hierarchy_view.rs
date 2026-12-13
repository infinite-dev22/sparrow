use std::{path::PathBuf, rc::Rc};

use floem::{
    IntoView, View,
    ext_event::create_ext_action,
    reactive::{RwSignal, SignalGet, SignalUpdate, SignalWith},
    style::AlignItems,
    views::{Decorators, label, stack, virtual_stack},
};
use lsp_types::{Position, TypeHierarchyItem};

use crate::{
    command::InternalCommand,
    config::color::SparrowColor,
    dart::type_hierarchy::{Direction, Types},
    doc::Doc,
    editor::location::{EditorLocation, EditorPosition},
    widgets::{M3Button, sparrow_scroll},
    window_tab::{CommonData, WindowTabData},
};

#[derive(Clone)]
pub(crate) struct TypeHierarchyData {
    state: RwSignal<State>,
    common: Rc<CommonData>,
}

type RelatedTypes = Result<Vec<Rc<TypeHierarchyItem>>, String>;

#[derive(Default)]
struct State {
    request: u64,
    root: Option<Rc<TypeHierarchyItem>>,
    back: Vec<Rc<TypeHierarchyItem>>,
    preparing: bool,
    error: Option<String>,
    supertypes: Option<RelatedTypes>,
    subtypes: Option<RelatedTypes>,
}

impl TypeHierarchyData {
    pub(crate) fn new(common: Rc<CommonData>) -> Self {
        Self {
            state: common.scope.create_rw_signal(State::default()),
            common,
        }
    }

    pub(crate) fn open(&self, doc: Rc<Doc>, path: PathBuf, position: Position) {
        let revision = doc.rev();
        let requested_path = path.clone();
        let request = self
            .state
            .try_update(|state| {
                let request = state.request + 1;
                *state = State {
                    request,
                    preparing: true,
                    ..State::default()
                };
                request
            })
            .unwrap();
        let data = self.clone();
        let handle = create_ext_action(self.common.scope, move |result: Types| {
            if !data.is_current(request) {
                return;
            }
            let result = if doc.rev() == revision
                && doc.content.with_untracked(|content| {
                    content.path() == Some(&requested_path)
                }) {
                result
            } else {
                Err("The Dart file changed. Run Type Hierarchy again.".into())
            };
            match result {
                Ok(items) => {
                    if let Some(item) = items.into_iter().next() {
                        data.load(Rc::new(item));
                    } else {
                        data.show_error("No Dart type at the caret.".into());
                    }
                }
                Err(error) => data.show_error(error),
            }
        });
        self.common
            .dart_lsp
            .prepare_type_hierarchy(&path, position, handle);
    }

    fn is_current(&self, request: u64) -> bool {
        self.state.with_untracked(|state| state.request == request)
    }

    fn show_error(&self, error: String) {
        self.state.update(|state| {
            state.preparing = false;
            state.error = Some(error);
        });
    }

    fn load(&self, root: Rc<TypeHierarchyItem>) {
        let request = self
            .state
            .try_update(|state| {
                state.request += 1;
                state.root = Some(root.clone());
                state.preparing = false;
                state.supertypes = None;
                state.subtypes = None;
                state.request
            })
            .unwrap();
        for direction in [Direction::Super, Direction::Sub] {
            let data = self.clone();
            self.common.dart_lsp.related_types(
                &root,
                direction,
                create_ext_action(self.common.scope, move |items: Types| {
                    if data.is_current(request) {
                        let items = items
                            .map(|items| items.into_iter().map(Rc::new).collect());
                        data.state.update(|state| match direction {
                            Direction::Super => state.supertypes = Some(items),
                            Direction::Sub => state.subtypes = Some(items),
                        });
                    }
                }),
            );
        }
    }

    fn browse(&self, item: Rc<TypeHierarchyItem>) {
        self.state
            .update(|state| state.back.extend(state.root.clone()));
        self.load(item);
    }

    fn back(&self) {
        if let Some(Some(item)) = self.state.try_update(|state| state.back.pop()) {
            self.load(item);
        }
    }

    fn jump(&self, item: &TypeHierarchyItem) {
        if item.uri.scheme() == "file" {
            self.common
                .internal_command
                .send(InternalCommand::JumpToLocation {
                    location: EditorLocation {
                        path: crate::lsp::path_from_url(&item.uri),
                        position: Some(EditorPosition::Position(
                            item.selection_range.start,
                        )),
                        scroll_offset: None,
                        ignore_unconfirmed: false,
                        same_editor_tab: false,
                    },
                });
        }
    }
}

enum Row {
    Heading(&'static str),
    Message(String),
    Type(Rc<TypeHierarchyItem>),
}

impl State {
    fn rows(&self) -> im::Vector<(u64, usize, Rc<Row>)> {
        let mut rows = Vec::new();
        if self.preparing {
            rows.push(Row::Message("Finding the type at the caret…".into()));
        } else if let Some(error) = &self.error {
            rows.push(Row::Message(error.clone()));
        } else if self.root.is_some() {
            for (heading, items) in [
                ("Supertypes", &self.supertypes),
                ("Subtypes", &self.subtypes),
            ] {
                rows.push(Row::Heading(heading));
                match items {
                    None => rows.push(Row::Message("Loading…".into())),
                    Some(Err(error)) => rows.push(Row::Message(error.clone())),
                    Some(Ok(items)) if items.is_empty() => {
                        rows.push(Row::Message("None".into()));
                    }
                    Some(Ok(items)) => {
                        rows.extend(items.iter().cloned().map(Row::Type))
                    }
                }
            }
        } else {
            rows.push(Row::Message(
                "Use Navigate → Type Hierarchy on a Dart type.".into(),
            ));
        }
        rows.into_iter()
            .enumerate()
            .map(|(index, row)| (self.request, index, Rc::new(row)))
            .collect()
    }
}

pub(super) fn panel(window: Rc<WindowTabData>) -> impl View {
    let data = window.type_hierarchy.clone();
    let state = data.state;
    let config = data.common.config;
    let back = data.clone();
    let root = data.clone();

    stack((
        stack((
            M3Button::new(|| "Previous Type")
                .text()
                .colors(move || crate::widgets::m3_from_config(config))
                .disabled(move || state.with(|state| state.back.is_empty()))
                .on_click(move || back.back()),
            M3Button::new(move || {
                state.with(|state| {
                    state.root.as_ref().map_or_else(
                        || "Open Declaration".into(),
                        |item| item.name.clone(),
                    )
                })
            })
            .text()
            .colors(move || crate::widgets::m3_from_config(config))
            .disabled(move || {
                state.with(|state| {
                    state
                        .root
                        .as_ref()
                        .is_none_or(|item| item.uri.scheme() != "file")
                })
            })
            .on_click(move || {
                if let Some(item) = state.with_untracked(|state| state.root.clone())
                {
                    root.jump(&item);
                }
            }),
        ))
        .style(|s| s.width_full().items_center()),
        sparrow_scroll(
            virtual_stack(
                move || state.with(State::rows),
                |(request, index, row)| {
                    let (kind, text) = match row.as_ref() {
                        Row::Heading(text) => (0, (*text).to_owned()),
                        Row::Message(text) => (1, text.clone()),
                        Row::Type(item) => {
                            let position = item.selection_range.start;
                            (
                                2,
                                format!(
                                    "{}:{}:{}",
                                    item.uri, position.line, position.character
                                ),
                            )
                        }
                    };
                    (*request, *index, kind, text)
                },
                move |(_, _, row)| match row.as_ref() {
                    Row::Heading(text) => label({
                        let text = *text;
                        move || text
                    })
                    .style(move |s| {
                        s.color(config.get().color(SparrowColor::EDITOR_FOREGROUND))
                            .padding_horiz(10)
                    })
                    .into_any(),
                    Row::Message(text) => label({
                        let text = text.clone();
                        move || text.clone()
                    })
                    .style(move |s| {
                        s.color(config.get().color(SparrowColor::EDITOR_DIM))
                            .padding_horiz(10)
                    })
                    .into_any(),
                    Row::Type(item) => {
                        let jump = data.clone();
                        let browse = data.clone();
                        let target = item.clone();
                        let item = item.clone();
                        let name = item.name.clone();
                        let detail = item.detail.clone().unwrap_or_else(|| {
                            let path = crate::lsp::path_from_url(&item.uri);
                            data.common
                                .workspace
                                .path
                                .as_deref()
                                .and_then(|root| path.strip_prefix(root).ok())
                                .unwrap_or(&path)
                                .display()
                                .to_string()
                        });
                        stack((
                            M3Button::new(move || name.clone())
                                .text()
                                .colors(move || {
                                    crate::widgets::m3_from_config(config)
                                })
                                .disabled({
                                    let target = target.clone();
                                    move || target.uri.scheme() != "file"
                                })
                                .on_click(move || jump.jump(&target)),
                            label(move || detail.clone()).style(move |s| {
                                s.flex_grow(1.0_f32).min_width(0).color(
                                    config.get().color(SparrowColor::EDITOR_DIM),
                                )
                            }),
                            M3Button::new(|| "Browse")
                                .text()
                                .colors(move || {
                                    crate::widgets::m3_from_config(config)
                                })
                                .on_click(move || browse.browse(item.clone())),
                        ))
                        .style(|s| {
                            s.width_full().align_items(Some(AlignItems::Center))
                        })
                        .into_any()
                    }
                },
            )
            .item_size_fixed(|| 36.0)
            .style(|s| s.flex_col().width_full()),
        )
        .style(|s| s.width_full().min_height(0).flex_grow(1.0_f32)),
    ))
    .style(|s| s.flex_col().size_full())
}
