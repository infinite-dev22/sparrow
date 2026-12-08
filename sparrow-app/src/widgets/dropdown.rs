#![deny(missing_docs)]
//! Adapted from Floem 31fa8f444c37f4c314f47d88c23ffdbc25f2ab53.
//! Copyright (c) 2023 Floem; MIT license in `licenses/floem-dropdown-MIT.txt`.
//! Sparrow maintains this implementation locally.
//!
//! A view that allows the user to select an item from a list of items.
//!
//! The [`Dropdown`] struct provides several constructors, each offering different levels of customization and ease of use.
//!
//! The [`DropdownCustomStyle`] struct allows for easy and advanced customization of the dropdown's appearance.
use std::{any::Any, rc::Rc, sync::Arc};

use floem::keyboard::{Key, NamedKey};
use floem::peniko::kurbo::{Point, Rect, Size};
use floem::reactive::{
    ReadSignal, RwSignal, Scope, SignalGet, SignalUpdate, as_child_of_current_scope,
    create_effect, create_updater,
};

use floem::{
    AnyView, IntoView, View, ViewId,
    action::{add_overlay, remove_overlay},
    event::{Event, EventListener, EventPropagation},
    peniko::Brush,
    prop, prop_extractor,
    style::{
        Background, BorderTopColor, CustomStylable, CustomStyle, Style, StyleClass,
        StyleClassRef, StyleSelector, TextColor, Width,
    },
    style_class,
    unit::PxPctAuto,
    views::{Decorators, container, empty, stack, svg, text},
};

use floem::views::{
    ListItemClass, list,
    scroll::{Handle, ScrollClass},
};

use crate::config::{SparrowConfig, color::SparrowColor, icon::SparrowIcons};
use crate::widgets::motion::{PopupAppearance, PopupLifetime};
use crate::widgets::sparrow_scroll::popup_scrollbar_style;

// Floem's OverlayView moves overlays inside a five-pixel window margin at
// paint time. Keep our frame inside that margin so paint and hit-testing
// retain the same origin. The backdrop itself still covers the whole window.
fn overlay_frame_size(window: Size) -> Size {
    Size::new(
        (window.width - 5.0).max(0.0),
        (window.height - 5.0).max(0.0),
    )
}

type ChildFn<T> = dyn Fn(T) -> (AnyView, Scope);
type PopupSelectionFn = Rc<dyn Fn() -> Option<usize>>;
type ListViewFn<T> = Rc<
    dyn Fn(
        &dyn Fn(T) -> AnyView,
        PopupSelectionFn,
        ViewId,
        PopupLifetime,
        PopupAppearance,
        &Style,
    ) -> (AnyView, ViewId),
>;
type SelectedIndexFn<T> = Rc<dyn Fn(&T, &[T]) -> Option<usize>>;

fn selected_option_index<T>(
    options: &[T],
    active: &T,
    matches: impl Fn(&T, &T) -> bool,
) -> Option<usize> {
    options.iter().position(|option| matches(option, active))
}

fn initialize_popup_selection(
    selection: RwSignal<Option<usize>>,
    index: Option<usize>,
) {
    selection.set(index);
}

fn track_popup_selection(
    selection: RwSignal<Option<usize>>,
    selected_index: PopupSelectionFn,
) {
    create_effect(move |_| initialize_popup_selection(selection, selected_index()));
}

fn commit_then_close<T>(
    selected: T,
    on_accept: Option<Rc<dyn Fn(T)>>,
    close: impl FnOnce(),
) {
    if let Some(on_accept) = on_accept {
        on_accept(selected);
    }
    close();
}

fn append_accept_callback<T: Clone + 'static>(
    existing: Option<Rc<dyn Fn(T)>>,
    next: Rc<dyn Fn(T)>,
) -> Rc<dyn Fn(T)> {
    match existing {
        Some(existing) => Rc::new(move |value| {
            existing(value.clone());
            next(value);
        }),
        None => next,
    }
}

style_class!(
    /// A Style class that is applied to all dropdowns.
    pub DropdownClass
);

style_class!(
    /// Styles the selected-value label in the default dropdown display.
    pub DropdownLabelClass
);

style_class!(
    /// Styles the default chevron, including its size and color.
    pub DropdownChevronClass
);

prop!(
    /// A property that determines whether the dropdown should close automatically when an item is selected.
    pub CloseOnAccept: bool {} = true
);
prop_extractor!(DropdownStyle {
    close_on_accept: CloseOnAccept,
});

