use std::env;
use std::path::PathBuf;

use anyhow::{Context, Result};

pub fn home_dir() -> Result<PathBuf> {
    env::var_os("HOME")
        .map(PathBuf::from)
        .context("HOME is not set")
}

pub fn config_path() -> Result<PathBuf> {
    if let Some(dir) = env::var_os("XDG_CONFIG_HOME") {
        return Ok(PathBuf::from(dir).join("hudbar/config.toml"));
    }
    Ok(home_dir()?.join(".config/hudbar/config.toml"))
}

pub fn state_dir() -> Result<PathBuf> {
    if let Some(dir) = env::var_os("XDG_STATE_HOME") {
        return Ok(PathBuf::from(dir).join("hudbar"));
    }
    Ok(home_dir()?.join(".local/state/hudbar"))
}

pub fn position_path() -> Result<PathBuf> {
    Ok(state_dir()?.join("position.json"))
}

pub fn socket_path() -> PathBuf {
    if let Some(dir) = env::var_os("XDG_RUNTIME_DIR") {
        return PathBuf::from(dir).join("hudbar.sock");
    }
    let uid = unsafe { libc::getuid() };
    env::temp_dir().join(format!("hudbar-{uid}.sock"))
}

pub fn autostart_path() -> Result<PathBuf> {
    Ok(home_dir()?.join(".config/autostart/hudbar.desktop"))
}
