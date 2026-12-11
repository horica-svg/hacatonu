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
    /// Caută fișiere temporare care pot fi eliminate. Implicit nu șterge nimic.
    Cleanup {
        /// Mută fișierele marcate „sigur” în Coșul de reciclare (cere confirmare).
        #[arg(long)]
        apply: bool,
        /// Nu mai cere confirmarea „DA” (doar împreună cu --apply).
        #[arg(long, requires = "apply")]
        yes: bool,
        /// Listează și acest folder (doar listare, nu se șterge nimic din el).
        #[arg(long = "path", value_name = "FOLDER")]
        paths: Vec<PathBuf>,
        /// Afișează toate fișierele, nu doar cele mai mari.
        #[arg(long)]
        all: bool,
        /// Scrie lista completă în format JSON în acest fișier.
        #[arg(long, value_name = "FIȘIER")]
        json: Option<PathBuf>,
    },
    /// Amintește repornirea laptopului când este nevoie. Nu repornește niciodată singur.
    Remind {
        /// Amână următorul memento cu 2 ore.
        #[arg(long, conflicts_with = "test")]
        snooze: bool,
        /// Afișează notificarea acum, pentru a verifica dacă apare.
        #[arg(long)]
        test: bool,
    },
}