/// # A customizable dropdown view for selecting an item from a list.
///
/// The `Dropdown` struct provides several constructors, each offering different levels of
/// customization and ease of use:
///
/// - [`Dropdown::new_rw`]: The simplest constructor, ideal for quick setup with minimal customization.
///   It uses default views and assumes direct access to a signal that can be both read from and written to for driving the selection of an item.
///
/// - [`Dropdown::new`]: Similar to `new_rw`, but uses a read-only function for the active item, and requires that you manually provide an `on_accept` callback.
///
/// - [`Dropdown::custom`]: Offers full customization, letting you define custom view functions for
///   both the main display and list items. Uses a read-only function for the active item and requires that you manually provide an `on_accept` callback.
///
/// - The dropdown also has methods [`Dropdown::main_view`] and [`Dropdown::list_item_view`] that let you override the main view function and list item view function respectively.
///
/// Choose the constructor that best fits your needs based on the level of customization required.
///
/// ## Usage with Enums
///
/// A common scenario is populating a dropdown menu from an enum. The `widget-gallery` example does this.
///
/// The below example creates a dropdown with three items, one for each character in our `Character` enum.
///
/// The `strum` crate is handy for this use case. This example uses the `strum` crate to create an iterator for our `Character` enum.
///
/// First, define the enum and implement `Clone`, `strum::EnumIter`, and `Display` on it:
/// ```ignore
/// use strum::IntoEnumIterator;
///
/// #[derive(Clone, strum::EnumIter)]
/// enum Character {
///     Ori,
///     Naru,
///     Gumo,
/// }
///
/// impl std::fmt::Display for Character {
///     fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> Result<(), std::fmt::Error> {
///         match self {
///             Self::Ori => write!(f, "Ori"),
///             Self::Naru => write!(f, "Naru"),
///             Self::Gumo => write!(f, "Gumo"),
///         }
///     }
/// }
/// ```
///
/// Then, create a signal:
/// ```ignore
/// # use strum::IntoEnumIterator;
/// #
/// # #[derive(Clone, strum::EnumIter)]
/// # enum Character {
/// #     Ori,
/// #     Naru,
/// #     Gumo,
/// # }
/// #
/// # impl std::fmt::Display for Character {
/// #     fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> Result<(), std::fmt::Error> {
/// #         match self {
/// #             Self::Ori => write!(f, "Ori"),
/// #             Self::Naru => write!(f, "Naru"),
/// #             Self::Gumo => write!(f, "Gumo"),
/// #         }
/// #     }
/// # }
/// #
/// # use floem::reactive::RwSignal;
/// let selected = RwSignal::new(Character::Ori);
/// ```
///
/// Finally, create the dropdown using one of the available constructors, like [`Dropdown::new_rw`]:
///
/// ```ignore
/// # use strum::IntoEnumIterator;
/// #
/// # #[derive(Clone, strum::EnumIter)]
/// # enum Character {
/// #     Ori,
/// #     Naru,
/// #     Gumo,
/// # }
/// #
/// # impl std::fmt::Display for Character {
/// #     fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> Result<(), std::fmt::Error> {
/// #         match self {
/// #             Self::Ori => write!(f, "Ori"),
/// #             Self::Naru => write!(f, "Naru"),
/// #             Self::Gumo => write!(f, "Gumo"),
/// #         }
/// #     }
/// # }
/// #
/// # fn character_select() -> impl floem::IntoView {
/// #     use floem::{prelude::*, views::dropdown::Dropdown};
/// # let selected = RwSignal::new(Character::Ori);
/// Dropdown::new_rw(selected, Character::iter())
/// # }
/// ```
///
/// ## Styling
///
/// You can modify the behavior of the dropdown through the `CloseOnAccept` property.
/// If the property is set to `true`, the dropdown will automatically close when an item is selected.
/// If the property is set to `false`, the dropdown will not automatically close when an item is selected.
/// The default is `true`.
/// Styling Example:
/// ```ignore
/// # use floem::views::dropdown;
/// # use floem::views::empty;
/// # use floem::views::Decorators;
/// // root view
/// empty().style(|s| {
///     s.class(dropdown::DropdownClass, |s| {
///         s.set(dropdown::CloseOnAccept, false)
///     })
/// });
/// ```
pub struct Dropdown<T: 'static> {
    id: ViewId,
    current_value: T,
    active_item: Rc<dyn Fn() -> T>,
    options: Vec<T>,
    selected_index: Option<SelectedIndexFn<T>>,
    pointer_pressed: bool,
    main_view: ViewId,
    main_view_scope: Scope,
    main_fn: Box<ChildFn<T>>,
    list_view: ListViewFn<T>,
    list_item_fn: Rc<dyn Fn(T) -> AnyView>,
    list_style: Style,
    overlay: Option<(ViewId, PopupLifetime)>,
    closing_overlay: Rc<std::cell::Cell<Option<ViewId>>>,
    window_origin: Option<Point>,
    on_accept: Option<Rc<dyn Fn(T)>>,
    on_open: Option<Box<dyn Fn(bool)>>,
    style: DropdownStyle,
}

enum Message {
    OpenState(bool),
    ActiveElement(Box<dyn Any>),
    ListFocusLost(ViewId),
    DismissWithFocus(ViewId),
    ListSelect(ViewId, Box<dyn Any>),
}

