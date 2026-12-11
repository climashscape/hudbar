use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use anyhow::{bail, Context, Result};

use crate::paths;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Toggle,
    Show,
    Hide,
    Reload,
    Quit,
    Status,
}

impl Command {
    fn as_str(self) -> &'static str {
        match self {
            Self::Toggle => "toggle",
            Self::Show => "show",
            Self::Hide => "hide",
            Self::Reload => "reload",
            Self::Quit => "quit",
            Self::Status => "status",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "toggle" => Some(Self::Toggle),
            "show" => Some(Self::Show),
            "hide" => Some(Self::Hide),
            "reload" => Some(Self::Reload),
            "quit" => Some(Self::Quit),
            "status" => Some(Self::Status),
            _ => None,
        }
    }
}

pub fn send(command: Command) -> Result<String> {
    let path = paths::socket_path();
    let mut stream =
        UnixStream::connect(&path).with_context(|| format!("connect to {}", path.display()))?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    stream.write_all(command.as_str().as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()?;
    let mut reader = BufReader::new(stream);
    let mut response = String::new();
    reader.read_line(&mut response)?;
    if response.trim().is_empty() {
        bail!("empty response from hudbar");
    }
    Ok(response)
}

pub fn server(tx: Sender<Command>) -> Result<()> {
    let path = paths::socket_path();
    if path.exists() {
        if UnixStream::connect(&path).is_ok() {
            bail!("another hudbar instance is already running");
        }
        let _ = fs::remove_file(&path);
    }
    let listener = UnixListener::bind(&path).with_context(|| format!("bind {}", path.display()))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
        .with_context(|| format!("chmod {}", path.display()))?;
    thread::Builder::new()
        .name("hudbar-ipc".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let tx = tx.clone();
                thread::spawn(move || {
                    if let Err(error) = handle_client(stream, tx) {
                        log::debug!("ipc client failed: {error:#}");
                    }
                });
            }
        })
        .context("spawn IPC thread")?;
    Ok(())
}

fn handle_client(mut stream: UnixStream, tx: Sender<Command>) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut line = String::new();
    {
        let mut reader = BufReader::new(stream.try_clone()?);
        reader.read_line(&mut line)?;
    }
    let response = match Command::parse(&line) {
        Some(command) => {
            let sent = tx.send(command).is_ok();
            match command {
                Command::Status => format!(
                    "{{\"ok\":true,\"running\":true,\"pid\":{}}}\n",
                    std::process::id()
                ),
                _ if sent => "{\"ok\":true}\n".to_string(),
                _ => "{\"ok\":false,\"error\":\"ui is not running\"}\n".to_string(),
            }
        }
        None => "{\"ok\":false,\"error\":\"unknown command\"}\n".to_string(),
    };
    stream.write_all(response.as_bytes())?;
    stream.flush()?;
    Ok(())
}
