//! Owns Flutter's Widget Previewer subprocess.
use std::{
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use serde_json::Value;

#[derive(Clone)]
pub(super) enum Event {
    Ready(String),
    Output(String),
    Failed(String),
}

pub(super) fn start(
    flutter: PathBuf,
    root: PathBuf,
) -> (
    crossbeam_channel::Sender<()>,
    std::sync::mpsc::Receiver<Event>,
) {
    let (stop, cancelled) = crossbeam_channel::bounded(1);
    let (output, events) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if let Err(error) = run(&flutter, &root, cancelled, &output) {
            let _ = output.send(Event::Failed(error));
        }
    });
    (stop, events)
}

fn run(
    flutter: &Path,
    root: &Path,
    cancelled: crossbeam_channel::Receiver<()>,
    output: &std::sync::mpsc::Sender<Event>,
) -> Result<(), String> {
    let mut command = Command::new(flutter);
    let child = group(&mut command)
        .args(["widget-preview", "start", "--web-server", "--machine"])
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            format!("Could not start Flutter Widget Previewer. {error}")
        })?;
    let mut process = Managed(child);
    let (lines, log) = crossbeam_channel::unbounded();
    for stream in [
        Box::new(process.0.stdout.take().unwrap()) as Box<dyn std::io::Read + Send>,
        Box::new(process.0.stderr.take().unwrap()),
    ] {
        let lines = lines.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                if lines.send(line).is_err() {
                    break;
                }
            }
        });
    }
    drop(lines);

    let mut ready = false;
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        crossbeam_channel::select! {
            recv(cancelled) -> _ => return Ok(()),
            recv(log) -> line => {
                let line = line.map_err(|_| "Flutter Widget Previewer exited. See Flutter output for details.")?;
                if !ready && let Some(url) = launch_url(&line) {
                    output.send(Event::Ready(url)).map_err(|error| error.to_string())?;
                    ready = true;
                }
                for message in output_messages(&line) {
                    output.send(Event::Output(message.chars().take(2000).collect()))
                        .map_err(|error| error.to_string())?;
                }
            }
            default(Duration::from_millis(150)) => {}
        }
        if !ready && Instant::now() >= deadline {
            return Err("Flutter Widget Previewer did not become ready. See Flutter output for details.".into());
        }
    }
}

fn output_messages(line: &str) -> Vec<String> {
    if let Ok(events) = serde_json::from_str::<Vec<Value>>(line) {
        return events
            .iter()
            .filter_map(|event| {
                let params = &event["params"];
                params["message"]
                    .as_str()
                    .or_else(|| params["error"].as_str())
                    .map(str::to_owned)
            })
            .collect();
    }
    if line.trim().is_empty() {
        Vec::new()
    } else {
        vec![line.to_owned()]
    }
}

fn launch_url(line: &str) -> Option<String> {
    let values: Vec<Value> = serde_json::from_str(line.trim()).ok()?;
    let raw = values.iter().find_map(|value| {
        let event = value["event"].as_str()?;
        matches!(
            event,
            "app.webLaunchUrl"
                | "widget_preview.app.webLaunchUrl"
                | "widget_preview.started"
        )
        .then(|| value["params"]["url"].as_str())
        .flatten()
    })?;
    let url = url::Url::parse(raw).ok()?;
    if url.scheme() != "http" {
        return None;
    }
    match url.host_str()? {
        "localhost" | "127.0.0.1" | "[::1]" => Some(url.into()),
        _ => None,
    }
}

pub(super) fn group(command: &mut Command) -> &mut Command {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}

pub(super) fn stop(child: &mut Child) {
    #[cfg(unix)]
    let command = (
        "kill",
        vec![
            "-TERM".to_owned(),
            "--".to_owned(),
            format!("-{}", child.id()),
        ],
    );
    #[cfg(windows)]
    let command = (
        "taskkill",
        vec![
            "/PID".to_owned(),
            child.id().to_string(),
            "/T".to_owned(),
            "/F".to_owned(),
        ],
    );
    #[cfg(any(unix, windows))]
    let _ = Command::new(command.0)
        .args(command.1)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();
}

struct Managed(Child);
impl Drop for Managed {
    fn drop(&mut self) {
        stop(&mut self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_loopback_flutter_preview_urls() {
        assert_eq!(launch_url(r#"[{"event":"widget_preview.app.webLaunchUrl","params":{"url":"http://127.0.0.1:7500"}}]"#).as_deref(),
            Some("http://127.0.0.1:7500/"));
        assert!(launch_url(r#"[{"event":"widget_preview.started","params":{"url":"http://example.com:7500"}}]"#).is_none());
    }

    #[test]
    fn flutter_output_displays_messages_without_protocol_envelopes() {
        assert_eq!(
            output_messages(
                r#"[{"event":"widget_preview.logMessage","params":{"level":"status","message":"Building previews"}}]"#
            ),
            ["Building previews"]
        );
        assert!(
            output_messages(
                r#"[{"event":"widget_preview.initializing","params":{"pid":123}}]"#
            )
            .is_empty()
        );
        assert_eq!(output_messages("A Flutter error"), ["A Flutter error"]);
    }

    #[cfg(unix)]
    #[test]
    fn widget_previewer_uses_widget_command_and_stops() {
        use std::os::unix::fs::PermissionsExt;
        let project = tempfile::tempdir().unwrap();
        let flutter = project.path().join("flutter");
        std::fs::write(&flutter, r#"#!/bin/sh
[ "$*" = "widget-preview start --web-server --machine" ] || exit 1
printf '%s\n' '[{"event":"widget_preview.started","params":{"url":"http://127.0.0.1:7500"}}]'
while :; do sleep 1; done
"#).unwrap();
        std::fs::set_permissions(&flutter, std::fs::Permissions::from_mode(0o700))
            .unwrap();
        let (stop, events) = start(flutter, project.path().into());
        assert!(matches!(
            events.recv_timeout(Duration::from_secs(5)),
            Ok(Event::Ready(_))
        ));
        stop.send(()).unwrap();
        while events.recv_timeout(Duration::from_secs(5)).is_ok() {}
        assert!(matches!(
            events.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        ));
    }
}
