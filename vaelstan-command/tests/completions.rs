//! Integration tests for build-time completion generation from the same
//! static specification: goldens for the `mini` example spec, structural
//! assertions for a nested spec (including Nushell `export extern`
//! signatures), hostile-spec rejection, and syntax/functional checks with
//! real shells when they are installed. Shells that are absent are skipped,
//! never failed for being absent.
#![cfg(feature = "completions")]

mod common;

use std::fs;
use std::path::PathBuf;
use std::process::{Command as ProcessCommand, Output};

use common::{SPEC, mini_spec};
use vaelstan_command::completions::{Shell, render};
use vaelstan_command::{Command, OptionKind, OptionSpec, PositionalKind, PositionalSpec};

fn mini_golden(shell: Shell) -> &'static str {
    match shell {
        Shell::Bash => include_str!("goldens/mini.bash"),
        Shell::Zsh => include_str!("goldens/mini.zsh"),
        Shell::Fish => include_str!("goldens/mini.fish"),
        Shell::PowerShell => include_str!("goldens/mini.ps1"),
        Shell::Nushell => include_str!("goldens/mini-completions.nu"),
    }
}

fn mini_embedded(shell: Shell) -> &'static str {
    match shell {
        Shell::Bash => include_str!("../examples/mini/completions/mini.bash"),
        Shell::Zsh => include_str!("../examples/mini/completions/mini.zsh"),
        Shell::Fish => include_str!("../examples/mini/completions/mini.fish"),
        Shell::PowerShell => include_str!("../examples/mini/completions/mini.ps1"),
        Shell::Nushell => include_str!("../examples/mini/completions/mini-completions.nu"),
    }
}

#[test]
fn shell_parse_and_names() {
    assert_eq!(Shell::ALL.len(), 5);
    for shell in Shell::ALL {
        assert_eq!(Shell::parse(shell.name()), Some(shell));
        assert_eq!(
            shell.render(&mini_spec::SPEC).expect("valid"),
            shell.render(&mini_spec::SPEC).expect("valid")
        );
    }
    assert_eq!(Shell::parse("nu"), Some(Shell::Nushell));
    assert_eq!(Shell::parse("Bash"), None);
    assert_eq!(Shell::parse("tcsh"), None);
    assert_eq!(Shell::parse(""), None);
}

#[test]
fn mini_goldens_match_render_and_embedded_scripts() {
    for shell in Shell::ALL {
        let rendered = render(&mini_spec::SPEC, shell).expect("mini spec is valid");
        assert_eq!(
            rendered,
            mini_golden(shell),
            "golden mismatch for {shell:?}"
        );
        assert_eq!(
            rendered,
            mini_embedded(shell),
            "embedded script drift for {shell:?}; regenerate with the generate-mini-completions example"
        );
        assert!(
            !rendered.contains("eval"),
            "{shell:?} script must not evaluate"
        );
    }
}

#[test]
fn render_is_deterministic() {
    for shell in Shell::ALL {
        let first = render(&SPEC, shell).expect("rich spec is valid");
        let second = render(&SPEC, shell).expect("rich spec is valid");
        assert_eq!(first, second, "{shell:?}");
        assert!(first.ends_with('\n'), "{shell:?} ends with newline");
    }
}

static SENTINEL_SPEC: Command = Command {
    name: "mini",
    about: "SENTINEL_ABOUT",
    subcommands: &[Command {
        name: "list",
        about: "SENTINEL_LEAF",
        subcommands: &[],
        options: &[OptionSpec {
            name: "limit",
            short: None,
            kind: OptionKind::U64,
            required: false,
            repeatable: false,
            value_name: "N",
            about: "SENTINEL_OPT",
        }],
        positionals: &[],
    }],
    options: &[],
    positionals: &[],
};

#[test]
fn scripts_contain_names_only_never_descriptions() {
    for shell in Shell::ALL {
        let script = render(&SENTINEL_SPEC, shell).expect("sentinel spec is valid");
        assert!(
            !script.contains("SENTINEL"),
            "{shell:?} leaked description text"
        );
        assert!(!script.contains("eval"), "{shell:?}");
    }
}

