// No console window on Windows; the log goes to WayleafData\wayleaf.log.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;

use anyhow::Result;
use wayleaf::paths::Paths;
use wayleaf::run::{run, Options};

const HELP: &str = "Wayleaf: photo trips as small websites

  wayleaf                    start, and open it in the browser
  wayleaf --no-browser       start without opening the browser
  wayleaf --port 9000        listen there
  wayleaf samples <folder>   make two sample trips to try it with
                             (--small: smaller photos, sooner done)
";

#[tokio::main]
async fn main() {
    if let Err(e) = start().await {
        let text = format!("{e:#}");
        tracing::error!("{text}");
        eprintln!("{text}");
        tell(&text);
        std::process::exit(1);
    }
}

async fn start() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("samples") => {
            let into = PathBuf::from(args.get(1).map_or("Wayleaf samples", String::as_str));
            let made = wayleaf::samples::make(&into, args.iter().any(|a| a == "--small"))?;
            println!("{} photos in {}", made.count, made.photos.display());
            println!("The walk's GPX file is {}", made.gpx.display());
            Ok(())
        }
        Some("--help" | "-h") => {
            print!("{HELP}");
            Ok(())
        }
        Some("--version" | "-V") => {
            println!("wayleaf {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => {
            log();
            let port = args
                .iter()
                .position(|a| a == "--port")
                .and_then(|i| args.get(i + 1))
                .and_then(|p| p.parse().ok());
            run(Options {
                browser: !args.iter().any(|a| a == "--no-browser"),
                port,
            })
            .await
        }
    }
}

fn log() {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_env("WAYLEAF_LOG")
        .unwrap_or_else(|_| EnvFilter::new("warn,wayleaf=info"));
    let paths = Paths::detect();
    let file = paths
        .create()
        .ok()
        .and_then(|_| std::fs::File::create(paths.data.join("wayleaf.log")).ok());
    let log = tracing_subscriber::fmt().with_env_filter(filter);
    match file {
        Some(file) => log
            .with_ansi(false)
            .with_writer(std::sync::Mutex::new(file))
            .init(),
        None => log.init(),
    }
}

/// Without a console, a start that fails would be a double-click that does
/// nothing.
#[cfg(windows)]
fn tell(text: &str) {
    use windows::core::HSTRING;
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from("Wayleaf"),
            MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn tell(_: &str) {}
