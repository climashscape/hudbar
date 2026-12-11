mod config;
mod format;
mod hotkey;
mod ipc;
mod model;
mod paths;
mod sampler;
mod ui;
mod util;
mod validate;

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};

use crate::config::Config;
use crate::ipc::Command;
use crate::sampler::Sampler;

#[derive(Parser)]
#[command(name = "hudbar", version, about = "A lightweight resource usage bar")]
struct Cli {
    /// Path to the configuration file.
    #[arg(long, global = true, value_name = "PATH")]
    config: Option<PathBuf>,

    /// Enable debug logging.
    #[arg(short, long, global = true)]
    verbose: bool,

    #[command(subcommand)]
    command: Option<CliCommand>,
}

#[derive(Subcommand)]
enum CliCommand {
    /// Toggle the running bar.
    Toggle,
    /// Show the running bar.
    Show,
    /// Hide the running bar.
    Hide,
    /// Reload the running bar's configuration.
    Reload,
    /// Stop the running bar.
    Quit,
    /// Ask the running bar for its status.
    Status,
    /// Print one sample and exit.
    Once {
        #[arg(long)]
        json: bool,
    },
    /// Stream samples as text or JSON lines.
    Watch {
        #[arg(long)]
        json: bool,
        #[arg(long, value_name = "MS")]
        interval: Option<u64>,
        #[arg(long, value_name = "N")]
        count: Option<usize>,
    },
    /// List physical disks, their temperatures and the system disk.
    Disks,
    /// Show per-interface throughput and the interface used by "auto".
    Net {
        #[arg(long, default_value_t = 1000, value_name = "MS")]
        interval: u64,
    },
    /// Compare readings with nvidia-smi, top, free and sensors.
    Validate {
        #[arg(long, default_value_t = 30, value_name = "SECONDS")]
        duration: u64,
        #[arg(long)]
        json: bool,
    },
    /// Install an XDG autostart entry for the current binary.
    InstallAutostart,
    /// Remove the XDG autostart entry.
    UninstallAutostart,
    /// Print the embedded default configuration.
    PrintDefaultConfig,
    /// Forget a dragged position and return to the configured anchor.
    ResetPosition,
}

