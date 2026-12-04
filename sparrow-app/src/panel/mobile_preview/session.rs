//! Owns a single embedded Widget Previewer and its renderer.

use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc};

use crossbeam_channel::Sender;
use floem::{
    ext_event::create_signal_from_channel,
    reactive::{
        RwSignal, Scope, SignalGet, SignalUpdate, create_effect, create_rw_signal,
    },
};

use super::{
    frame::Frame,
    renderer::{self, Input, Update, Viewport},
    server,
};

#[derive(Clone)]
pub(super) struct Session {
    pub frame: RwSignal<Option<Arc<Frame>>>,
    pub status: RwSignal<String>,
    pub output: RwSignal<Vec<String>>,
    pub running: RwSignal<bool>,
    pub viewport: RwSignal<Viewport>,
    scope: Scope,
    run_scope: Rc<RefCell<Option<Scope>>>,
    engine: Rc<RefCell<Option<Sender<Input>>>>,
    server: Rc<RefCell<Option<Sender<()>>>>,
}

impl Session {
    pub fn new() -> Self {
        let session = Self {
            frame: create_rw_signal(None),
            status: create_rw_signal(String::new()),
            output: create_rw_signal(Vec::new()),
            running: create_rw_signal(false),
            viewport: create_rw_signal((400, 500)),
            scope: Scope::current(),
            run_scope: Default::default(),
            engine: Default::default(),
            server: Default::default(),
        };
        let resize = session.clone();
        create_effect(move |_| resize.send(Input::Configure(resize.viewport.get())));
        session
    }

    pub fn send(&self, input: Input) {
        if let Some(engine) = self.engine.borrow().as_ref() {
            let _ = engine.send(input);
        }
    }

    pub fn start(&self, flutter: PathBuf, root: PathBuf) {
        if self.running.get_untracked() {
            return;
        }
        self.output.set(Vec::new());
        self.status.set("Starting Flutter Widget Previewer…".into());
        self.running.set(true);
        let run_scope = self.scope.create_child();
        self.run_scope.replace(Some(run_scope));
        let (stop, events) = server::start(flutter, root);
        self.server.replace(Some(stop));
        let events = create_signal_from_channel(events);
        let session = self.clone();
        run_scope.create_effect(move |_| match events.get() {
            Some(server::Event::Ready(url)) => session.render(url, run_scope),
            Some(server::Event::Failed(error)) => session.stop_with_status(error),
            Some(server::Event::Output(line)) => session.output.update(|lines| {
                lines.push(line);
                if lines.len() > 150 {
                    lines.remove(0);
                }
            }),
            None => {}
        });
    }

    fn render(&self, url: String, run_scope: Scope) {
        self.status.set("Loading widget previews…".into());
        let (engine, frames) = renderer::start(url, self.viewport.get_untracked());
        self.engine.replace(Some(engine));
        let frames = create_signal_from_channel(frames);
        let session = self.clone();
        // A child of the server effect would be disposed by the next output line.
        run_scope.create_effect(move |_| match frames.get() {
            Some(Update::Frame(frame)) => {
                if session.frame.get_untracked().is_none() {
                    session.status.set(String::new());
                }
                session.frame.set(Some(frame));
            }
            Some(Update::Failed(error)) => session.stop_with_status(error),
            None => {}
        });
    }

    pub fn stop(&self) {
        self.stop_with_status("Preview stopped.".into());
    }

    fn stop_with_status(&self, message: String) {
        self.shutdown();
        self.running.set(false);
        self.frame.set(None);
        self.status.set(message);
    }

    pub fn shutdown(&self) {
        if let Some(scope) = self.run_scope.borrow_mut().take() {
            scope.dispose();
        }
        self.engine.borrow_mut().take();
        if let Some(stop) = self.server.borrow_mut().take() {
            let _ = stop.try_send(());
        }
    }
}