#[test]
fn hostile_specs_are_rejected_without_output() {
    static BAD_BIN: Command = Command {
        name: "mini;rm",
        about: "",
        subcommands: &[],
        options: &[],
        positionals: &[],
    };
    static BAD_COMMAND: Command = Command {
        name: "mini",
        about: "",
        subcommands: &[Command {
            name: "x$(evil)",
            about: "",
            subcommands: &[],
            options: &[],
            positionals: &[],
        }],
        options: &[],
        positionals: &[],
    };
    static BAD_ABOUT: Command = Command {
        name: "mini",
        about: "ok\n; evil",
        subcommands: &[],
        options: &[],
        positionals: &[],
    };
    static BAD_OPTION: Command = Command {
        name: "mini",
        about: "",
        subcommands: &[Command {
            name: "list",
            about: "",
            subcommands: &[],
            options: &[OptionSpec {
                name: "bad\"name",
                short: None,
                kind: OptionKind::String,
                required: false,
                repeatable: false,
                value_name: "V",
                about: "",
            }],
            positionals: &[],
        }],
        options: &[],
        positionals: &[],
    };
    for spec in [&BAD_BIN, &BAD_COMMAND, &BAD_ABOUT, &BAD_OPTION] {
        for shell in Shell::ALL {
            assert!(
                render(spec, shell).is_err(),
                "{shell:?} must reject hostile spec"
            );
        }
    }
}

#[test]
fn bash_structure_for_nested_spec() {
    let script = render(&SPEC, Shell::Bash).expect("valid");
    assert!(script.starts_with("_mini() {"));
    assert!(script.contains("complete -F _mini mini"));
    assert!(script.contains("':themes') p='themes'"));
    assert!(script.contains("'themes:check') p='themes check'"));
    assert!(script.contains("c='list check css'"));
    assert!(script.contains("c='--limit -n --offset --verbose -v --tag --output -o -h --help'"));
    // Nodes with identical candidate sets share one grouped arm.
    assert!(
        script.contains("'check'|'echo'|'themes list'|'themes check'|'themes css'|'completions')")
    );
    // Known separate-form value options consume the next word.
    assert!(script.contains("':--config') s=1"));
    assert!(script.contains("'themes:--policy') s=1"));
    assert!(script.contains("if (( s || d ))"));
}

#[test]
fn zsh_structure_for_nested_spec() {
    let script = render(&SPEC, Shell::Zsh).expect("valid");
    assert!(script.starts_with("#compdef mini\n"));
    assert!(script.contains("compdef _mini mini"));
    assert!(script.contains("'themes:check') p='themes check'"));
    assert!(script.contains("c=(list check css)"));
    assert!(script.contains("':--config') s=1"));
    assert!(script.contains("'themes:--policy') s=1"));
    assert!(script.contains("if (( s || d ))"));
}

#[test]
fn fish_structure_for_nested_spec() {
    let script = render(&SPEC, Shell::Fish).expect("valid");
    // A generated walker helper, not fish's token-scanning builtins: the
    // builtins would register option values as subcommands.
    assert!(script.contains("function __mini_path_is"));
    assert!(!script.contains("__fish_seen_subcommand_from"));
    assert!(!script.contains("__fish_use_subcommand"));
    assert!(script.contains("(commandline -opc)"));
    assert!(script.contains("(commandline --current-token)"));
    assert!(script.contains("set d 1"));
    assert!(script.contains("case ':--config'"));
    assert!(script.contains("case 'themes:--policy'"));
    assert!(script.contains("set s 1"));
    assert!(script.contains("-a 'themes'"));
    assert!(script.contains("-a 'check'"));
    assert!(script.contains("-l limit -s n -r"));
    assert!(script.contains("-l verbose -s v"));
    assert!(script.contains("-l policy -r"));
}

#[test]
fn powershell_structure_for_nested_spec() {
    let script = render(&SPEC, Shell::PowerShell).expect("valid");
    assert!(script.contains("Register-ArgumentCompleter -CommandName 'mini'"));
    assert!(script.contains("':themes' { $p = 'themes' }"));
    assert!(script.contains("'themes:check' { $p = 'themes check' }"));
    assert!(script.contains("$c = @('list', 'check', 'css')"));
    assert!(script.contains("[System.StringComparison]::Ordinal"));
    assert!(script.contains("':--config' { $s = $true }"));
    assert!(script.contains("'themes:--policy' { $s = $true }"));
    assert!(script.contains("if ($s -or $d)"));
}

fn extern_block<'a>(script: &'a str, command: &str) -> &'a str {
    let marker = format!("export extern \"{command}\" [");
    let start = script.find(&marker).expect("extern block present");
    let rest = &script[start..];
    let end = rest.find("\n]\n").expect("extern block terminator") + 3;
    &rest[..end]
}

