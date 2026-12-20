//! Build-time shell completion generation for `vaelstan`.
//!
//! This build script links `vaelstan-command` with its `completions`
//! feature as a build-dependency — the only place the generator code runs —
//! and renders one static, names-only completion script per shell from the
//! same static tree the binary parses with (`src/spec.rs`, shared via
//! `#[path]`). The scripts are written to `OUT_DIR` and embedded into the
//! binary with `include_str!`; the shipped binary serves them verbatim via
//! `vaelstan completions <shell>` and contains no generator code.

#[path = "src/spec.rs"]
mod spec;

use std::env;
use std::fs;
use std::path::PathBuf;

use vaelstan_command::completions::{Shell, render};

fn main() {
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set by cargo"));
    for shell in Shell::ALL {
        let script = render(&spec::SPEC, shell).expect("the vaelstan spec is valid");
        let path = out_dir.join(file_name(shell));
        fs::write(&path, script).expect("completion script writes into OUT_DIR");
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/spec.rs");
}

/// The `OUT_DIR` file name for a shell's script. The Nushell module file
/// must not share the command's name because it `export extern`s that name.
fn file_name(shell: Shell) -> &'static str {
    match shell {
        Shell::Bash => "vaelstan.bash",
        Shell::Zsh => "vaelstan.zsh",
        Shell::Fish => "vaelstan.fish",
        Shell::PowerShell => "vaelstan.ps1",
        Shell::Nushell => "vaelstan-completions.nu",
    }
}
