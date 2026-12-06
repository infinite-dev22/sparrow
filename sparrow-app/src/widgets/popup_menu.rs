//! Themed, in-window menus shared by the editor, tool windows and toolbar.
use crate::widgets::motion::{PopupAppearance, PopupLifetime};
use crate::widgets::sparrow_scroll;
use crate::{
    config::{color::SparrowColor, icon::SparrowIcons},
    window_tab::CommonData,
};
use floem::{
    IntoView, View, ViewId,
    action::{add_overlay, remove_overlay},
    event::{Event, EventListener, EventPropagation},
    keyboard::{Key, NamedKey},
    kurbo::Point,
    reactive::{
        RwSignal, Scope, SignalGet, SignalUpdate, SignalWith, create_effect,
        create_rw_signal,
    },
    views::{Decorators, dyn_stack, empty, label, stack, svg},
};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

#[derive(Clone)]
pub enum MenuEntry {
    Separator,
    Item(MenuItem),
    SubMenu(Menu),
}
#[derive(Clone)]
pub struct Menu {
    title: String,
    entries: Vec<MenuEntry>,
}
#[derive(Clone)]
pub struct MenuItem {
    title: String,
    enabled: bool,
    action: Option<Rc<dyn Fn()>>,
}
impl From<MenuItem> for MenuEntry {
    fn from(item: MenuItem) -> Self {
        Self::Item(item)
    }
}
impl From<Menu> for MenuEntry {
    fn from(menu: Menu) -> Self {
        Self::SubMenu(menu)
    }
}
impl Menu {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            entries: Vec::new(),
        }
    }
    pub fn entry(mut self, entry: impl Into<MenuEntry>) -> Self {
        self.entries.push(entry.into());
        self
    }
    pub fn separator(self) -> Self {
        self.entry(MenuEntry::Separator)
    }
    pub fn into_native(self) -> floem::menu::Menu {
        let mut menu = floem::menu::Menu::new(self.title);
        for entry in self.entries {
            menu = match entry {
                MenuEntry::Separator => menu.separator(),
                MenuEntry::SubMenu(sub) => menu.entry(sub.into_native()),
                MenuEntry::Item(item) => {
                    let mut native =
                        floem::menu::MenuItem::new(item.title).enabled(item.enabled);
                    if let Some(action) = item.action {
                        native = native.action(move || action());
                    }
                    menu.entry(native)
                }
            };
        }
        menu
    }
}
impl MenuItem {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            enabled: true,
            action: None,
        }
    }
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    pub fn action(mut self, action: impl Fn() + 'static) -> Self {
        self.action = Some(Rc::new(action));
        self
    }
}
impl MenuEntry {
    fn enabled(&self) -> bool {
        match self {
            Self::Separator => false,
            Self::Item(item) => item.enabled,
            Self::SubMenu(menu) => !menu.entries.is_empty(),
        }
    }
    fn title(&self) -> &str {
        match self {
            Self::Separator => "",
            Self::Item(item) => &item.title,
            Self::SubMenu(menu) => &menu.title,
        }
    }
}
thread_local! {
    static HOST: RefCell<Weak<CommonData>> = RefCell::new(Weak::new());
    static POINTER: RefCell<Point> = const {RefCell::new(Point::ZERO)};
    static OVERLAY: RefCell<Option<MenuOverlay>> = const {RefCell::new(None)};
}

struct MenuOverlay {
    id: ViewId,
    window: ViewId,
    restore: Option<ViewId>,
    lifetime: PopupLifetime,
}