#[test]
fn nushell_extern_signatures_for_nested_spec() {
    let script = render(&SPEC, Shell::Nushell).expect("valid");
    assert!(script.starts_with("# Load with `use <this-file> *`"));
    assert!(script.contains("`use <this-file> *`"));

    // Root and branch nodes carry only their own options; subcommands are
    // the space-joined extern names themselves.
    let root = extern_block(&script, "mini");
    assert!(root.contains("--config: path"), "{root}");
    assert!(!root.contains("file:"), "{root}");

    let themes = extern_block(&script, "mini themes");
    assert!(themes.contains("    --verbose(-v)\n"), "{themes}");
    assert!(themes.contains("    --policy: string\n"), "{themes}");
    assert!(!themes.contains("file:"), "{themes}");

    // Typed options: U64/I64 are `int`, strings are `string`, paths are
    // `path`, flags are bare switches with `(-s)` short aliases.
    let list = extern_block(&script, "mini list");
    assert!(list.contains("    --limit(-n): int\n"), "{list}");
    assert!(list.contains("    --offset: int\n"), "{list}");
    assert!(list.contains("    --verbose(-v)\n"), "{list}");
    assert!(list.contains("    --tag: string\n"), "{list}");
    assert!(list.contains("    --output(-o): path\n"), "{list}");

    // Positionals: required bare, optional `?`, variadic `...`, typed.
    let check = extern_block(&script, "mini check");
    assert!(check.contains("    file: path\n"), "{check}");

    let themes_check = extern_block(&script, "mini themes check");
    assert!(themes_check.contains("    file?: path\n"), "{themes_check}");

    let echo = extern_block(&script, "mini echo");
    assert!(echo.contains("    word: string\n"), "{echo}");
    assert!(echo.contains("    ...rest: string\n"), "{echo}");

    let completions = extern_block(&script, "mini completions");
    assert!(completions.contains("    shell: string\n"), "{completions}");
}

#[test]
fn nushell_digit_leading_positional_gets_identifier_prefix() {
    static SPEC2: Command = Command {
        name: "mini",
        about: "",
        subcommands: &[Command {
            name: "echo",
            about: "",
            subcommands: &[],
            options: &[],
            positionals: &[PositionalSpec {
                name: "2nd-file",
                kind: PositionalKind::Path,
                required: true,
                variadic: false,
            }],
        }],
        options: &[],
        positionals: &[],
    };
    let script = render(&SPEC2, Shell::Nushell).expect("valid");
    assert!(script.contains("p-2nd-file: path"), "{script}");
}

fn shell_available(program: &str) -> bool {
    ProcessCommand::new(program)
        .arg("--version")
        .output()
        .is_ok()
}

fn write_temp(tag: &str, suffix: &str, content: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "vaelstan-command-{tag}-{}-{suffix}",
        std::process::id()
    ));
    fs::write(&path, content).expect("write temp completion script");
    path
}

fn run(program: &str, args: &[&str]) -> Output {
    ProcessCommand::new(program)
        .args(args)
        .output()
        .expect("spawn shell")
}