impl<T: 'static + Clone> View for Dropdown<T> {
    fn id(&self) -> ViewId {
        self.id
    }

    fn debug_name(&self) -> std::borrow::Cow<'static, str> {
        "DropDown".into()
    }

    fn style_pass(&mut self, cx: &mut floem::context::StyleCx<'_>) {
        if self.style.read(cx) {
            cx.app_state_mut().request_paint(self.id);
        }
        self.list_style = Style::new().apply_classes_from_context(
            &[StyleClassRef {
                key: ScrollClass::key(),
            }],
            &cx.style(),
        );

        for child in self.id.children() {
            cx.style_view(child);
        }
    }

    fn compute_layout(
        &mut self,
        cx: &mut floem::context::ComputeLayoutCx,
    ) -> Option<Rect> {
        self.window_origin = Some(cx.window_origin());

        self.id
            .children()
            .into_iter()
            .filter(|child| !child.style_has_hidden())
            .filter_map(|child| cx.compute_view_layout(child))
            .reduce(|rect, child| rect.union(child))
    }

    fn update(
        &mut self,
        cx: &mut floem::context::UpdateCx,
        state: Box<dyn std::any::Any>,
    ) {
        if let Ok(state) = state.downcast::<Message>() {
            match *state {
                Message::OpenState(true) => self.open_dropdown(cx),
                Message::OpenState(false) => self.close_dropdown(),
                Message::ListFocusLost(id) if self.is_current_overlay(id) => {
                    self.close_dropdown()
                }
                Message::DismissWithFocus(id) if self.is_current_overlay(id) => {
                    self.close_dropdown();
                    self.id.request_focus();
                }
                Message::ListSelect(id, val) if self.is_current_overlay(id) => {
                    if let Ok(val) = val.downcast::<T>() {
                        self.accept_selection(*val);
                    }
                }
                Message::ActiveElement(val) => {
                    if let Ok(val) = val.downcast::<T>() {
                        let old_child_scope = self.main_view_scope;
                        let old_main_view = self.main_view;
                        let (main_view, main_view_scope) =
                            (self.main_fn)((*val).clone());
                        let main_view_id = main_view.id();
                        self.id.set_children([main_view]);
                        self.current_value = *val;
                        self.main_view = main_view_id;
                        self.main_view_scope = main_view_scope;

                        cx.app_state_mut().remove_view(old_main_view);
                        old_child_scope.dispose();
                        self.id.request_all();
                    }
                }
                _ => {}
            }
        }
    }

    fn event_before_children(
        &mut self,
        _cx: &mut floem::context::EventCx,
        event: &Event,
    ) -> EventPropagation {
        match event {
            Event::PointerDown(pointer) if pointer.button.is_primary() => {
                self.pointer_pressed = true;
                self.id.request_active();
                self.id.request_focus();
                return EventPropagation::Stop;
            }
            Event::PointerUp(pointer) if pointer.button.is_primary() => {
                let pressed = std::mem::take(&mut self.pointer_pressed);
                self.id.clear_active();
                if pressed
                    && self
                        .id
                        .get_size()
                        .is_some_and(|size| size.to_rect().contains(pointer.pos))
                {
                    self.swap_state();
                }
                return EventPropagation::Stop;
            }
            Event::KeyDown(key_event)
                if matches!(
                    key_event.key.logical_key,
                    Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Space)
                ) =>
            {
                self.swap_state();
                return EventPropagation::Stop;
            }
            _ => {}
        }

        EventPropagation::Continue
    }
}

impl<T: Clone> Dropdown<T> {
    /// Creates a default main view for the dropdown.
    ///
    /// This function generates a view that displays the given item as text,
    /// along with a chevron-down icon to indicate that it's a dropdown.
    /// Style the parts through [`DropdownLabelClass`] and
    /// [`DropdownChevronClass`] on the dropdown. The chevron inherits the
    /// foreground color unless its class overrides it. Use [`Self::main_view`]
    /// to replace the layout or icon entirely.
    pub fn default_main_view(item: T) -> AnyView
    where
        T: std::fmt::Display,
    {
        Self::main_display(item, || {
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12"><path d="M2.5 4.5 6 8l3.5-3.5" fill="none" stroke="currentColor" stroke-width="1.5"/></svg>"#.into()
        })
    }

