//! LaptopCare entry point.

use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::bail;
use chrono::Local;
use clap::Parser;

use laptopcare::cleanup::{self, actions};
use laptopcare::cli::{Cli, Command};
use laptopcare::config::{self, Config, ConfigSource};
use laptopcare::paths::Allowlist;
use laptopcare::reminder::{self, RemindAction};
use laptopcare::{monitor, report, rules};

/// The exact word the user must type to confirm a cleanup.
const CONFIRMATION_WORD: &str = "DA";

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
            let diagnostics = monitor::collect_all(config.thresholds.event_window_days);
            let findings = rules::evaluate(&diagnostics, &config.thresholds);
            print!("{}", report::render_check(&diagnostics, &findings));
            if let Some(path) = json {
                report::write_json(&report::CheckReport::new(&diagnostics, &findings), &path)?;
                println!("\nRaportul JSON a fost salvat în {}", path.display());
            }
        }
        Command::Cleanup {
            apply,
            yes,
            paths,
            all,
            json,
        } => return cleanup(&config, apply, yes, &paths, all, json),
        Command::Remind { snooze, test } => {
            let action = if test {
                RemindAction::Test
            } else if snooze {
                RemindAction::Snooze
            } else {
                RemindAction::Check
            };
            println!("{}", reminder::run(&config, action)?);
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn cleanup(
    config: &Config,
    apply: bool,
    yes: bool,
    paths: &[PathBuf],
    all: bool,
    json: Option<PathBuf>,
) -> anyhow::Result<ExitCode> {
    let allowlist = Allowlist::from_environment();
    let user_roots = cleanup::user_path_roots(paths)?;
    println!("Caut fișiere temporare, poate dura un minut...\n");
    let plan = cleanup::build_plan(&allowlist, &user_roots, &config.scoring, Local::now());
    print!("{}", report::render_cleanup(&plan, all, !paths.is_empty()));
    if let Some(path) = json {
        report::write_json(&plan, &path)?;
        println!("\nLista completă a fost salvată în {}", path.display());
    }
    if !apply {
        return Ok(ExitCode::SUCCESS);
    }

    println!();
    let safe = plan.safe_total();
    if safe.count == 0 {
        println!("Nu există fișiere marcate „sigur”. Nu am mutat nimic.");
        return Ok(ExitCode::SUCCESS);
    }
    if actions::recycle_bin_limits().disabled {
        bail!(
            "Coșul de reciclare este dezactivat pe acest laptop, deci fișierele ar fi șterse \
             definitiv. Nu am mutat nimic. Contactează IT."
        );
    }
    if !yes && !confirm(safe.count, safe.bytes)? {
        println!("Anulat. Nu am mutat nimic.");
        return Ok(ExitCode::SUCCESS);
    }
    let summary = actions::apply_to_recycle_bin(&plan, &allowlist)?;
    print!("{}", report::render_apply(&summary));
    Ok(if summary.failed.count > 0 {
        ExitCode::from(2)
    } else {
        ExitCode::SUCCESS
    })
}

/// Asks the user to type the confirmation word. Refuses when there is no
/// interactive terminal (use `--yes` for unattended runs).
fn confirm(count: usize, bytes: u64) -> anyhow::Result<bool> {
    if !std::io::stdin().is_terminal() {
        bail!(
            "Confirmarea necesită un terminal interactiv. Folosește --yes doar dacă ești sigur. \
             Nu am mutat nimic."
        );
    }
    print!(
        "Se vor muta {count} fișiere ({}) în Coșul de reciclare.\n\
         Scrie {CONFIRMATION_WORD} și apasă Enter pentru a continua: ",
        report::format_bytes(bytes)
    );
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().lock().read_line(&mut answer)?;
    Ok(answer.trim() == CONFIRMATION_WORD)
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
