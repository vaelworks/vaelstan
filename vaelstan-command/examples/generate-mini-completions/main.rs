//! Generates the `mini` completion scripts into a directory (the first
//! argument, default `examples/mini/completions`).
//!
//! Run from the crate root:
//!
//! ```text
//! cargo run --features completions --example generate-mini-completions
//! ```
//!
//! This example is the build-time generator: it links the `completions`
//! feature, while the `mini` binary itself does not need it.

#[path = "../mini/spec.rs"]
mod spec;

use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use vaelstan_command::completions::{Shell, render};

fn main() -> ExitCode {
    let directory = env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from("examples/mini/completions"), PathBuf::from);
    match generate(&directory) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn generate(directory: &Path) -> Result<(), String> {
    fs::create_dir_all(directory)
        .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
    for shell in Shell::ALL {
        let script = render(&spec::SPEC, shell).map_err(|error| error.to_string())?;
        let path = directory.join(file_name(shell));
        let mut file = fs::File::create(&path)
            .map_err(|error| format!("cannot create {}: {error}", path.display()))?;
        file.write_all(script.as_bytes())
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
        println!("wrote {}", path.display());
    }
    let _ = io::stdout().flush();
    Ok(())
}

fn file_name(shell: Shell) -> &'static str {
    match shell {
        Shell::Bash => "mini.bash",
        Shell::Zsh => "mini.zsh",
        Shell::Fish => "mini.fish",
        Shell::PowerShell => "mini.ps1",
        // Per the Nushell docs, a module file exporting an extern named
        // after the command should not itself be named after the command.
        Shell::Nushell => "mini-completions.nu",
    }
}
