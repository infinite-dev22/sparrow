//! Pointer and keyboard bridge for the embedded widget preview canvas.

use std::cell::Cell;

use floem::{
    View,
    event::{Event, EventListener, EventPropagation},
    keyboard::{Key, Modifiers, NamedKey},
    peniko::kurbo::Point,
    reactive::{SignalGet, SignalWith},
    views::{Decorators, canvas},
};

use super::{renderer::Input, session::Session};

fn position(
    session: &Session,
    id: floem::ViewId,
    point: Point,
) -> Option<(f64, f64)> {
    let size = id.get_size()?;
    if size.width <= 0.0 || size.height <= 0.0 {
        return None;
    }
    let (width, height) = session.viewport.get_untracked();
    Some((
        (point.x / size.width).clamp(0.0, 1.0) * f64::from(width),
        (point.y / size.height).clamp(0.0, 1.0) * f64::from(height),
    ))
}

pub(super) fn surface(session: Session) -> impl View {
    let frame = session.frame;
    let image = canvas(move |cx, size| {
        frame.with(|frame| {
            if let Some(frame) = frame {
                frame.paint(cx, size);
            }
        });
    });
    let id = image.id();
    let pressed = std::rc::Rc::new(Cell::new(false));
    let pointer = {
        let session = session.clone();
        move |kind, point, held| {
            if let Some((x, y)) = position(&session, id, point) {
                session.send(Input::Pointer(kind, x, y, held));
            }
        }
    };
    let down = pointer.clone();
    let motion = pointer.clone();
    let held = pressed.clone();
    let dragging = pressed.clone();
    let wheel = session.clone();
    image
        .style(move |s| {
            s.size_full()
                .min_size(0.0, 0.0)
                .apply_if(frame.with(Option::is_none), |s| s.hide())
        })
        .keyboard_navigable()
        .on_event(EventListener::PointerDown, move |event| {
            if let Event::PointerDown(event) = event
                && event.button.is_primary()
            {
                id.request_focus();
                id.request_active();
                held.set(true);
                down("mousePressed", event.pos, true);
                return EventPropagation::Stop;
            }
            EventPropagation::Continue
        })
        .on_event(EventListener::PointerMove, move |event| {
            if let Event::PointerMove(event) = event {
                motion("mouseMoved", event.pos, dragging.get());
            }
            EventPropagation::Continue
        })
        .on_event(EventListener::PointerUp, move |event| {
            if let Event::PointerUp(event) = event
                && pressed.replace(false)
            {
                pointer("mouseReleased", event.pos, false);
                return EventPropagation::Stop;
            }
            EventPropagation::Continue
        })
        .on_event(EventListener::PointerWheel, move |event| {
            if let Event::PointerWheel(event) = event
                && let Some((x, y)) = position(&wheel, id, event.pos)
            {
                wheel.send(Input::Wheel(x, y, event.delta.x, event.delta.y));
                return EventPropagation::Stop;
            }
            EventPropagation::Continue
        })
        .on_event(EventListener::KeyDown, move |event| {
            let Event::KeyDown(event) = event else {
                return EventPropagation::Continue;
            };
            match &event.key.logical_key {
                Key::Character(text)
                    if !event.modifiers.intersects(
                        Modifiers::ALT | Modifiers::CONTROL | Modifiers::META,
                    ) =>
                {
                    session.send(Input::Text(text.to_string()))
                }
                Key::Named(key) => {
                    let code = match key {
                        NamedKey::Enter => 13,
                        NamedKey::Backspace => 8,
                        NamedKey::Delete => 46,
                        NamedKey::ArrowLeft => 37,
                        NamedKey::ArrowUp => 38,
                        NamedKey::ArrowRight => 39,
                        NamedKey::ArrowDown => 40,
                        NamedKey::Home => 36,
                        NamedKey::End => 35,
                        _ => return EventPropagation::Continue,
                    };
                    session.send(Input::Key(format!("{key:?}"), code));
                }
                _ => return EventPropagation::Continue,
            }
            EventPropagation::Stop
        })
}
