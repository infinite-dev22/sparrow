//! Opt-in local UI automation for deterministic development and QA runs.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashSet},
    io::{BufRead, BufReader, Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use floem::{
    ViewId,
    ext_event::create_signal_from_channel,
    reactive::{SignalGet, create_effect},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_REQUEST_BYTES: usize = 64 * 1024;
const MAX_TYPED_TEXT_BYTES: usize = 16 * 1024;
const MAX_CLOCK_ADVANCE_MS: u64 = 10 * 60 * 1000;
const UI_RESPONSE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    DumpTree,
    Click { view_id: String },
    Hover { view_id: String, hovered: bool },
    Type { view_id: String, text: String },
    AdvanceClock { time_ms: u64 },
    CapturePng { path: PathBuf },
}

#[derive(Clone, Debug, Deserialize)]
struct Request {
    request_id: u64,
    #[serde(flatten)]
    command: Command,
}

#[derive(Debug, Serialize)]
struct Response {
    request_id: u64,
    ok: bool,
    result: Option<Value>,
    error: Option<String>,
}

impl Response {
    fn ok(request_id: u64, result: Value) -> Self {
        Self {
            request_id,
            ok: true,
            result: Some(result),
            error: None,
        }
    }

    fn error(request_id: u64, error: impl Into<String>) -> Self {
        Self {
            request_id,
            ok: false,
            result: None,
            error: Some(error.into()),
        }
    }
}

#[allow(dead_code)]
#[derive(Debug)]
pub(crate) enum UiAction {
    Click,
    Hover(bool),
    Type(String),
}

type ActionHandler = Box<dyn FnMut(UiAction) -> Result<Value, String>>;
type ClockHandler = Box<dyn FnMut(u64) -> Result<Value, String>>;
type CaptureHandler = Box<dyn FnMut(&Path) -> Result<Value, String>>;

struct SemanticView {
    role: String,
    text: Option<String>,
    states: BTreeMap<String, bool>,
    action: Option<ActionHandler>,
}

#[derive(Default)]
struct Registry {
    roots: Vec<ViewId>,
    views: BTreeMap<String, SemanticView>,
    advance_clock: Option<ClockHandler>,
    capture_png: Option<CaptureHandler>,
}

#[derive(Debug, Serialize)]
struct ViewSnapshot {
    view_id: String,
    parent_id: Option<String>,
    role: Option<String>,
    text: Option<String>,
    bounds: Bounds,
    states: BTreeMap<String, bool>,
    hidden: bool,
    children: Vec<ViewSnapshot>,
}

#[derive(Debug, Serialize)]
struct Bounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Clone)]
struct Envelope {
    request: Request,
    reply: SyncSender<Response>,
}

thread_local! {
    static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default());
    static BRIDGE_STARTED: RefCell<bool> = const { RefCell::new(false) };
}

static REQUEST_RECEIVER: OnceLock<Mutex<Option<Receiver<Envelope>>>> =
    OnceLock::new();

pub(crate) struct UiAutomationServer {
    socket_path: PathBuf,
    stopping: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for UiAutomationServer {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        let _ = std::fs::remove_file(&self.socket_path);
    }
}

pub(crate) fn start(socket_path: PathBuf) -> anyhow::Result<UiAutomationServer> {
    let receiver_slot = REQUEST_RECEIVER.get_or_init(|| Mutex::new(None));
    let mut receiver = receiver_slot
        .lock()
        .expect("automation receiver lock poisoned");
    anyhow::ensure!(receiver.is_none(), "UI automation is already running");
    ensure_private_socket_parent(&socket_path)?;
    anyhow::ensure!(
        !socket_path.exists(),
        "automation socket path already exists"
    );
    let listener = UnixListener::bind(&socket_path)?;
    if let Err(error) = std::fs::set_permissions(
        &socket_path,
        std::fs::Permissions::from_mode(0o600),
    ) {
        let _ = std::fs::remove_file(&socket_path);
        return Err(error.into());
    }
    if let Err(error) = listener.set_nonblocking(true) {
        let _ = std::fs::remove_file(&socket_path);
        return Err(error.into());
    }

    let (request_tx, request_rx) = mpsc::channel();
    *receiver = Some(request_rx);

    let stopping = Arc::new(AtomicBool::new(false));
    let worker_stopping = stopping.clone();
    let worker = thread::Builder::new()
        .name("SparrowUiAutomation".to_owned())
        .spawn(move || serve(listener, request_tx, worker_stopping));
    let worker = match worker {
        Ok(worker) => worker,
        Err(error) => {
            receiver.take();
            let _ = std::fs::remove_file(&socket_path);
            return Err(error.into());
        }
    };
    drop(receiver);

    eprintln!("SPARROW_UI_AUTOMATION_SOCKET={}", socket_path.display());
    Ok(UiAutomationServer {
        socket_path,
        stopping,
        worker: Some(worker),
    })
}

