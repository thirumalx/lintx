mod commands;

use clap::{Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(
    name = "lintx",
    version,
    about = "Linux-style systems utility CLI with background execution"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Calculate directory sizes with optional depth limit and background file output
    CalculateSize(commands::calculate_size::CalculateSizeArgs),
    /// Move files listed in a CSV file to a destination directory
    MoveFiles(commands::move_files::MoveFilesArgs),
}

fn main() {
    let cli = Cli::parse();
    let result = match cli.command {
        Commands::CalculateSize(args) => commands::calculate_size::run(args),
        Commands::MoveFiles(args) => commands::move_files::run(args),
    };

    if let Err(err) = result {
        eprintln!("Error: {err}");
        std::process::exit(1);
    }
}
