//! `pamctl`: command line client for `pamd`.

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Show daemon status (not implemented yet).
    Status,
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Command::Status => println!("pamctl: the daemon interface arrives in milestone M4"),
    }
}