fn ensure_private_socket_parent(socket_path: &Path) -> anyhow::Result<()> {
    let parent = socket_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let metadata = std::fs::symlink_metadata(parent)?;
    anyhow::ensure!(
        metadata.file_type().is_dir(),
        "automation socket parent must be a directory, not a symlink"
    );
    anyhow::ensure!(
        metadata.permissions().mode() & 0o077 == 0,
        "automation socket parent must be private (mode 0700)"
    );
    Ok(())
}

fn serve(
    listener: UnixListener,
    request_tx: mpsc::Sender<Envelope>,
    stopping: Arc<AtomicBool>,
) {
    while !stopping.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _)) => serve_client(stream, &request_tx),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => {
                tracing::warn!(?error, "UI automation socket accept failed");
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

fn serve_client(mut stream: UnixStream, request_tx: &mpsc::Sender<Envelope>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(UI_RESPONSE_TIMEOUT));
    let mut line = String::new();
    let read = match BufReader::new(&stream)
        .take((MAX_REQUEST_BYTES + 1) as u64)
        .read_line(&mut line)
    {
        Ok(read) => read,
        Err(_) => return,
    };
    if read == 0 {
        return;
    }
    if read > MAX_REQUEST_BYTES {
        write_response(
            &mut stream,
            Response::error(0, "request exceeds 64 KiB limit"),
        );
        return;
    }

    let request = match serde_json::from_str::<Request>(&line) {
        Ok(request) => request,
        Err(error) => {
            write_response(
                &mut stream,
                Response::error(0, format!("invalid request: {error}")),
            );
            return;
        }
    };
    match &request.command {
        Command::Type { text, .. } if text.len() > MAX_TYPED_TEXT_BYTES => {
            write_response(
                &mut stream,
                Response::error(
                    request.request_id,
                    "typed text exceeds 16 KiB limit",
                ),
            );
            return;
        }
        Command::AdvanceClock { time_ms } if *time_ms > MAX_CLOCK_ADVANCE_MS => {
            write_response(
                &mut stream,
                Response::error(
                    request.request_id,
                    "clock advance exceeds 10 minute limit",
                ),
            );
            return;
        }
        _ => {}
    }

    let request_id = request.request_id;
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    if request_tx
        .send(Envelope {
            request,
            reply: reply_tx,
        })
        .is_err()
    {
        write_response(
            &mut stream,
            Response::error(request_id, "UI automation is not attached to a window"),
        );
        return;
    }
    let response = reply_rx
        .recv_timeout(UI_RESPONSE_TIMEOUT)
        .unwrap_or_else(|_| {
            Response::error(request_id, "timed out waiting for the UI thread")
        });
    write_response(&mut stream, response);
}

fn write_response(stream: &mut UnixStream, response: Response) {
    if let Ok(json) = serde_json::to_string(&response) {
        let _ = writeln!(stream, "{json}");
    }
}

pub(crate) fn attach_view(root: ViewId) {
    REGISTRY.with(|registry| {
        let mut registry = registry.borrow_mut();
        if !registry.roots.contains(&root) {
            registry.roots.push(root);
        }
    });
    let _ = register_view(root, "application", Some("Sparrow".to_owned()));

    let should_attach = BRIDGE_STARTED.with(|started| {
        let mut started = started.borrow_mut();
        if *started {
            false
        } else {
            *started = true;
            true
        }
    });
    if !should_attach {
        return;
    }

    let receiver = REQUEST_RECEIVER
        .get_or_init(|| Mutex::new(None))
        .lock()
        .expect("automation receiver lock poisoned")
        .take();
    let Some(receiver) = receiver else { return };
    let requests = create_signal_from_channel(receiver);
    create_effect(move |_| {
        if let Some(envelope) = requests.get() {
            let response = REGISTRY.with(|registry| {
                dispatch(&mut registry.borrow_mut(), envelope.request)
            });
            let _ = envelope.reply.send(response);
        }
    });
}

pub(crate) fn register_view(
    id: ViewId,
    role: impl Into<String>,
    text: Option<String>,
) -> Result<(), String> {
    let id = view_id(id);
    REGISTRY.with(|registry| {
        let mut registry = registry.borrow_mut();
        if registry.views.contains_key(&id) {
            return Err(format!("view id {id} is already registered"));
        }
        registry.views.insert(
            id,
            SemanticView {
                role: role.into(),
                text,
                states: BTreeMap::new(),
                action: None,
            },
        );
        Ok(())
    })
}

