use std::path::PathBuf;
use std::process::Stdio;
use std::time::Instant;

use chrono::Utc;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::oneshot;

use super::{LaunchState, LogEvent, ServerMsg, ServerState, EVENT_LOG};
use crate::error::{AppError, Result};
use crate::instance::store::InstanceStore;
use crate::paths;

fn concise_args(args: &[String]) -> String {
    let sep = if cfg!(windows) { ';' } else { ':' };
    let mut out = Vec::new();
    let mut index = 0;
    while index < args.len() {
        if (args[index] == "-cp" || args[index] == "-classpath") && index + 1 < args.len() {
            let count = args[index + 1].split(sep).count();
            out.push("-cp".to_string());
            out.push(format!("<{count} jars>"));
            index += 2;
        } else if matches!(args[index].as_str(), "--accessToken" | "--session") && index + 1 < args.len()
        {
            // Never log the live Minecraft session token, even though it must be
            // passed to the game itself.
            out.push(args[index].clone());
            out.push("<redacted>".to_string());
            index += 2;
        } else {
            out.push(args[index].clone());
            index += 1;
        }
    }
    out.join(" ")
}

fn describe_exit(status: &std::process::ExitStatus) -> String {
    if let Some(code) = status.code() {
        return format!("Exited with code {code}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            let name = match signal {
                4 => "SIGILL",
                5 => "SIGTRAP",
                6 => "SIGABRT",
                7 | 10 => "SIGBUS",
                9 => "SIGKILL",
                11 => "SIGSEGV",
                _ => "signal",
            };
            return format!("Crashed ({name}, signal {signal})");
        }
    }
    "Exited".to_string()
}

fn emit_log(app: &AppHandle, id: &str, lines: Vec<String>) {
    if lines.is_empty() {
        return;
    }
    let _ = app.emit(
        EVENT_LOG,
        LogEvent {
            instance_id: id.to_string(),
            lines,
        },
    );
}

const LOG_FLUSH_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);
const LOG_BATCH_MAX: usize = 500;

async fn forward_lines<R>(app: AppHandle, id: String, reader: R)
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut lines = BufReader::new(reader).lines();
    let mut buffer: Vec<String> = Vec::new();
    let mut ticker = tokio::time::interval(LOG_FLUSH_INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            line = lines.next_line() => match line {
                Ok(Some(line)) => {
                    buffer.push(line);
                    if buffer.len() >= LOG_BATCH_MAX {
                        emit_log(&app, &id, std::mem::take(&mut buffer));
                    }
                }
                _ => break,
            },
            _ = ticker.tick(), if !buffer.is_empty() => {
                emit_log(&app, &id, std::mem::take(&mut buffer));
            }
        }
    }
    emit_log(&app, &id, buffer);
}

fn emit_status(app: &AppHandle, id: &str, state: &str, message: Option<String>) {
    let _ = app.emit(
        super::EVENT_STATUS,
        super::StatusEvent {
            instance_id: id.to_string(),
            state: state.to_string(),
            message,
        },
    );
}

/// Strip inherited `DYLD_*` overrides from a command. In dev, `cargo run` sets
/// `DYLD_FALLBACK_LIBRARY_PATH` to Rust build dirs; inheriting it in the game
/// process breaks macOS OpenGL loading (GL dispatch LOAD_ERROR -> SIGABRT).
fn strip_dyld(cmd: &mut tokio::process::Command) {
    for (key, _) in std::env::vars() {
        if key.starts_with("DYLD_") {
            cmd.env_remove(key);
        }
    }
}

/// Add the elapsed session time to an instance's total playtime and stamp
/// `last_played`. No-op if the instance was deleted while running.
fn record_playtime(app: &AppHandle, instance_id: &str, started: Instant) {
    let elapsed = started.elapsed().as_secs();
    let store = app.state::<InstanceStore>();
    if let Some(mut instance) = store.get(instance_id) {
        instance.total_playtime_seconds += elapsed;
        instance.last_played = Some(Utc::now());
        let _ = store.save(app, &instance);
    }
}

