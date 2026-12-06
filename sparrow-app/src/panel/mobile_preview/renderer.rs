//! A windowless rendering process. Sparrow paints and owns the interactive surface.
use std::{
    io::ErrorKind,
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use base64::Engine as _;
use crossbeam_channel::{Receiver, Sender};
use serde_json::{Value, json};
use tungstenite::{Message, WebSocket, stream::MaybeTlsStream};

use super::frame::Frame;

pub(super) type Viewport = (u32, u32);

const CDP_POLL_INTERVAL: Duration = Duration::from_millis(200);
const CDP_COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
const CDP_PAGE_LOAD_TIMEOUT: Duration = Duration::from_secs(30);
const PREVIEW_BOOTSTRAP_WINDOW: Duration = Duration::from_secs(90);

pub(super) enum Input {
    Configure(Viewport),
    Pointer(&'static str, f64, f64, bool),
    Wheel(f64, f64, f64, f64),
    Text(String),
    Key(String, u32),
}

pub(super) struct Engine {
    input: Sender<Input>,
    cancelled: Arc<AtomicBool>,
}

impl Engine {
    pub(super) fn send(&self, input: Input) {
        let _ = self.input.send(input);
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone)]
pub(super) enum Update {
    Frame(Arc<Frame>),
    Failed(String),
}

struct Process {
    child: Child,
    _profile: tempfile::TempDir,
}
impl Drop for Process {
    fn drop(&mut self) {
        super::server::stop(&mut self.child);
    }
}

type Socket = WebSocket<MaybeTlsStream<std::net::TcpStream>>;

fn connect(value: &Value, cancelled: Arc<AtomicBool>) -> Result<Cdp, String> {
    let endpoint = value["webSocketDebuggerUrl"]
        .as_str()
        .ok_or("The preview page did not expose a connection.")?;
    let (mut socket, _) =
        tungstenite::connect(endpoint).map_err(|error| error.to_string())?;
    let MaybeTlsStream::Plain(stream) = socket.get_mut() else {
        return Err("The preview renderer did not expose a local socket.".into());
    };
    stream
        .set_read_timeout(Some(CDP_POLL_INTERVAL))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(CDP_POLL_INTERVAL))
        .map_err(|e| e.to_string())?;
    Ok(Cdp {
        socket,
        id: 0,
        cancelled,
    })
}

fn open(cancelled: Arc<AtomicBool>) -> Result<(Process, Cdp), String> {
    let browser = [
        "chromium",
        "chromium-browser",
        "google-chrome",
        "google-chrome-stable",
        "chrome",
        "msedge",
    ]
    .iter()
    .find_map(|name| crate::dart::sdk::find_in_path(name))
    .or_else(|| {
        [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
        ]
        .iter()
        .map(std::path::PathBuf::from)
        .find(|p| p.is_file())
    })
    .ok_or(
        "Install Chrome, Chromium or Edge to use the headless preview renderer.",
    )?;
    let profile = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut command = Command::new(browser);
    let child = super::server::group(&mut command)
        .arg(format!("--user-data-dir={}", profile.path().display()))
        .args([
            "--remote-debugging-address=127.0.0.1",
            "--remote-debugging-port=0",
            "--no-first-run",
            "--no-default-browser-check",
        ])
        .args([
            "--headless",
            "--disable-background-timer-throttling",
            "about:blank",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut preview = Process {
        child,
        _profile: profile,
    };
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .map_err(|e| e.to_string())?;
    let start = Instant::now();

    while start.elapsed() < Duration::from_secs(12) {
        if cancelled.load(Ordering::Relaxed) {
            return Err("Preview stopped.".into());
        }
        if let Ok(port) = std::fs::read_to_string(
            preview._profile.path().join("DevToolsActivePort"),
        ) {
            if let Some(port) =
                port.lines().next().and_then(|p| p.parse::<u16>().ok())
            {
                let base = format!("http://127.0.0.1:{port}");
                if let Ok(response) = client.get(format!("{base}/json/list")).send()
                    && let Ok(tabs) = response.json::<Vec<Value>>()
                    && let Some(page) = tabs.iter().find(|tab| tab["type"] == "page")
                {
                    let cdp = connect(page, cancelled)?;
                    return Ok((preview, cdp));
                }
            }
        }
        if preview
            .child
            .try_wait()
            .map_err(|e| e.to_string())?
            .is_some()
        {
            return Err("The preview renderer exited before it was ready.".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("The preview renderer did not expose a viewport connection.".into())
}

pub(super) fn start(
    url: String,
    viewport: Viewport,
) -> (Engine, std::sync::mpsc::Receiver<Update>) {
    let (input, rx) = crossbeam_channel::unbounded();
    let (updates, output) = std::sync::mpsc::sync_channel(2);
    let cancelled = Arc::new(AtomicBool::new(false));
    let stop = cancelled.clone();
    std::thread::spawn(move || {
        if let Err(error) = render(rx, &updates, url, viewport, stop.clone())
            && !stop.load(Ordering::Relaxed)
        {
            let _ = updates.send(Update::Failed(error));
        }
    });
    (Engine { input, cancelled }, output)
}

fn render(
    rx: Receiver<Input>,
    updates: &std::sync::mpsc::SyncSender<Update>,
    url: String,
    mut viewport: Viewport,
    cancelled: Arc<AtomicBool>,
) -> Result<(), String> {
    let (_browser, mut cdp) = open(cancelled)?;
    cdp.configure(viewport)?;
    cdp.navigate(&url)?;
    cdp.call("Page.bringToFront", json!({}))?;
    let mut next = Instant::now();
    let startup_until = next + PREVIEW_BOOTSTRAP_WINDOW;
    let mut previous = Vec::new();
    loop {
        let timeout = next.saturating_duration_since(Instant::now());
        match rx.recv_timeout(timeout) {
            Ok(Input::Configure(new)) => {
                viewport = new;
                cdp.configure(viewport)?;
            }
            Ok(Input::Pointer(kind, x, y, pressed)) => {
                cdp.pointer(kind, x, y, pressed)?;
            }
            Ok(Input::Wheel(x, y, dx, dy)) => {
                cdp.call(
                    "Input.dispatchMouseEvent",
                    json!({"type":"mouseWheel","x":x,"y":y,"deltaX":dx,"deltaY":dy}),
                )?;
            }
            Ok(Input::Text(text)) => {
                cdp.call("Input.insertText", json!({"text":text}))?;
            }
            Ok(Input::Key(key, code)) => {
                for kind in ["keyDown", "keyUp"] {
                    cdp.call(
                        "Input.dispatchKeyEvent",
                        json!({"type":kind,"key":key,"windowsVirtualKeyCode":code}),
                    )?;
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return Ok(()),
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
        }
        if Instant::now() >= next {
            // Flutter's Web bootstrap can briefly stall Chrome after it has painted loading frames.
            let timeout = if Instant::now() < startup_until {
                CDP_PAGE_LOAD_TIMEOUT
            } else {
                CDP_COMMAND_TIMEOUT
            };
            let bytes = cdp.capture(viewport, timeout)?;
            if bytes != previous {
                let pixels = image::load_from_memory_with_format(
                    &bytes,
                    image::ImageFormat::Jpeg,
                )
                .map_err(|error| format!("Could not decode preview frame: {error}"))?
                .into_rgba8();
                let frame = Arc::new(Frame::new(pixels));
                match updates.try_send(Update::Frame(frame)) {
                    Ok(()) => previous = bytes,
                    Err(std::sync::mpsc::TrySendError::Full(_)) => {}
                    Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                        return Ok(());
                    }
                }
            }
            next = Instant::now() + Duration::from_millis(90);
        }
    }
}

struct Cdp {
    socket: Socket,
    id: u64,
    cancelled: Arc<AtomicBool>,
}

impl Cdp {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.call_with_timeout(method, params, CDP_COMMAND_TIMEOUT)
    }

    fn call_with_timeout(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        if self.cancelled.load(Ordering::Relaxed) {
            return Err("Preview stopped.".into());
        }
        self.id += 1;
        let until = Instant::now() + timeout;
        self.socket
            .send(Message::Text(
                json!({"id":self.id,"method":method,"params":params})
                    .to_string()
                    .into(),
            ))
            .map_err(|e| format!("{method}: {e}"))?;
        while Instant::now() < until {
            if self.cancelled.load(Ordering::Relaxed) {
                return Err("Preview stopped.".into());
            }
            // Keep reading the original reply. Resending CDP commands can replay input.
            let message = match self.socket.read() {
                Ok(message) => message,
                Err(tungstenite::Error::Io(error))
                    if matches!(
                        error.kind(),
                        ErrorKind::WouldBlock
                            | ErrorKind::TimedOut
                            | ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                Err(error) => return Err(format!("{method}: {error}")),
            };
            if let Ok(text) = message.into_text()
                && let Ok(reply) = serde_json::from_str::<Value>(&text)
                && reply["id"].as_u64() == Some(self.id)
            {
                return if let Some(error) = reply.get("error") {
                    Err(format!("{method}: {error}"))
                } else {
                    Ok(reply["result"].clone())
                };
            }
        }
        Err(format!("{method} timed out."))
    }

    fn navigate(&mut self, url: &str) -> Result<(), String> {
        let url = url::Url::parse(url).map_err(|e| e.to_string())?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err("Enter an HTTP or HTTPS preview URL.".into());
        }
        let result = self.call_with_timeout(
            "Page.navigate",
            json!({"url":url.as_str()}),
            CDP_PAGE_LOAD_TIMEOUT,
        )?;
        if let Some(error) = result["errorText"].as_str() {
            return Err(error.into());
        }
        Ok(())
    }

    fn pointer(
        &mut self,
        kind: &str,
        x: f64,
        y: f64,
        pressed: bool,
    ) -> Result<(), String> {
        let moving = kind == "mouseMoved";
        self.call(
            "Input.dispatchMouseEvent",
            json!({
                "type":kind,"x":x,"y":y,"button":if moving {"none"} else {"left"},
                "buttons":u8::from(pressed),"clickCount":if moving {0} else {1}
            }),
        )?;
        Ok(())
    }

    fn configure(&mut self, (width, height): Viewport) -> Result<(), String> {
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width":width,"height":height,"deviceScaleFactor":1,"mobile":false
            }),
        )?;
        Ok(())
    }

    fn capture_page(
        &mut self,
        parameters: Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match self.call_with_timeout(
                "Page.captureScreenshot",
                parameters.clone(),
                timeout,
            ) {
                Err(error)
                    if error.contains("Not attached to an active page")
                        && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(40));
                }
                result => return result,
            }
        }
    }

    fn capture(
        &mut self,
        viewport: Viewport,
        timeout: Duration,
    ) -> Result<Vec<u8>, String> {
        let (width, height) = viewport;
        let scale = (900.0 / f64::from(width.max(height))).min(1.0);
        let result = self.capture_page(json!({
            "format":"jpeg","quality":82,"fromSurface":true,"captureBeyondViewport":false,
            "clip":{"x":0,"y":0,"width":width,"height":height,"scale":scale}
        }), timeout)?;
        base64::engine::general_purpose::STANDARD
            .decode(
                result["data"]
                    .as_str()
                    .ok_or("The preview renderer returned no image.")?,
            )
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_the_original_reply_through_socket_timeouts_and_cancels_promptly() {
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("ws://{}", listener.local_addr().unwrap());
        let (second_request, second_received) = crossbeam_channel::bounded(1);
        let (finish, wait_for_client) = crossbeam_channel::bounded(1);
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut socket = tungstenite::accept(stream).unwrap();
            let request: Value =
                serde_json::from_str(&socket.read().unwrap().into_text().unwrap())
                    .unwrap();
            std::thread::sleep(CDP_POLL_INTERVAL * 3);
            for reply in [
                json!({"id":0,"result":{"ignored":true}}),
                json!({"id":request["id"],"result":{"received":true}}),
            ] {
                socket
                    .send(Message::Text(reply.to_string().into()))
                    .unwrap();
            }
            let request: Value =
                serde_json::from_str(&socket.read().unwrap().into_text().unwrap())
                    .unwrap();
            assert_eq!(request["id"], 2);
            second_request.send(()).unwrap();
            wait_for_client.recv().unwrap();
        });
        let cancelled = Arc::new(AtomicBool::new(false));
        let mut cdp =
            connect(&json!({"webSocketDebuggerUrl":endpoint}), cancelled.clone())
                .unwrap();
        assert_eq!(
            cdp.call("Page.navigate", json!({})).unwrap()["received"],
            true
        );
        let stop = std::thread::spawn(move || {
            second_received.recv().unwrap();
            cancelled.store(true, Ordering::Relaxed);
        });
        let started = Instant::now();
        assert_eq!(
            cdp.call("Page.navigate", json!({})).unwrap_err(),
            "Preview stopped."
        );
        assert!(started.elapsed() < Duration::from_secs(2));
        finish.send(()).unwrap();
        stop.join().unwrap();
        server.join().unwrap();
    }

    #[test]
    #[ignore = "requires Chromium and a local socket"]
    fn renders_a_resizable_desktop_preview_surface() {
        let (_browser, mut cdp) = open(Arc::default()).unwrap();
        for viewport in [(640, 420), (360, 500)] {
            cdp.configure(viewport).unwrap();
            cdp.call(
                "Page.navigate",
                json!({"url":"data:text/html,<button style='width:100px;height:100px' onclick='this.textContent=1'>0</button>"}),
            )
            .unwrap();
            let frame = cdp.capture(viewport, CDP_COMMAND_TIMEOUT).unwrap();
            let image = image::load_from_memory_with_format(
                &frame,
                image::ImageFormat::Jpeg,
            )
            .unwrap();
            assert_eq!((image.width(), image.height()), viewport);
            cdp.pointer("mousePressed", 40.0, 40.0, true).unwrap();
            cdp.pointer("mouseReleased", 40.0, 40.0, false).unwrap();
            let value = cdp
                .call(
                    "Runtime.evaluate",
                    json!({
                        "expression": "document.querySelector('button').textContent",
                        "returnByValue": true
                    }),
                )
                .unwrap();
            assert_eq!(value["result"]["value"], "1");
        }
    }
}