#[allow(dead_code)]
pub(crate) fn register_action(
    id: ViewId,
    action: impl FnMut(UiAction) -> Result<Value, String> + 'static,
) -> Result<(), String> {
    let id = view_id(id);
    REGISTRY.with(|registry| {
        let mut registry = registry.borrow_mut();
        let view = registry
            .views
            .get_mut(&id)
            .ok_or_else(|| format!("view id {id} is not registered"))?;
        view.action = Some(Box::new(action));
        Ok(())
    })
}

#[allow(dead_code)]
pub(crate) fn register_state(id: ViewId, name: impl Into<String>, value: bool) {
    let id = view_id(id);
    REGISTRY.with(|registry| {
        if let Some(view) = registry.borrow_mut().views.get_mut(&id) {
            view.states.insert(name.into(), value);
        }
    });
}

#[allow(dead_code)]
pub(crate) fn register_clock_handler(
    action: impl FnMut(u64) -> Result<Value, String> + 'static,
) {
    REGISTRY.with(|registry| {
        registry.borrow_mut().advance_clock = Some(Box::new(action))
    });
}

#[allow(dead_code)]
pub(crate) fn register_capture_handler(
    action: impl FnMut(&Path) -> Result<Value, String> + 'static,
) {
    REGISTRY
        .with(|registry| registry.borrow_mut().capture_png = Some(Box::new(action)));
}

fn dispatch(registry: &mut Registry, request: Request) -> Response {
    let request_id = request.request_id;
    let result = match request.command {
        Command::DumpTree => Ok(Value::Array(
            snapshot_tree(registry)
                .into_iter()
                .map(|node| serde_json::to_value(node).unwrap_or(Value::Null))
                .collect(),
        )),
        Command::Click { view_id } => {
            dispatch_action(registry, &view_id, UiAction::Click)
        }
        Command::Hover { view_id, hovered } => {
            dispatch_action(registry, &view_id, UiAction::Hover(hovered))
        }
        Command::Type { view_id, text } => {
            dispatch_action(registry, &view_id, UiAction::Type(text))
        }
        Command::AdvanceClock { time_ms } => registry
            .advance_clock
            .as_mut()
            .ok_or_else(|| {
                "no deterministic animation clock is registered".to_owned()
            })
            .and_then(|action| action(time_ms)),
        Command::CapturePng { path } => safe_capture_path(&path).and_then(|path| {
            registry
                .capture_png
                .as_mut()
                .ok_or_else(|| {
                    "no PNG frame capture handler is registered".to_owned()
                })
                .and_then(|action| action(&path))
        }),
    };
    match result {
        Ok(result) => Response::ok(request_id, result),
        Err(error) => Response::error(request_id, error),
    }
}

fn dispatch_action(
    registry: &mut Registry,
    id: &str,
    action: UiAction,
) -> Result<Value, String> {
    let view = registry
        .views
        .get_mut(id)
        .ok_or_else(|| format!("view id {id} is not registered"))?;
    let handler = view
        .action
        .as_mut()
        .ok_or_else(|| format!("view id {id} has no automation action"))?;
    handler(action)
}

fn safe_capture_path(path: &Path) -> Result<PathBuf, String> {
    let mut components = path.components();
    let in_output_directory = matches!(components.next(), Some(std::path::Component::Normal(name)) if name == "target")
        && matches!(components.next(), Some(std::path::Component::Normal(name)) if name == "ui-automation");
    let has_file_name =
        matches!(components.next(), Some(std::path::Component::Normal(_)))
            && components.next().is_none();
    if !in_output_directory || !has_file_name {
        return Err(
            "capture path must be a single filename under target/ui-automation"
                .to_owned(),
        );
    }
    Ok(path.to_path_buf())
}

fn snapshot_tree(registry: &mut Registry) -> Vec<ViewSnapshot> {
    let mut seen = HashSet::new();
    let roots = registry.roots.clone();
    let snapshots = roots
        .into_iter()
        .map(|root| snapshot_view(root, None, registry, &mut seen))
        .collect();
    registry.views.retain(|id, _| seen.contains(id));
    snapshots
}