pub fn spawn_and_monitor(
    app: AppHandle,
    java: PathBuf,
    args: Vec<String>,
    game_dir: PathBuf,
    instance_id: String,
) -> Result<()> {
    eprintln!(
        "[launch] {} {}\n[launch] cwd: {}",
        java.display(),
        concise_args(&args),
        game_dir.display()
    );

    // Capture the child's stderr to a file so native crashes (which bypass our
    // line-buffered reader) are preserved for diagnosis.
    let stderr_path = paths::instance_dir(&app, &instance_id)?.join("launch-stderr.log");
    let stderr_file = std::fs::File::create(&stderr_path)?;

    let mut cmd = tokio::process::Command::new(&java);
    cmd.args(&args)
        .current_dir(&game_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::from(stderr_file));
    strip_dyld(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|error| {
            let hint = if cfg!(target_os = "macos") {
                " (older Minecraft versions need Rosetta 2 on Apple Silicon — install it with: softwareupdate --install-rosetta --agree-to-license)"
            } else {
                ""
            };
            AppError::Other(format!("failed to start Java process: {error}{hint}"))
        })?;

    emit_status(&app, &instance_id, "running", None);

    if let Some(stdout) = child.stdout.take() {
        tokio::spawn(forward_lines(app.clone(), instance_id.clone(), stdout));
    }

    let (kill_tx, kill_rx) = oneshot::channel::<()>();
    app.state::<LaunchState>().register(instance_id.clone(), kill_tx);

    let started = Instant::now();
    tokio::spawn(async move {
        let exit_message = tokio::select! {
            status = child.wait() => match status {
                Ok(status) => describe_exit(&status),
                Err(error) => format!("Process error: {error}"),
            },
            _ = kill_rx => {
                let _ = child.start_kill();
                let _ = child.wait().await;
                "Stopped".to_string()
            }
        };

        eprintln!("[launch] instance {instance_id} {exit_message}");

        if let Ok(stderr_text) = std::fs::read_to_string(&stderr_path) {
            let lines: Vec<&str> = stderr_text
                .lines()
                .filter(|line| !line.trim().is_empty())
                .collect();
            if !lines.is_empty() {
                // Keep the last chunk to avoid flooding the UI on huge dumps.
                let start = lines.len().saturating_sub(200);
                let tail = lines[start..].iter().map(|line| line.to_string()).collect();
                emit_log(&app, &instance_id, tail);
            }
        }

        record_playtime(&app, &instance_id, started);

        app.state::<LaunchState>().unregister(&instance_id);
        emit_status(&app, &instance_id, "exited", Some(exit_message));
    });

    Ok(())
}

pub fn spawn_server(
    app: AppHandle,
    java: PathBuf,
    args: Vec<String>,
    run_dir: PathBuf,
    instance_id: String,
) -> Result<()> {
    eprintln!(
        "[server] {} {}\n[server] cwd: {}",
        java.display(),
        concise_args(&args),
        run_dir.display()
    );

    let mut cmd = tokio::process::Command::new(&java);
    cmd.args(&args)
        .current_dir(&run_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    strip_dyld(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|error| AppError::Other(format!("failed to start server process: {error}")))?;

    emit_status(&app, &instance_id, "running", None);

    for pipe in [child.stdout.take().map(Pipe::Out), child.stderr.take().map(Pipe::Err)]
        .into_iter()
        .flatten()
    {
        let (app, id) = (app.clone(), instance_id.clone());
        match pipe {
            Pipe::Out(stdout) => tokio::spawn(forward_lines(app, id, stdout)),
            Pipe::Err(stderr) => tokio::spawn(forward_lines(app, id, stderr)),
        };
    }

    let mut stdin = child.stdin.take();

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<ServerMsg>();
    app.state::<ServerState>().register(instance_id.clone(), tx);

    let started = Instant::now();
    tokio::spawn(async move {
        let exit_message = loop {
            tokio::select! {
                status = child.wait() => {
                    break match status {
                        Ok(status) => describe_exit(&status),
                        Err(error) => format!("Process error: {error}"),
                    };
                }
                msg = rx.recv() => {
                    match msg {
                        Some(ServerMsg::Line(line)) => {
                            if let Some(stdin_handle) = stdin.as_mut() {
                                let _ = stdin_handle.write_all(format!("{line}\n").as_bytes()).await;
                                let _ = stdin_handle.flush().await;
                            }
                        }
                        Some(ServerMsg::Stop) => {
                            if let Some(stdin_handle) = stdin.as_mut() {
                                let _ = stdin_handle.write_all(b"stop\n").await;
                                let _ = stdin_handle.flush().await;
                            }
                            // Let the server shut itself down; child.wait() above
                            // resolves once it exits.
                        }
                        None => {
                            let _ = child.start_kill();
                            let _ = child.wait().await;
                            break "Stopped".to_string();
                        }
                    }
                }
            }
        };

        eprintln!("[server] instance {instance_id} {exit_message}");

        record_playtime(&app, &instance_id, started);

        app.state::<ServerState>().unregister(&instance_id);
        emit_status(&app, &instance_id, "exited", Some(exit_message));
    });

    Ok(())
}

enum Pipe {
    Out(tokio::process::ChildStdout),
    Err(tokio::process::ChildStderr),
}
