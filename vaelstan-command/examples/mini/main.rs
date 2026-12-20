//! `mini`: a tiny demonstration binary built on `vaelstan-command`.
//!
//! It mirrors the sizing-probe surface (`list [--limit <N>]`, `check <file>`,
//! `completions <shell>`) so its stripped size can be compared with a
//! hand-matched baseline built under the same profile. Completions are
//! pre-generated scripts: embedded at build time in the default build, or
//! rendered with the `completions` feature in addition. Exit codes: `0`
//! success/help, `2` usage errors.

mod spec;

use std::env;
use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

use vaelstan_command::{Outcome, parse, render_help};

fn main() -> ExitCode {
    ExitCode::from(run(env::args_os().skip(1).collect()))
}

fn run(args: Vec<OsString>) -> u8 {
    match parse(&spec::SPEC, &args) {
        Ok(Outcome::Help(help)) => print_stdout(&help.render()),
        Err(error) => {
            eprint!("{}", error.render_diagnostic());
            2
        }
        Ok(Outcome::Parsed(parsed)) => match parsed.path() {
            ["list"] => {
                let limit = parsed.option_u64("limit").unwrap_or(10);
                print_stdout(&format!("list limit={limit}\n"))
            }
            ["check"] => {
                let file = parsed.value_path("file").map_or(Path::new(""), |path| path);
                print_stdout(&format!("check file={}\n", file.display()))
            }
            ["completions"] => {
                let shell = parsed.string("shell").unwrap_or_default();
                match completion_text(shell) {
                    Some(script) => print_stdout(&script),
                    None => {
                        let help = render_help(&spec::SPEC, &["completions"]).unwrap_or_default();
                        eprint!("error: unknown shell '{shell}'\n{help}");
                        2
                    }
                }
            }
            _ => 2,
        },
    }
}

#[cfg(feature = "completions")]
fn completion_text(word: &str) -> Option<String> {
    let shell = vaelstan_command::completions::Shell::parse(word)?;
    vaelstan_command::completions::render(&spec::SPEC, shell).ok()
}

#[cfg(not(feature = "completions"))]
fn completion_text(word: &str) -> Option<String> {
    // Build-time generated scripts (see the `generate-mini-completions`
    // example); the generator itself is not linked into this binary.
    let script = match word {
        "bash" => include_str!("completions/mini.bash"),
        "zsh" => include_str!("completions/mini.zsh"),
        "fish" => include_str!("completions/mini.fish"),
        "powershell" => include_str!("completions/mini.ps1"),
        "nushell" | "nu" => include_str!("completions/mini-completions.nu"),
        _ => return None,
    };
    Some(script.to_string())
}

fn print_stdout(text: &str) -> u8 {
    let stdout = io::stdout();
    let mut lock = stdout.lock();
    match lock.write_all(text.as_bytes()).and_then(|()| lock.flush()) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("error: cannot write to stdout: {error}");
            2
        }
    }
}
