//! Command-line definitions (clap derive).

use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "laptopcare",
    version,
    about = "Verifică sănătatea laptopului și ajută la menținerea lui rapidă."
)]
pub struct Cli {
    /// Fișier de configurare (implicit: config.toml lângă executabil).
    #[arg(long, global = true, value_name = "FIȘIER")]
    pub config: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Verifică starea laptopului și afișează recomandări.
    Check {
        /// Scrie raportul complet în format JSON în acest fișier.
        #[arg(long, value_name = "FIȘIER")]
        json: Option<PathBuf>,
    },
}