/// Handle Escape when Floem routes it to the workbench instead of the overlay.
pub(crate) fn dismiss_on_escape(window: ViewId) -> bool {
    let target = OVERLAY.with_borrow(|overlay| {
        overlay
            .as_ref()
            .filter(|overlay| overlay.window == window && overlay.lifetime.is_open())
            .map(|overlay| (overlay.id, overlay.restore))
    });
    if let Some((id, restore)) = target {
        dismiss(id, restore);
        true
    } else {
        false
    }
}
pub fn register(common: Rc<CommonData>) {
    HOST.with(|host| *host.borrow_mut() = Rc::downgrade(&common));
}
pub fn pointer(point: Point) {
    POINTER.with(|last| *last.borrow_mut() = point);
}
fn dismiss(id: ViewId, restore: Option<ViewId>) {
    let lifetime = OVERLAY.with_borrow(|overlay| {
        overlay
            .as_ref()
            .filter(|overlay| overlay.id == id)
            .map(|overlay| overlay.lifetime.clone())
    });
    if lifetime.is_some_and(|lifetime| lifetime.dismiss())
        && let Some(restore) = restore
    {
        restore.request_focus();
    }
}
fn first_enabled(menu: &Menu) -> usize {
    menu.entries
        .iter()
        .position(MenuEntry::enabled)
        .unwrap_or(0)
}
fn move_selection(menu: &Menu, selected: usize, delta: isize) -> usize {
    let len = menu.entries.len();
    for step in 1..=len {
        let next = (selected as isize + delta * step as isize)
            .rem_euclid(len as isize) as usize;
        if menu.entries[next].enabled() {
            return next;
        }
    }
    selected
}
struct MenuColumn {
    menu: Menu,
    lifetime: PopupLifetime,
    origin: Point,
    selected: RwSignal<usize>,
    scope: Scope,
}

impl MenuColumn {
    fn new(menu: Menu, origin: Point) -> Self {
        let scope = Scope::current().create_child();
        let selected = scope.create_rw_signal(first_enabled(&menu));
        Self {
            menu,
            lifetime: PopupLifetime::default(),
            origin,
            selected,
            scope,
        }
    }

    fn width(&self) -> f64 {
        (self
            .menu
            .entries
            .iter()
            .map(|entry| entry.title().chars().count())
            .max()
            .unwrap_or(12) as f64
            * 7.0
            + 56.0)
            .clamp(220.0, 440.0)
    }
}

impl Drop for MenuColumn {
    fn drop(&mut self) {
        self.scope.dispose();
    }
}

#[derive(Clone, Copy)]
struct MenuColumns {
    active: RwSignal<Vec<Rc<MenuColumn>>>,
    visible: RwSignal<Vec<(usize, Rc<MenuColumn>)>>,
    width: f64,
}

impl MenuColumns {
    fn close_after(self, depth: usize) {
        // Keyboard navigation uses the active path. Closing columns remain in
        // the render list until their own exit settles.
        self.active.update(|columns| {
            for column in columns.drain(depth + 1..) {
                column.lifetime.dismiss();
            }
        });
    }

    fn enter(
        self,
        depth: usize,
        column: &Rc<MenuColumn>,
        index: usize,
        overlay: ViewId,
        restore: Option<ViewId>,
        run: bool,
    ) {
        let overlay_open = OVERLAY.with_borrow(|current| {
            current
                .as_ref()
                .is_some_and(|menu| menu.id == overlay && menu.lifetime.is_open())
        });
        if !overlay_open || !column.lifetime.is_open() {
            return;
        }
        let Some(entry) = column
            .menu
            .entries
            .get(index)
            .filter(|entry| entry.enabled())
        else {
            return;
        };
        if matches!(entry, MenuEntry::SubMenu(_))
            && column.selected.get_untracked() == index
            && self
                .active
                .with_untracked(|columns| columns.len() > depth + 1)
        {
            return;
        }
        self.close_after(depth);
        column.selected.set(index);
        match entry {
            MenuEntry::SubMenu(menu) => {
                let width = column.width();
                let parent_x =
                    column.origin.x.clamp(0.0, (self.width - width).max(0.0));
                let next_x = parent_x + width - 2.0;
                let mut child = MenuColumn::new(menu.clone(), column.origin);
                child.origin.x = if next_x + child.width() <= self.width {
                    next_x
                } else {
                    (parent_x - child.width() + 2.0).max(0.0)
                };
                child.origin.y += column.menu.entries[..index]
                    .iter()
                    .map(|entry| {
                        if matches!(entry, MenuEntry::Separator) {
                            9.0
                        } else {
                            26.0
                        }
                    })
                    .sum::<f64>();
                let child = Rc::new(child);
                self.active.update(|columns| columns.push(child.clone()));
                // Keep outgoing siblings behind the new column until their
                // exit finishes. Only the active path can receive input.
                self.visible
                    .update(|columns| columns.push((depth + 1, child)));
            }
            MenuEntry::Item(item) if run => {
                dismiss(overlay, restore);
                if let Some(action) = &item.action {
                    action();
                }
            }
            _ => {}
        }
    }
}