fn main() {
    let cli = Cli::parse();
    init_logging(cli.verbose);
    if let Err(error) = run(cli) {
        eprintln!("hudbar: {error:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        None => run_ui(cli.config),
        Some(CliCommand::Toggle) => send(Command::Toggle),
        Some(CliCommand::Show) => send(Command::Show),
        Some(CliCommand::Hide) => send(Command::Hide),
        Some(CliCommand::Reload) => send(Command::Reload),
        Some(CliCommand::Quit) => send(Command::Quit),
        Some(CliCommand::Status) => send(Command::Status),
        Some(CliCommand::Once { json }) => once(cli.config, json),
        Some(CliCommand::Watch {
            json,
            interval,
            count,
        }) => watch(cli.config, json, interval, count),
        Some(CliCommand::Disks) => disks(),
        Some(CliCommand::Net { interval }) => net(cli.config, interval),
        Some(CliCommand::Validate { duration, json }) => validate(cli.config, duration, json),
        Some(CliCommand::InstallAutostart) => install_autostart(),
        Some(CliCommand::UninstallAutostart) => uninstall_autostart(),
        Some(CliCommand::PrintDefaultConfig) => {
            print!("{}", config::DEFAULT_CONFIG);
            Ok(())
        }
        Some(CliCommand::ResetPosition) => reset_position(),
    }
}

fn run_ui(config_path: Option<PathBuf>) -> Result<()> {
    let (config, path) = Config::load(config_path)?;
    let (tx, rx) = std::sync::mpsc::channel();
    if let Err(error) = ipc::server(tx.clone()) {
        if ipc::send(Command::Show).is_ok() {
            println!("hudbar is already running");
            return Ok(());
        }
        return Err(error);
    }
    match hotkey::Hotkey::parse(&config.general.hotkey) {
        Ok(hotkey) => {
            if let Err(error) = hotkey::spawn(hotkey, tx.clone()) {
                log::warn!("could not start global hotkey: {error:#}");
            }
        }
        Err(error) => log::warn!(
            "invalid hotkey {:?}: {error:#}; use `hudbar toggle` instead",
            config.general.hotkey
        ),
    }
    ui::run(config, path, rx)
}

fn send(command: Command) -> Result<()> {
    let response = ipc::send(command)?;
    print!("{response}");
    Ok(())
}

fn once(config_path: Option<PathBuf>, json: bool) -> Result<()> {
    let (config, _) = Config::load(config_path)?;
    let mut sampler = Sampler::new(&config.general);
    let _ = sampler.sample();
    thread::sleep(Duration::from_millis(600));
    let snapshot = sampler.sample();
    if json {
        println!("{}", serde_json::to_string_pretty(&snapshot.to_json())?);
    } else {
        println!("{}", format::bar_line(&config.slots, &snapshot));
    }
    Ok(())
}

fn watch(
    config_path: Option<PathBuf>,
    json: bool,
    interval: Option<u64>,
    count: Option<usize>,
) -> Result<()> {
    let (config, _) = Config::load(config_path)?;
    let interval = interval
        .unwrap_or(config.general.interval_ms)
        .clamp(200, 10_000);
    let mut sampler = Sampler::new(&config.general);
    let _ = sampler.sample();
    thread::sleep(Duration::from_millis(interval.min(1000)));
    let mut emitted = 0usize;
    loop {
        if count == Some(emitted) {
            break;
        }
        let snapshot = sampler.sample();
        if json {
            println!("{}", serde_json::to_string(&snapshot.to_json())?);
        } else {
            println!("{}", format::bar_line(&config.slots, &snapshot));
        }
        std::io::stdout().flush()?;
        emitted += 1;
        thread::sleep(Duration::from_millis(interval));
    }
    Ok(())
}

fn disks() -> Result<()> {
    let disks = sampler::disk::list();
    if disks.is_empty() {
        println!("no physical disks found");
        return Ok(());
    }
    println!("{:<10}  {:<32}  {:>6}  ROLE", "NAME", "MODEL", "TEMP");
    for disk in disks {
        let temp = disk
            .temp_c
            .map(|temp| format!("{temp:.0}°C"))
            .unwrap_or_else(|| "—".to_string());
        println!(
            "{:<10}  {:<32}  {:>6}  {}",
            disk.name,
            disk.model,
            temp,
            if disk.is_system { "system" } else { "" }
        );
    }
    Ok(())
}

fn net(config_path: Option<PathBuf>, interval_ms: u64) -> Result<()> {
    let (config, _) = Config::load(config_path)?;
    let interval = Duration::from_millis(interval_ms.clamp(200, 10_000));
    let rates = sampler::net::interface_rates(interval);
    let selected = sampler::net::resolve_interface(&config.general.network_interface);
    println!(
        "network_interface = {} (selected: {})",
        config.general.network_interface,
        selected.as_deref().unwrap_or("—")
    );
    println!(
        " {:<11}  {:<8}  {:>10}  {:>10}",
        "INTERFACE", "STATE", "RX", "TX"
    );
    for rate in rates {
        let marker = if selected.as_deref() == Some(rate.name.as_str()) {
            "*"
        } else {
            " "
        };
        println!(
            "{marker}{:<11}  {:<8}  {:>10}  {:>10}",
            rate.name,
            rate.state,
            format::rate(rate.rx_bytes_per_sec),
            format::rate(rate.tx_bytes_per_sec)
        );
    }
    Ok(())
}

fn validate(config_path: Option<PathBuf>, duration: u64, json: bool) -> Result<()> {
    let (config, _) = Config::load(config_path)?;
    let report = validate::run(&config, duration)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        validate::print_report(&report);
    }
    if !report.ok() {
        bail!("validation tolerances were exceeded");
    }
    Ok(())
}

fn install_autostart() -> Result<()> {
    let installed = paths::home_dir()?.join(".local/bin/hudbar");
    let executable_path = if installed.is_file() {
        installed
    } else {
        std::env::current_exe().context("resolve current executable")?
    };
    let executable = escape_exec(&executable_path.to_string_lossy());
    let path = paths::autostart_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    let content = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Hudbar\n\
         Comment=Lightweight resource usage bar\n\
         Exec={executable}\n\
         Icon=hudbar\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n"
    );
    fs::write(&path, content).with_context(|| format!("write {}", path.display()))?;
    println!("installed {}", path.display());
    Ok(())
}

fn uninstall_autostart() -> Result<()> {
    let path = paths::autostart_path()?;
    match fs::remove_file(&path) {
        Ok(()) => println!("removed {}", path.display()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            println!("not installed: {}", path.display());
        }
        Err(error) => return Err(error).with_context(|| format!("remove {}", path.display())),
    }
    Ok(())
}

fn reset_position() -> Result<()> {
    let path = paths::position_path()?;
    match fs::remove_file(&path) {
        Ok(()) => println!("removed {}", path.display()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            println!("no saved position");
        }
        Err(error) => return Err(error).with_context(|| format!("remove {}", path.display())),
    }
    Ok(())
}

fn escape_exec(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn init_logging(verbose: bool) {
    let default = if verbose { "debug" } else { "warn" };
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(default)).init();
}