    fn main_display(item: T, icon: impl Fn() -> String + 'static) -> AnyView
    where
        T: std::fmt::Display,
    {
        stack((
            text(item).class(DropdownLabelClass),
            svg(icon).class(DropdownChevronClass),
        ))
        .style(|s| s.items_center().gap(6.0).size_full().min_width(0.0))
        .into_any()
    }

    /// Creates a new customizable dropdown.
    ///
    /// You might want to use some of the simpler constructors like [`Dropdown::new`] or [`Dropdown::new_rw`].
    ///
    /// # Example
    /// ```ignore
    /// # use floem::{*, views::*, reactive::*};
    /// # use floem::views::dropdown::*;
    /// let active_item = RwSignal::new(3);
    ///
    /// Dropdown::custom(
    ///     move || active_item.get(),
    ///     |main_item| text(main_item).into_any(),
    ///     1..=5,
    ///     |list_item| text(list_item).into_any(),
    /// )
    /// .on_accept(move |item| active_item.set(item));
    /// ```
    ///
    /// This function provides full control over the dropdown's appearance and behavior
    /// by allowing custom view functions for both the main display and list items.
    ///
    /// # Arguments
    ///
    /// * `active_item` - A function that returns the currently selected item.
    ///
    /// * `main_view` - A function that takes a value of type `T` and returns an `AnyView`
    ///   to be used as the main dropdown display.
    ///
    /// * `iterator` - An iterator that provides the items to be displayed in the dropdown list.
    ///
    /// * `list_item_fn` - A function that takes a value of type `T` and returns an `AnyView`
    ///   to be used for each item in the dropdown list.
    pub fn custom<MF, I, LF, AIF>(
        active_item: AIF,
        main_view: MF,
        iterator: I,
        list_item_fn: LF,
    ) -> Dropdown<T>
    where
        MF: Fn(T) -> AnyView + 'static,
        I: IntoIterator<Item = T> + Clone + 'static,
        LF: Fn(T) -> AnyView + Clone + 'static,
        T: Clone + 'static,
        AIF: Fn() -> T + 'static,
    {
        let dropdown_id = ViewId::new();

        let list_item_fn = Rc::new(list_item_fn);
        let options: Vec<T> = iterator.clone().into_iter().collect();

        let list_view = Rc::new(
            move |list_item_fn: &dyn Fn(T) -> AnyView,
                  selected_index: PopupSelectionFn,
                  overlay: ViewId,
                  lifetime: PopupLifetime,
                  appearance: PopupAppearance,
                  popup_style: &Style| {
                let iterator = iterator.clone();
                let iter_clone = iterator.clone();
                let mut rows = Vec::new();
                let selection_background = popup_style
                    .clone()
                    .apply_class(ListItemClass)
                    .apply_selectors(&[StyleSelector::Selected])
                    .get(Background);
                let selection_color = match selection_background {
                    Some(Brush::Solid(color)) => Some(color),
                    _ => None,
                };
                let inner_list = list(iterator.into_iter().map(|value| {
                    let selected = value.clone();
                    let row = list_item_fn(value);
                    rows.push(row.id());
                    row.style(move |s| {
                        let selected = match (selection_color, appearance.open.get())
                        {
                            (Some(color), true) => color,
                            (None, true) => return s,
                            (color, false) => {
                                appearance.color(color.unwrap_or_else(|| {
                                    floem::peniko::Color::from_rgb8(212, 212, 212)
                                }))
                            }
                        };
                        // Explicitly cover Floem's focused and hovered selection styles.
                        s.selected(|s| {
                            s.background(selected).hover(|s| s.background(selected))
                        })
                    })
                    .on_click_stop(move |_| {
                        dropdown_id.update_state(Message::ListSelect(
                            overlay,
                            Box::new(selected.clone()),
                        ));
                    })
                }));
                let selection = inner_list.selection();
                track_popup_selection(selection, selected_index);
                let inner_list_id = inner_list.id();
                let inner_list = inner_list
                .on_accept(move |opt_idx| {
                    if let Some(idx) = opt_idx {
                        if let Some(val) = iter_clone.clone().into_iter().nth(idx) {
                            dropdown_id
                                .update_state(Message::ListSelect(overlay, Box::new(val)));
                        }
                    }
                })
                // Let the list grow to fit its rows. Floem clamps scrolling
                // against this child's layout height, even when rows overflow it.
                .style(|s| s.width_full())
                .keyboard_navigable()
                .on_event(EventListener::KeyDown, move |event| {
                    if lifetime.is_open() && matches!(event, Event::KeyDown(key) if key.key.logical_key == Key::Named(NamedKey::Escape)) {
                        crate::widgets::modal_focus::note_popup_escape();
                        dropdown_id.update_state(Message::DismissWithFocus(overlay));
                        EventPropagation::Stop
                    } else {
                        EventPropagation::Continue
                    }
                })
                .on_event_stop(EventListener::FocusLost, move |_| {
                    dropdown_id.update_state(Message::ListFocusLost(overlay));
                })
                .on_event_stop(EventListener::PointerMove, |_| {});
                let scroll = crate::widgets::sparrow_scroll(inner_list)
                    .scroll_to_view(move || {
                        selection.get().and_then(|index| rows.get(index).copied())
                    });
                (scroll.into_any(), inner_list_id)
            },
        );

        let active_item = Rc::new(active_item);
        let updater_active_item = active_item.clone();
        let initial = create_updater(
            move || updater_active_item(),
            move |new_state| {
                dropdown_id
                    .update_state(Message::ActiveElement(Box::new(new_state)));
            },
        );

        let main_fn = Box::new(as_child_of_current_scope(main_view));

        let (child, main_view_scope) = main_fn(initial.clone());
        let main_view = child.id();

        dropdown_id.set_children([child]);

        Self {
            id: dropdown_id,
            current_value: initial,
            active_item,
            options,
            selected_index: None,
            pointer_pressed: false,
            main_view,
            main_view_scope,
            main_fn,
            list_view,
            list_item_fn,
            list_style: Style::new(),
            overlay: None,
            closing_overlay: Rc::new(std::cell::Cell::new(None)),
            window_origin: None,
            on_accept: None,
            on_open: None,
            style: Default::default(),
        }
        .class(DropdownClass)
        .style(|s| {
            s.class(DropdownLabelClass, |s| {
                s.flex_grow(1.0_f32).min_width(0.0).text_ellipsis()
            })
            .class(DropdownChevronClass, |s| {
                s.size(12.0, 12.0).flex_shrink(0.0_f32)
            })
        })
    }

    /// Creates a new dropdown with a read-only function for the active item.
    ///
    /// # Example
    /// ```ignore
    /// # use floem::{*, views::*, reactive::*};
    /// # use floem::views::dropdown::*;
    /// let active_item = RwSignal::new(3);
    ///
    /// Dropdown::new(move || active_item.get(), 1..=5).on_accept(move |val| active_item.set(val));
    /// ```
    ///
    /// This function is a convenience wrapper around `Dropdown::new` that uses default views
    /// for the main and list items.
    ///
    /// See also [`Dropdown::new_rw`].
    ///
    /// # Arguments
    ///
    /// * `active_item` - A function that returns the currently selected item.
    ///
    /// * `iterator` - An iterator that provides the items to be displayed in the dropdown list.
    pub fn new<AIF, I>(active_item: AIF, iterator: I) -> Dropdown<T>
    where
        AIF: Fn() -> T + 'static,
        I: IntoIterator<Item = T> + Clone + 'static,
        T: Clone + PartialEq + std::fmt::Display + 'static,
    {
        Self::custom(active_item, Self::default_main_view, iterator, |v| {
            floem::views::text(v).into_any()
        })
        .selection_by(|option, active| option == active)
    }

    /// Creates a new dropdown with a read-write signal for the active item.
    ///
    /// # Example:
    /// ```ignore
    /// # use floem::{*, views::*, reactive::*};
    /// # use floem::{views::dropdown::*};
    /// let dropdown_active_item = RwSignal::new(3);
    ///
    /// Dropdown::new_rw(dropdown_active_item, 1..=5);
    /// ```
    ///
    /// This function is a convenience wrapper around `Dropdown::custom` that uses default views
    /// for the main and list items.
    ///
    /// # Arguments
    ///
    /// * `active_item` - A read-write signal representing the currently selected item.
    ///   It must implement `SignalGet<T>` and `SignalUpdate<T>`.
    ///
    /// * `iterator` - An iterator that provides the items to be displayed in the dropdown list.
    pub fn new_rw<AI, I>(active_item: AI, iterator: I) -> Dropdown<T>
    where
        AI: SignalGet<T> + SignalUpdate<T> + Copy + 'static,
        I: IntoIterator<Item = T> + Clone + 'static,
        T: Clone + PartialEq + std::fmt::Display + 'static,
    {
        Self::custom(
            move || active_item.get(),
            Self::default_main_view,
            iterator,
            |t| text(t).into_any(),
        )
        .selection_by(|option, active| option == active)
        .on_accept(move |nv| active_item.set(nv))
    }

    /// Overrides the main view for the dropdown.
    pub fn main_view(
        mut self,
        main_view: impl Fn(T) -> Box<dyn View> + 'static,
    ) -> Self {
        self.main_fn = Box::new(as_child_of_current_scope(main_view));
        let (child, main_view_scope) = (self.main_fn)(self.current_value.clone());
        let main_view = child.id();
        self.main_view_scope = main_view_scope;
        self.main_view = main_view;
        self.id.set_children([child]);
        self
    }

    /// Overrides the list view for each item in the dropdown list.
    pub fn list_item_view(
        mut self,
        list_item_fn: impl Fn(T) -> Box<dyn View> + 'static,
    ) -> Self {
        self.list_item_fn = Rc::new(list_item_fn);
        self
    }

    /// Sets how the active value is matched to an option when the popup opens.
    ///
    /// The callback should compare stable option identities, not display labels.
    pub fn selection_by(
        mut self,
        matches: impl Fn(&T, &T) -> bool + 'static,
    ) -> Self {
        self.selected_index = Some(Rc::new(move |active, options| {
            selected_option_index(options, active, |option, current| {
                matches(option, current)
            })
        }));
        self
    }

    /// Sets a reactive condition for showing or hiding the dropdown list.
    ///
    /// # Reactivity
    /// The `show` function will be re-run whenever any signal it depends on changes.
    pub fn show_list(self, show: impl Fn() -> bool + 'static) -> Self {
        let id = self.id();
        create_effect(move |_| {
            let state = show();
            id.update_state(Message::OpenState(state));
        });
        self
    }

    /// Adds a callback to run when an item is selected from the dropdown.
    ///
    /// Multiple callbacks run in registration order.
    pub fn on_accept(mut self, on_accept: impl Fn(T) + 'static) -> Self {
        self.on_accept = Some(append_accept_callback(
            self.on_accept.take(),
            Rc::new(on_accept),
        ));
        self
    }

    /// Sets a callback function to be called when the dropdown is opened.
    ///
    /// Only one `on_open` callback can be set at a time.
    pub fn on_open(mut self, on_open: impl Fn(bool) + 'static) -> Self {
        self.on_open = Some(Box::new(on_open));
        self
    }

    fn accept_selection(&mut self, value: T) {
        let close_on_accept = self.style.close_on_accept();
        commit_then_close(value, self.on_accept.clone(), || {
            if close_on_accept {
                self.close_dropdown();
                self.id.request_focus();
            }
        });
    }

    fn swap_state(&self) {
        if self.overlay.is_some() {
            self.id.update_state(Message::OpenState(false));
        } else {
            self.id.request_layout();
            self.id.update_state(Message::OpenState(true));
        }
    }

    fn open_dropdown(&mut self, cx: &mut floem::context::UpdateCx) {
        if self.overlay.is_none() {
            self.id.request_layout();
            cx.app_state_mut().compute_layout();
            if let Some(layout) = self.id.get_layout() {
                let list_style = self.resolved_list_style(layout.size.width as f64);
                let point = self.window_origin.unwrap_or_default()
                    + (0., layout.size.height as f64);
                self.create_overlay(point, list_style);

                if let Some(on_open) = &self.on_open {
                    on_open(true);
                }
            }
        }
    }

    fn close_dropdown(&mut self) {
        if let Some((id, lifetime)) = self.overlay.take() {
            self.closing_overlay.set(Some(id));
            lifetime.dismiss();
            if let Some(on_open) = &self.on_open {
                on_open(false);
            }
        }
    }

    fn is_current_overlay(&self, id: ViewId) -> bool {
        self.overlay
            .as_ref()
            .is_some_and(|(current, _)| *current == id)
    }

    fn resolved_list_style(&self, width: f64) -> Style {
        let style = self.list_style.clone();
        match style.get(Width) {
            PxPctAuto::Pct(pct) => style.width(width * pct / 100.0),
            _ => style,
        }
    }

    fn create_overlay(&mut self, point: Point, list_style: Style) {
        if let Some(closing) = self.closing_overlay.take() {
            remove_overlay(closing);
        }
        let list = self.list_view.clone();
        let list_item_fn = self.list_item_fn.clone();
        let active_item = self.active_item.clone();
        let options = self.options.clone();
        let selected_index = self.selected_index.clone();
        let active_index: PopupSelectionFn = Rc::new(move || {
            let active_value = active_item();
            selected_index
                .as_ref()
                .and_then(|selected_index| selected_index(&active_value, &options))
        });
        let dropdown_id = self.id;
        let mut root = self.id;
        while let Some(parent) = root.parent() {
            root = parent;
        }
        let size = root.get_size().unwrap_or_default();
        let frame_size = overlay_frame_size(size);
        let lifetime = PopupLifetime::default();
        let view_lifetime = lifetime.clone();
        let closing_overlay = self.closing_overlay.clone();
        let overlay = add_overlay(Point::ZERO, move |overlay| {
            let appearance = view_lifetime.mount(move || {
                if closing_overlay.get() == Some(overlay) {
                    closing_overlay.set(None);
                }
                remove_overlay(overlay);
            });
            let (menu, list_id) = list(
                &*list_item_fn,
                active_index,
                overlay,
                view_lifetime.clone(),
                appearance,
                &list_style,
            );
            let menu = menu
                .style(move |s| {
                    let border = list_style.get(BorderTopColor);
                    let text = list_style.get(TextColor);
                    let background = list_style.get(floem::style::Background);
                    let progress = appearance.progress.get();
                    let mut s = s
                        .apply(list_style.clone())
                        .absolute()
                        .inset_left(point.x)
                        .inset_top(point.y)
                        .z_index(401);
                    s = popup_scrollbar_style(s, appearance);
                    if progress < 1.0 {
                        if let Some(text) = text {
                            s = s.color(appearance.color(text));
                            if let Brush::Solid(border) = border {
                                s = s.border_color(appearance.border(border, text));
                            }
                        }
                        if let Some(Brush::Solid(background)) = background {
                            s = s.background(appearance.color(background));
                        }
                    }
                    s
                })
                .on_event_stop(EventListener::PointerDown, |_| {});
            if view_lifetime.is_open() {
                list_id.request_focus();
            }
            stack((
                empty()
                    .style(move |s| s.absolute().size(size.width, size.height))
                    .on_event_stop(EventListener::PointerDown, move |_| {
                        dropdown_id.update_state(Message::DismissWithFocus(overlay));
                    }),
                menu,
            ))
            .disabled(move || !appearance.open.get())
            .style(move |s| {
                s.size(frame_size.width, frame_size.height)
                    .z_index(400)
                    .apply_if(!appearance.open.get(), |s| s.pointer_events_none())
            })
        });
        self.overlay = Some((overlay, lifetime));
    }

    /// Sets the custom style properties of the `Dropdown`.
    pub fn dropdown_style(
        self,
        style: impl Fn(DropdownCustomStyle) -> DropdownCustomStyle + 'static,
    ) -> Self {
        self.custom_style(style)
    }
}

#[derive(Debug, Clone, Default)]
/// A struct that allows for easy custom styling of the `Dropdown` using the [`Dropdown::dropdown_style`] method or the [`Style::custom_style`](crate::style::CustomStylable::custom_style) method.
pub struct DropdownCustomStyle(Style);
impl From<DropdownCustomStyle> for Style {
    fn from(val: DropdownCustomStyle) -> Self {
        val.0
    }
}
impl From<Style> for DropdownCustomStyle {
    fn from(val: Style) -> Self {
        Self(val)
    }
}
impl CustomStyle for DropdownCustomStyle {
    type StyleClass = DropdownClass;
}

impl<T: Clone> CustomStylable<DropdownCustomStyle> for Dropdown<T> {
    type DV = Self;
}

impl DropdownCustomStyle {
    /// Creates a new `DropDownCustomStyle` with default values.
    pub fn new() -> Self {
        Self::default()
    }
    /// Sets the `CloseOnAccept` property for the dropdown, which determines whether the dropdown
    /// should automatically close when an item is selected. The default value is `true`.
    ///
    /// # Arguments
    /// * `close`: If set to `true`, the dropdown will close upon item selection. If `false`, it
    ///   will remain open after an item is selected.
    pub fn close_on_accept(mut self, close: bool) -> Self {
        self = Self(self.0.set(CloseOnAccept, close));
        self
    }
}

impl<T> Drop for Dropdown<T> {
    fn drop(&mut self) {
        if let Some((id, _)) = self.overlay.take() {
            remove_overlay(id)
        }
        if let Some(id) = self.closing_overlay.take() {
            remove_overlay(id)
        }
    }
}

/// Shared appearance for Sparrow dropdowns; callers supply values and layout.
pub fn dropdown<T>(
    value: RwSignal<T>,
    items: impl IntoIterator<Item = T> + Clone + 'static,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> Dropdown<T>
where
    T: Clone + PartialEq + std::fmt::Display + 'static,
{
    dropdown_with_label(value, items, config, |item| item.to_string(), |_| {})
}

/// Shared controlled dropdown with a caller-provided label and post-commit callback.
pub fn dropdown_with_label<T>(
    value: RwSignal<T>,
    items: impl IntoIterator<Item = T> + Clone + 'static,
    config: ReadSignal<Arc<SparrowConfig>>,
    display: impl Fn(&T) -> String + Clone + 'static,
    on_accept: impl Fn(T) + 'static,
) -> Dropdown<T>
where
    T: Clone + PartialEq + 'static,
{
    controlled_dropdown_with_label(
        move || value.get(),
        items,
        config,
        display,
        move |selected| {
            value.set(selected.clone());
            on_accept(selected);
        },
    )
}

/// Shared dropdown for a value that the caller commits through its own transaction.
pub(crate) fn controlled_dropdown_with_label<T>(
    active_item: impl Fn() -> T + 'static,
    items: impl IntoIterator<Item = T> + Clone + 'static,
    config: ReadSignal<Arc<SparrowConfig>>,
    display: impl Fn(&T) -> String + Clone + 'static,
    on_accept: impl Fn(T) + 'static,
) -> Dropdown<T>
where
    T: Clone + PartialEq + 'static,
{
    let items: Vec<T> = items.into_iter().collect();
    let list_height = (items.len() as f64 * 28.0 + 2.0).clamp(2.0, 240.0);
    let main_display = display.clone();
    let active_item = Rc::new(active_item);
    let trigger_item = active_item.clone();
    Dropdown::custom(
        move || trigger_item(),
        move |item| {
            Dropdown::<String>::main_display(main_display(&item), move || {
                config.get().ui_svg(SparrowIcons::PALETTE_MENU)
            })
        },
        items,
        move |item| {
            let label = display(&item);
            let active_item = active_item.clone();
            stack((
                container(
                    svg(move || config.get().ui_svg(SparrowIcons::CHECK)).style(
                        move |s| {
                            s.size(14.0, 14.0)
                                .color(
                                    config
                                        .get()
                                        .color(SparrowColor::SPARROW_ICON_ACTIVE),
                                )
                                .apply_if(active_item() != item, |s| s.hide())
                        },
                    ),
                )
                .style(|s| s.width(14.0).flex_shrink(0.0_f32)),
                text(label)
                    .style(|s| s.min_width(0.0).flex_grow(1.0_f32).text_ellipsis()),
            ))
            .style(move |s| {
                let config = config.get();
                s.height(28.0)
                    .width_full()
                    .padding_horiz(6.0)
                    .gap(6.0)
                    .items_center()
                    .hover(|s| {
                        s.background(
                            config.color(SparrowColor::PANEL_HOVERED_BACKGROUND),
                        )
                    })
                    .selected(|s| {
                        s.background(
                            config
                                .color(SparrowColor::SPARROW_TAB_ACTIVE_BACKGROUND),
                        )
                    })
            })
            .into_any()
        },
    )
    .selection_by(|option, active| option == active)
    .on_accept(on_accept)
    .style(move |s| {
        let config = config.get();
        let border = config.color(SparrowColor::SPARROW_BORDER);
        let foreground = config.color(SparrowColor::EDITOR_FOREGROUND);
        let background = config.color(SparrowColor::PANEL_BACKGROUND);
        s.height(28.0)
            .min_width(0.0)
            .padding_horiz(6.0)
            .border(1.0)
            .border_radius(4.0)
            .border_color(border)
            .color(foreground)
            .background(background)
            .focus(|s| s.border_color(config.color(SparrowColor::EDITOR_CARET)))
            .class(DropdownChevronClass, |s| {
                s.size(14.0, 14.0)
                    .color(config.color(SparrowColor::SPARROW_ICON_ACTIVE))
            })
            .class(ScrollClass, move |s| {
                s.width_pct(100.0)
                    .height(list_height)
                    .font_size(config.ui.font_size() as f32)
                    .font_family(config.ui.font_family.clone())
                    .max_height(240.0)
                    .color(foreground)
                    .background(background)
                    .border(1.0)
                    .border_color(border)
                    .border_radius(4.0)
                    .class(ListItemClass, |s| {
                        s.selected(|s| {
                            s.background(
                                config.color(
                                    SparrowColor::SPARROW_TAB_ACTIVE_BACKGROUND,
                                ),
                            )
                        })
                    })
                    .class(Handle, |s| {
                        s.background(config.color(SparrowColor::SPARROW_SCROLL_BAR))
                    })
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themed_dropdown_matches_the_last_persisted_value() {
        let config = Arc::new(SparrowConfig::load(
            &crate::workspace::SparrowWorkspace::default(),
            &[],
            &[],
        ));
        let config = floem::reactive::create_rw_signal(config).read_only();
        let saved = floem::reactive::create_rw_signal("A");
        let mut dropdown = controlled_dropdown_with_label(
            move || saved.get(),
            ["A", "B", "C"],
            config,
            |name| (*name).to_owned(),
            move |name| {
                if name != "B" {
                    saved.set(name);
                }
            },
        );

        dropdown.accept_selection("B");
        assert_eq!(saved.get_untracked(), "A");
        assert_eq!(dropdown.current_value, "A");
        let selected_index = dropdown.selected_index.clone().unwrap();
        assert_eq!(
            selected_index(&(dropdown.active_item)(), &dropdown.options),
            Some(0),
        );

        dropdown.accept_selection("C");
        assert_eq!(saved.get_untracked(), "C");
        assert_eq!(
            selected_index(&(dropdown.active_item)(), &dropdown.options),
            Some(2),
        );
    }

    #[test]
    fn rejected_selection_keeps_the_controlled_value() {
        let controlled = floem::reactive::create_rw_signal("A");
        let mut dropdown = Dropdown::new(move || controlled.get(), ["A", "B", "C"])
            .on_accept(move |value| {
                if value != "B" {
                    controlled.set(value);
                }
            });

        dropdown.accept_selection("B");
        assert_eq!(controlled.get_untracked(), "A");
        assert_eq!(dropdown.current_value, "A");
        assert_eq!(
            selected_option_index(
                &dropdown.options,
                &(dropdown.active_item)(),
                |a, b| a == b
            ),
            Some(0),
        );

        dropdown.accept_selection("C");
        assert_eq!(controlled.get_untracked(), "C");
        assert_eq!(
            selected_option_index(
                &dropdown.options,
                &(dropdown.active_item)(),
                |a, b| a == b
            ),
            Some(2),
        );
    }

    #[test]
    fn percentage_popup_width_resolves_again_after_resize() {
        let mut dropdown = Dropdown::new(|| "A", ["A", "B"]);
        dropdown.list_style = Style::new().width_pct(100.0);

        assert_eq!(
            dropdown.resolved_list_style(120.0).get(Width),
            PxPctAuto::Px(120.0)
        );
        assert_eq!(
            dropdown.resolved_list_style(210.0).get(Width),
            PxPctAuto::Px(210.0)
        );
        assert_eq!(dropdown.list_style.get(Width), PxPctAuto::Pct(100.0));
    }

    #[test]
    fn popup_selection_matches_controlled_value() {
        let options = ["A", "B", "C"];
        let active_value = "B";
        let popup = list(options.iter().map(|option| text(*option)));
        let active_index =
            selected_option_index(&options, &active_value, |option, active| {
                option == active
            });
        initialize_popup_selection(popup.selection(), active_index);

        assert_eq!(popup.selection().get_untracked(), Some(1));
        assert_eq!(
            options[popup.selection().get_untracked().unwrap()],
            active_value
        );
    }

    #[test]
    fn popup_reopen_uses_latest_controlled_value() {
        let options = ["A", "B", "C"];
        let active_value = floem::reactive::create_rw_signal("B");

        for (new_value, expected_index) in [("B", 1), ("C", 2)] {
            active_value.set(new_value);
            let current_value = active_value.get_untracked();
            let popup = list(options.iter().map(|option| text(*option)));
            let active_index =
                selected_option_index(&options, &current_value, |option, active| {
                    option == active
                });
            initialize_popup_selection(popup.selection(), active_index);

            assert_eq!(popup.selection().get_untracked(), Some(expected_index));
        }
    }

    #[test]
    fn open_popup_tracks_programmatic_value_changes() {
        let options = ["A", "B", "C"];
        let active_value = floem::reactive::create_rw_signal("B");
        let popup = list(options.iter().map(|option| text(*option)));
        let selection = popup.selection();
        let current_value = active_value;
        let selected_index: PopupSelectionFn = Rc::new(move || {
            let active = current_value.get();
            selected_option_index(&options, &active, |option, current| {
                option == current
            })
        });
        track_popup_selection(selection, selected_index);

        assert_eq!(selection.get_untracked(), Some(1));
        active_value.set("C");
        assert_eq!(selection.get_untracked(), Some(2));
    }

    #[test]
    fn popup_selection_uses_identity_when_labels_match() {
        #[derive(Clone)]
        struct OptionWithLabel {
            id: u8,
            label: &'static str,
        }

        impl PartialEq for OptionWithLabel {
            fn eq(&self, other: &Self) -> bool {
                self.id == other.id
            }
        }

        let options = [
            OptionWithLabel {
                id: 1,
                label: "Duplicate",
            },
            OptionWithLabel {
                id: 2,
                label: "Duplicate",
            },
        ];
        let active = OptionWithLabel {
            id: 2,
            label: "Duplicate",
        };

        let index = selected_option_index(&options, &active, |option, current| {
            option == current
        });

        assert_eq!(index, Some(1));
        assert_eq!(options[index.unwrap()].label, active.label);
    }

    #[test]
    fn selection_is_committed_before_popup_closes() {
        use std::cell::RefCell;

        let events = Rc::new(RefCell::new(Vec::new()));
        let committed = events.clone();
        let side_effect = events.clone();
        let closed = events.clone();
        let on_accept: Rc<dyn Fn(String)> = append_accept_callback(
            Some(Rc::new(move |_: String| {
                committed.borrow_mut().push("commit")
            })),
            Rc::new(move |_: String| side_effect.borrow_mut().push("side effect")),
        );

        commit_then_close("B".to_owned(), Some(on_accept), move || {
            closed.borrow_mut().push("close");
        });

        assert_eq!(*events.borrow(), ["commit", "side effect", "close"]);
    }

    #[test]
    fn overlay_frame_does_not_trigger_floem_paint_translation() {
        for window in [Size::new(1920.0, 1080.0), Size::new(960.0, 540.0)] {
            let frame = overlay_frame_size(window);
            // These are the boundary checks in Floem OverlayView::paint.
            assert!(frame.width <= window.width - 5.0);
            assert!(frame.height <= window.height - 5.0);
        }
    }

    #[test]
    fn overlay_frame_handles_tiny_windows() {
        assert_eq!(overlay_frame_size(Size::new(3.0, 4.0)), Size::ZERO);
    }
}