pub fn show_context_menu(menu: Menu, position: Option<Point>) {
    show(menu, position, None);
}
fn show(menu: Menu, position: Option<Point>, anchor: Option<ViewId>) {
    let Some(common) = HOST.with(|host| host.borrow().upgrade()) else {
        return;
    };
    OVERLAY.with(|current| {
        if let Some(overlay) = current.borrow_mut().take() {
            remove_overlay(overlay.id);
        }
    });
    let restore = common
        .keyboard_focus
        .get_untracked()
        .or(anchor)
        .or(Some(common.view_id.get_untracked()));
    let pos = position.unwrap_or_else(|| POINTER.with(|last| *last.borrow()));
    let config = common.config;
    let window = common.window_common.app_view_id.get_untracked();
    let size = common.window_common.size;
    let lifetime = PopupLifetime::default();
    let view_lifetime = lifetime.clone();
    let id = add_overlay(Point::ZERO, move |overlay| {
        let appearance = view_lifetime.mount(move || {
            OVERLAY.with_borrow_mut(|current| {
                if current.as_ref().is_some_and(|menu| menu.id == overlay) {
                    current.take();
                }
            });
            remove_overlay(overlay);
        });
        // The overlay can outlive the callback that requested it.
        let root = Rc::new(MenuColumn::new(menu, pos));
        let columns = MenuColumns {
            active: create_rw_signal(vec![root.clone()]),
            visible: create_rw_signal(vec![(0, root)]),
            width: size.get_untracked().width,
        };
        let columns_view=dyn_stack(move ||columns.visible.get(),|(_,column)|Rc::as_ptr(column),move |(depth,column)|{
            let appearance = if depth == 0 {
                appearance
            } else {
                let closing = column.clone();
                let child = column.lifetime.mount(move || {
                    columns.visible.update(|visible| {
                        visible.retain(|(_, column)| !Rc::ptr_eq(column, &closing));
                    });
                });
                let progress = create_rw_signal(0.0);
                let open = create_rw_signal(true);
                create_effect(move |_| {
                    progress.set(child.progress.get() * appearance.progress.get());
                    open.set(child.open.get() && appearance.open.get());
                });
                PopupAppearance { open: open.read_only(), progress: progress.read_only() }
            };
            let width = column.width();
            let menu = column.menu.clone();
            let selected = column.selected;
            let origin = column.origin;
            let row_count = menu.entries.len();
            let rows=dyn_stack(move ||menu.entries.clone().into_iter().enumerate().collect::<Vec<_>>(),|(index,_)|*index,move |(index,entry)| {
                if matches!(entry, MenuEntry::Separator) {
                    return crate::widgets::divider::Divider::new(config)
                        .spacing(4.0)
                        .indent(8.0)
                        .into_view()
                        .style(move |s| {
                            let border = config.get().color(SparrowColor::SPARROW_BORDER);
                            s.background(appearance.color(border))
                        })
                        .into_any();
                }
                let enabled=entry.enabled();let title=entry.title().to_string();
                let chevron = if matches!(entry, MenuEntry::SubMenu(_)) {
                    svg(move || config.get().ui_svg(SparrowIcons::ITEM_CLOSED))
                        .style(move |s| {
                            s.color(appearance.color(config.get().color(SparrowColor::SPARROW_ICON_ACTIVE)))
                        })
                        .into_any()
                } else {
                    empty().into_any()
                }
                .style(|s| s.size(12, 12).flex_shrink(0.0_f32).margin_left(24.0));
                let hover_column = column.clone();
                let click_column = column.clone();
                stack((label(move ||title.clone()).style(|s|s.flex_grow(1.0_f32)),chevron))
                    .on_event_stop(EventListener::PointerEnter,move |_|{if enabled{columns.enter(depth,&hover_column,index,overlay,restore,false);}})
                    .on_click_stop(move |_|columns.enter(depth,&click_column,index,overlay,restore,true))
                    .style(move |s|s.width_full().height(26.0).padding_horiz(10.0).items_center().border_radius(3.0)
                        .color(appearance.color(config.get().color(if enabled {SparrowColor::EDITOR_FOREGROUND}else{SparrowColor::EDITOR_DIM})))
                        .apply_if(enabled&&selected.get()==index,|s|s.background(appearance.color(config.get().color(SparrowColor::SPARROW_TAB_ACTIVE_BACKGROUND)))))
                    .into_any()
            }).style(|s|s.flex_col().width_full());
            let bounds=size.get_untracked();let height=(row_count as f64*26.0+8.0).min((bounds.height-24.0).max(80.0));
            let x = origin.x.clamp(0.0, (bounds.width - width).max(0.0));
            let y = origin.y.clamp(0.0, (bounds.height - height).max(0.0));
            sparrow_scroll(rows).ensure_visible(move || {
                let index = selected.get();
                floem::kurbo::Rect::new(0.0,index as f64*26.0,1.0,(index+1)as f64*26.0)
            })
                .disabled(move || !appearance.open.get())
                .on_event_stop(EventListener::PointerDown,|_|{})
                .style(move |s|{
                    let config=config.get();

                    crate::widgets::sparrow_scroll::popup_scrollbar_style(
                        s.class(floem::views::scroll::Handle, |s| {
                            s.background(config.color(SparrowColor::SPARROW_SCROLL_BAR))
                        }),
                        appearance,
                    )
                        .apply_if(!appearance.open.get(), |s| s.pointer_events_none())
                        .absolute().inset_left(x).inset_top(y).width(width).max_height(height).padding(4.0).border(1.0).border_radius(5.0)
                        .border_color(appearance.border(config.color(SparrowColor::SPARROW_BORDER), config.color(SparrowColor::EDITOR_CARET)))
                        .background(appearance.color(config.color(SparrowColor::PANEL_BACKGROUND)))
                        .box_shadow_blur(12.0)
                        .box_shadow_color(appearance.color(config.color(SparrowColor::SPARROW_DROPDOWN_SHADOW)))
                        .font_size(13.0).font_family(config.ui.font_family.clone())
                })
        }).style(|s|s.absolute().size_full());
        let view = stack((columns_view,))
            .keyboard_navigable()
            .disabled(move || !appearance.open.get())
            .on_event_stop(EventListener::PointerDown, move |_| {
                dismiss(overlay, restore)
            })
            .on_event(EventListener::KeyDown, move |event| {
                if !appearance.open.get_untracked() {
                    return EventPropagation::Continue;
                }
                let Event::KeyDown(key) = event else {
                    return EventPropagation::Continue;
                };
                let Some((depth, column)) =
                    columns.active.with_untracked(|active| {
                        active
                            .last()
                            .map(|column| (active.len() - 1, column.clone()))
                    })
                else {
                    return EventPropagation::Continue;
                };
                let selected = column.selected.get_untracked();
                match &key.key.logical_key {
                    Key::Named(NamedKey::Escape) => {
                        crate::widgets::modal_focus::note_popup_escape();
                        dismiss(overlay, restore)
                    }
                    Key::Named(NamedKey::Tab) => dismiss(overlay, restore),
                    Key::Named(NamedKey::ArrowLeft) if depth > 0 => {
                        columns.close_after(depth - 1);
                    }
                    Key::Named(NamedKey::ArrowDown | NamedKey::ArrowUp) => {
                        let delta = if key.key.logical_key
                            == Key::Named(NamedKey::ArrowDown)
                        {
                            1
                        } else {
                            -1
                        };
                        column.selected.set(move_selection(
                            &column.menu,
                            selected,
                            delta,
                        ));
                    }
                    Key::Named(NamedKey::Home | NamedKey::End) => {
                        let next =
                            if key.key.logical_key == Key::Named(NamedKey::Home) {
                                first_enabled(&column.menu)
                            } else {
                                column
                                    .menu
                                    .entries
                                    .iter()
                                    .rposition(MenuEntry::enabled)
                                    .unwrap_or(0)
                            };
                        column.selected.set(next);
                    }
                    Key::Named(NamedKey::Enter | NamedKey::Space) => {
                        columns
                            .enter(depth, &column, selected, overlay, restore, true);
                    }
                    Key::Named(NamedKey::ArrowRight) => {
                        columns.enter(
                            depth, &column, selected, overlay, restore, false,
                        );
                    }
                    Key::Character(text) => {
                        let needle = text.to_lowercase();
                        let next = column
                            .menu
                            .entries
                            .iter()
                            .enumerate()
                            .cycle()
                            .skip(selected + 1)
                            .take(column.menu.entries.len())
                            .find(|(_, entry)| {
                                entry.enabled()
                                    && entry
                                        .title()
                                        .to_lowercase()
                                        .starts_with(&needle)
                            })
                            .map(|(index, _)| index);
                        if let Some(next) = next {
                            column.selected.set(next);
                        }
                    }
                    _ => {}
                }
                EventPropagation::Stop
            })
            .on_event_stop(EventListener::WindowLostFocus, move |_| {
                // Do not steal focus back from the newly activated window.
                dismiss(overlay, None);
            })
            .style(move |s| {
                // Floem's overlay wrapper is auto-sized. Percentage dimensions
                // collapse its absolute child to zero, leaving only the menus
                // hit-testable. Give the backdrop real window dimensions so it
                // catches outside clicks, including after a window resize.
                let bounds = size.get();
                s.absolute()
                    .size(bounds.width, bounds.height)
                    .z_index(1000)
                    .apply_if(!appearance.open.get(), |s| s.pointer_events_none())
            });
        let focus = view.id();
        if view_lifetime.is_open() {
            focus.request_focus();
        }
        view
    });
    OVERLAY.with_borrow_mut(|overlay| {
        *overlay = Some(MenuOverlay {
            id,
            window,
            restore,
            lifetime,
        });
    });
}
pub trait PopupMenuExt: View + Sized + 'static {
    fn ide_popout_menu(self, menu: impl Fn() -> Menu + 'static) -> impl View {
        let id = self.id();
        let menu = Rc::new(menu);
        let keyboard = menu.clone();
        self.keyboard_navigable()
            .on_event(EventListener::PointerDown, move |event| {
                if let Event::PointerDown(pointer) = event {
                    if pointer.button.is_primary() {
                        let bounds = id.layout_rect();
                        show(
                            menu(),
                            Some(Point::new(bounds.x0, bounds.y1)),
                            Some(id),
                        );
                        return EventPropagation::Stop;
                    }
                }
                EventPropagation::Continue
            })
            .on_event(EventListener::KeyDown, move |event| {
                if let Event::KeyDown(key) = event {
                    if matches!(
                        key.key.logical_key,
                        Key::Named(
                            NamedKey::Enter | NamedKey::Space | NamedKey::ArrowDown
                        )
                    ) {
                        let bounds = id.layout_rect();
                        show(
                            keyboard(),
                            Some(Point::new(bounds.x0, bounds.y1)),
                            Some(id),
                        );
                        return EventPropagation::Stop;
                    }
                }
                EventPropagation::Continue
            })
    }
    fn ide_context_menu(self, menu: impl Fn() -> Menu + 'static) -> impl View {
        let id = self.id();
        self.on_event(EventListener::PointerDown, move |event| {
            if let Event::PointerDown(pointer) = event {
                if pointer.button.is_secondary() {
                    let bounds = id.layout_rect();
                    show(
                        menu(),
                        Some(pointer.pos + bounds.origin().to_vec2()),
                        Some(id),
                    );
                    return EventPropagation::Stop;
                }
            }
            EventPropagation::Continue
        })
    }
}
impl<V: View + Sized + 'static> PopupMenuExt for V {}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn navigation_wraps_and_skips_disabled_entries_and_separators() {
        let menu = Menu::new("")
            .entry(MenuItem::new("Disabled").enabled(false))
            .separator()
            .entry(MenuItem::new("One"))
            .entry(MenuItem::new("Two"));
        assert_eq!(first_enabled(&menu), 2);
        assert_eq!(move_selection(&menu, 3, 1), 2);
        assert_eq!(move_selection(&menu, 2, -1), 3);
    }
}