#[test]
fn bash_syntax_and_functional_completion_with_real_bash() {
    if !shell_available("bash") {
        return;
    }
    let script = render(&SPEC, Shell::Bash).expect("valid");
    let path = write_temp("bash", "mini.bash", &script);
    let path_text = path.to_string_lossy().into_owned();

    let check = run("bash", &["-n", &path_text]);
    assert!(
        check.status.success(),
        "bash -n failed: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    let complete = |words: &[&str], cword: usize| -> Vec<String> {
        let bash_script = format!(
            "source \"$1\"; COMP_WORDS=({}); COMP_CWORD={cword}; _mini; printf '%s\\n' \"${{COMPREPLY[@]}}\"",
            words.join(" ")
        );
        let output = run("bash", &["-c", &bash_script, "bash", &path_text]);
        assert!(
            output.status.success(),
            "bash completion run failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::to_string)
            .collect()
    };

    assert!(
        complete(&["mini", "li"], 1)
            .iter()
            .any(|line| line == "list")
    );
    assert!(
        complete(&["mini", "themes", "ch"], 2)
            .iter()
            .any(|line| line == "check")
    );
    assert!(
        complete(&["mini", "themes", "check", "--he"], 3)
            .iter()
            .any(|line| line == "--help")
    );
    assert!(
        complete(&["mini", "list", "--li"], 2)
            .iter()
            .any(|line| line == "--limit")
    );

    // Tricky fixtures: an option value equal to a subcommand name must not
    // select that subcommand (separate form, `=` form, and after `--`).
    let has = |words: &[&str], cword: usize, wanted: &str| {
        complete(words, cword).iter().any(|line| line == wanted)
    };
    // Root value option consumes `themes`; still at the root afterwards.
    assert!(has(&["mini", "--config", "themes", ""], 3, "themes"));
    assert!(!has(&["mini", "--config", "themes", ""], 3, "css"));
    // `--config=themes` is one word: no transition, no skip.
    assert!(has(&["mini", "--config=themes", ""], 2, "themes"));
    assert!(!has(&["mini", "--config=themes", ""], 2, "css"));
    // Branch value option consumes `list`; the next word completes at
    // the branch, in both spellings.
    assert!(has(
        &["mini", "themes", "--policy", "list", "ch"],
        4,
        "check"
    ));
    assert!(has(&["mini", "themes", "--policy=list", "ch"], 3, "check"));
    // After the consumed value, branch context resumes for the next word.
    assert!(has(&["mini", "themes", "--policy", "list", ""], 4, "css"));
    // While completing the value itself, nothing is offered.
    assert!(!has(&["mini", "themes", "--policy", ""], 3, "check"));
    assert!(!has(&["mini", "themes", "--policy", ""], 3, "list"));
    // After `--`, nothing transitions and nothing is offered.
    assert!(!has(&["mini", "--", "themes", ""], 3, "themes"));
    assert!(!has(&["mini", "themes", "--", "list", ""], 4, "check"));

    let _ = fs::remove_file(&path);
}

#[test]
fn zsh_syntax_with_real_zsh() {
    if !shell_available("zsh") {
        return;
    }
    let script = render(&SPEC, Shell::Zsh).expect("valid");
    let path = write_temp("zsh", "mini.zsh", &script);
    let output = run("zsh", &["-n", &path.to_string_lossy()]);
    assert!(
        output.status.success(),
        "zsh -n failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = fs::remove_file(&path);
}

#[test]
fn fish_syntax_with_real_fish() {
    if !shell_available("fish") {
        return;
    }
    let script = render(&SPEC, Shell::Fish).expect("valid");
    let path = write_temp("fish", "mini.fish", &script);
    let output = run("fish", &["-n", &path.to_string_lossy()]);
    assert!(
        output.status.success(),
        "fish -n failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = fs::remove_file(&path);
}

#[test]
fn powershell_syntax_with_real_powershell() {
    let program = ["pwsh", "powershell"]
        .into_iter()
        .find(|program| shell_available(program));
    let Some(program) = program else {
        return;
    };
    let script = render(&SPEC, Shell::PowerShell).expect("valid");
    let path = write_temp("powershell", "mini.ps1", &script);
    let escaped = path.to_string_lossy().replace('\'', "''");
    let check_script = format!(
        "$tokens = $null; $errors = $null; \
         [void][System.Management.Automation.Language.Parser]::ParseFile('{escaped}', [ref]$tokens, [ref]$errors); \
         if ($errors.Count -gt 0) {{ $errors | ForEach-Object {{ Write-Error $_.Message }}; exit 1 }}"
    );
    let output = run(
        program,
        &["-NoProfile", "-NonInteractive", "-Command", &check_script],
    );
    assert!(
        output.status.success(),
        "PowerShell parse failed: {} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = fs::remove_file(&path);
}

#[test]
fn nushell_parse_and_signature_smoke_with_real_nu() {
    if !shell_available("nu") {
        return;
    }
    let script = render(&SPEC, Shell::Nushell).expect("valid");
    let path = write_temp("nushell", "mini-completions.nu", &script);
    let escaped = path.to_string_lossy().replace('\'', "''");

    let source_only = format!("source '{escaped}'");
    let output = run("nu", &["-c", &source_only]);
    assert!(
        output.status.success(),
        "nu source failed: {} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let complete = |line: &str| -> String {
        let nu_script =
            format!("source '{escaped}'; '{line}' | commandline complete | str join ','");
        let output = run("nu", &["-c", &nu_script]);
        assert!(
            output.status.success(),
            "nu completion for {line:?} failed: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    };

    assert!(complete("mini li").contains("list"));
    assert!(complete("mini themes ch").contains("check"));
    assert!(complete("mini list --li").contains("--limit"));

    let _ = fs::remove_file(&path);
}
