//! `cargo incular`; see the library for the commands.

use std::process::ExitCode;

fn main() -> ExitCode {
    match incular_cli::run(incular_cli::cli::Cli::from_env()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}
