mod config;
mod ddc;
mod platform;
mod service;
mod usb;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::fs;
use std::path::PathBuf;
use tracing::{debug, error, info};
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(
    name = "mykvm",
    version,
    about = "Software KVM to switch monitor inputs via DDC/CI when a USB device connects"
)]
struct Cli {
    /// Increase log verbosity (-v for debug, -vv for trace)
    #[arg(short, long, action = clap::ArgAction::Count, global = true)]
    verbose: u8,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// List currently connected USB devices (VID:PID, vendor, product)
    ListUsb,

    /// List DDC/CI-capable displays and their current input source
    ListDisplays,

    /// Manually switch a display's input source via DDC/CI (VCP 0x60)
    Switch {
        /// Input source code in hex (e.g. 0x1b, 0x0f, 0x11) or decimal (e.g. 27)
        #[arg(short, long)]
        input: String,

        /// Optional 0-based display index from `mykvm list-displays`
        #[arg(long)]
        index: Option<usize>,

        /// Optional case-insensitive substring match against display name
        #[arg(short, long)]
        display: Option<String>,
    },

    /// Create an example config file at the default path (or --config)
    Init {
        /// Custom path for the config file
        #[arg(short, long)]
        config: Option<PathBuf>,

        /// Overwrite existing config file
        #[arg(short, long)]
        force: bool,
    },

    /// Watch for USB device connect events and automatically switch monitor input
    Watch {
        /// Path to config.toml (defaults to OS standard config directory)
        #[arg(short, long)]
        config: Option<PathBuf>,
    },

    /// Manage auto-start background service (LaunchAgent on macOS, Scheduled Task on Windows)
    Service {
        #[command(subcommand)]
        action: ServiceAction,
    },
}

#[derive(Subcommand, Debug)]
enum ServiceAction {
    /// Install and start the background service
    Install {
        /// Optional custom config path to pass to the service
        #[arg(short, long)]
        config: Option<PathBuf>,
    },
    /// Stop and remove the background service
    Uninstall,
    /// Show background service installation and run status
    Status,
}

fn init_logging(verbose: u8) {
    let default_level = match verbose {
        0 => "info",
        1 => "debug",
        _ => "trace",
    };
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(default_level));

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    init_logging(cli.verbose);

    match cli.command {
        Commands::ListUsb => {
            let mut devices = platform::list_usb_devices()?;
            devices.sort_by_key(|d| (d.vendor_id, d.product_id));
            if devices.is_empty() {
                println!("No USB devices found.");
            } else {
                for dev in devices {
                    println!("{dev}");
                }
            }
        }

        Commands::ListDisplays => {
            let displays = platform::list_displays()?;
            if displays.is_empty() {
                println!("No DDC/CI-capable external displays found.");
            } else {
                for d in displays {
                    match d.current_input {
                        Some(code) => {
                            let low = code & 0xff;
                            let label = ddc::input_source_label(low);
                            if code > 0xff {
                                println!(
                                    "[{}] {}  current_input=0x{:02x} (raw 0x{:04x}, {})",
                                    d.index, d.name, low, code, label
                                );
                            } else {
                                println!(
                                    "[{}] {}  current_input=0x{:02x} ({}, {})",
                                    d.index, d.name, code, code, label
                                );
                            }
                        }
                        None => println!("[{}] {}  current_input=unknown", d.index, d.name),
                    }
                }
            }
        }

        Commands::Switch {
            input,
            index,
            display,
        } => {
            let input_val = config::parse_input_value(&input)?;
            let name = ddc::try_switch_once(index, display.as_deref(), input_val)?;
            println!(
                "Switched '{}' to input 0x{:02x} ({})",
                name,
                input_val,
                ddc::input_source_label(input_val)
            );
        }

        Commands::Init { config, force } => {
            let target = match config {
                Some(p) => p,
                None => config::Config::default_path()?,
            };
            if target.exists() && !force {
                anyhow::bail!(
                    "Config file already exists at {} (use --force to overwrite)",
                    target.display()
                );
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("Failed to create directory {}", parent.display()))?;
            }
            let template = include_str!("../config.example.toml");
            fs::write(&target, template)
                .with_context(|| format!("Failed to write {}", target.display()))?;
            println!("Created config file at {}", target.display());
            println!("Edit it with your USB device from `mykvm list-usb` and input from `mykvm list-displays`.");
        }

        Commands::Watch { config } => {
            let (cfg, path) = config::Config::load(config.as_deref())?;
            let matcher = usb::TriggerMatcher::from_config(&cfg)?;
            let mut debouncer = usb::Debouncer::new(cfg.trigger.debounce_ms);

            info!(
                config = %path.display(),
                vendor_id = ?cfg.trigger.vendor_id,
                product_id = ?cfg.trigger.product_id,
                product_name = ?cfg.trigger.product_name,
                input = format!("0x{:02x}", cfg.display.input_source),
                "Starting mykvm watcher"
            );

            platform::watch_usb_attach(Box::new(move |dev| {
                debug!(device = %dev, "USB device attached");
                if !matcher.matches(&dev) {
                    return;
                }
                if !debouncer.allow() {
                    debug!(device = %dev, "Ignoring debounced duplicate USB attach");
                    return;
                }
                info!(device = %dev, "Trigger USB device connected; switching monitor input");
                if let Err(err) = ddc::switch_with_config(&cfg.display) {
                    error!(error = %err, "Failed to switch monitor input");
                }
            }))?;
        }

        Commands::Service { action } => match action {
            ServiceAction::Install { config } => service::install(config.as_deref())?,
            ServiceAction::Uninstall => service::uninstall()?,
            ServiceAction::Status => service::status()?,
        },
    }

    Ok(())
}