fn snapshot_view(
    id: ViewId,
    parent_id: Option<String>,
    registry: &Registry,
    seen: &mut HashSet<String>,
) -> ViewSnapshot {
    let id_string = view_id(id);
    seen.insert(id_string.clone());
    let rect = id.layout_rect();
    let semantic = registry.views.get(&id_string);
    let children = id
        .children()
        .into_iter()
        .map(|child| snapshot_view(child, Some(id_string.clone()), registry, seen))
        .collect();
    ViewSnapshot {
        view_id: id_string,
        parent_id,
        role: semantic.map(|view| view.role.clone()),
        text: semantic.and_then(|view| view.text.clone()),
        bounds: Bounds {
            x: rect.x0,
            y: rect.y0,
            width: rect.width(),
            height: rect.height(),
        },
        states: semantic.map(|view| view.states.clone()).unwrap_or_default(),
        hidden: id.is_hidden_recursive(),
        children,
    }
}

fn view_id(id: ViewId) -> String {
    format!("{id:?}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    fn request(json: &str) -> Result<Request, serde_json::Error> {
        serde_json::from_str(json)
    }

    #[test]
    fn parses_supported_commands_and_rejects_unknown_fields() {
        assert!(matches!(
            request(r#"{"request_id":7,"op":"dump_tree"}"#)
                .unwrap()
                .command,
            Command::DumpTree
        ));
        assert!(matches!(
            request(
                r#"{"request_id":8,"op":"hover","view_id":"v1","hovered":true}"#
            )
            .unwrap()
            .command,
            Command::Hover { hovered: true, .. }
        ));
        assert!(
            request(r#"{"request_id":9,"op":"click","view_id":"v1","extra":1}"#)
                .is_err()
        );
    }

    #[test]
    fn registry_dispatches_only_registered_actions() {
        let mut registry = Registry::default();
        let called = Rc::new(Cell::new(false));
        let called_by_action = called.clone();
        registry.views.insert(
            "button-1".to_owned(),
            SemanticView {
                role: "button".to_owned(),
                text: Some("Continue".to_owned()),
                states: BTreeMap::new(),
                action: Some(Box::new(move |action| {
                    assert!(matches!(action, UiAction::Click));
                    called_by_action.set(true);
                    Ok(Value::Null)
                })),
            },
        );
        let response = dispatch(
            &mut registry,
            Request {
                request_id: 1,
                command: Command::Click {
                    view_id: "button-1".to_owned(),
                },
            },
        );
        assert!(response.ok);
        assert!(called.get());
        assert!(
            !dispatch(
                &mut registry,
                Request {
                    request_id: 2,
                    command: Command::Click {
                        view_id: "unknown".to_owned()
                    },
                }
            )
            .ok
        );
    }

    #[test]
    fn local_transport_routes_a_request_and_writes_its_response() {
        let (server_stream, mut client_stream) = UnixStream::pair().unwrap();
        let (request_tx, request_rx) = mpsc::channel();
        let server = thread::spawn(move || serve_client(server_stream, &request_tx));

        client_stream
            .write_all(b"{\"request_id\":23,\"op\":\"dump_tree\"}\n")
            .unwrap();
        let envelope = request_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(envelope.request.request_id, 23);
        assert!(matches!(envelope.request.command, Command::DumpTree));
        envelope
            .reply
            .send(Response::ok(23, serde_json::json!({"ready": true})))
            .unwrap();

        let mut response = String::new();
        BufReader::new(client_stream)
            .read_line(&mut response)
            .unwrap();
        assert!(response.contains(r#""request_id":23"#));
        assert!(response.contains(r#""ready":true"#));
        server.join().unwrap();
    }

    #[test]
    fn local_transport_rejects_oversized_requests() {
        let (server_stream, mut client_stream) = UnixStream::pair().unwrap();
        let (request_tx, _request_rx) = mpsc::channel();
        let server = thread::spawn(move || serve_client(server_stream, &request_tx));

        client_stream
            .write_all(&vec![b'x'; MAX_REQUEST_BYTES + 1])
            .unwrap();
        let mut response = String::new();
        BufReader::new(client_stream)
            .read_line(&mut response)
            .unwrap();
        assert!(response.contains("request exceeds 64 KiB limit"));
        server.join().unwrap();
    }

    #[test]
    fn capture_path_rejects_absolute_and_parent_paths() {
        assert!(
            safe_capture_path(Path::new("target/ui-automation/frame.png")).is_ok()
        );
        assert!(safe_capture_path(Path::new("../outside.png")).is_err());
        assert!(safe_capture_path(Path::new("/tmp/outside.png")).is_err());
        assert!(
            safe_capture_path(Path::new("target/ui-automation/../outside.png"))
                .is_err()
        );
        assert!(
            safe_capture_path(Path::new("target/ui-automation/nested/frame.png"))
                .is_err()
        );
    }
}
