//! LaptopCare entry point.

use std::process::ExitCode;

use clap::Parser;

use laptopcare::cli::{Cli, Command};
use laptopcare::config::{self, Config, ConfigSource};
use laptopcare::{monitor, report, rules};

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("Eroare: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> anyhow::Result<ExitCode> {
    let config = load_config(&cli)?;
    match cli.command {
        Command::Check { json } => {
            println!("Verific laptopul, durează câteva secunde...\n");
            let diagnostics = monitor::collect_all();
            let findings = rules::evaluate(&diagnostics, &config.thresholds);
            print!("{}", report::render_check(&diagnostics, &findings));
            if let Some(path) = json {
                report::write_json(&report::CheckReport::new(&diagnostics, &findings), &path)?;
                println!("\nRaportul JSON a fost salvat în {}", path.display());
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn load_config(cli: &Cli) -> anyhow::Result<Config> {
    let (config, source) = config::load(cli.config.as_deref())?;
    if let ConfigSource::InvalidFileUsedDefaults(path, reason) = source {
        eprintln!(
            "Atenție: {} nu poate fi folosit ({reason}). Folosesc setările implicite.\n",
            path.display()
        );
    }
    Ok(config)
}
