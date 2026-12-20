use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use vaelstan_themes::{
    all_themes, builtin_themes, generate_all_picker_json, generate_all_prepaint_js, generate_css,
    generate_pack_css, generate_picker_json, generate_prepaint_js, pack_themes,
};

fn run(args: &[&str], cwd: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_vaelstan"))
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("binary runs")
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout is UTF-8")
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr is UTF-8")
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vaelstan-cli-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn workspace_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("package lives in the workspace root")
        .to_path_buf()
}

#[test]
fn list_is_sorted_id_tab_mode() {
    let cwd = workspace_dir();
    let output = run(&["themes", "list"], &cwd);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    assert_eq!(
        stdout(&output),
        "alabaster-amethyst\tlight\n\
         alabaster-cobalt\tlight\n\
         alabaster-creme\tlight\n\
         alabaster-silver\tlight\n\
         fantasy-christmas\tdark\n\
         halloween\tdark\n\
         high-contrast-dark\tdark\n\
         high-contrast-light\tlight\n\
         jade-citadel\tdark\n\
         jade-scroll\tlight\n\
         midnight-cobalt\tdark\n\
         obsidian-amethyst\tdark\n\
         obsidian-silver\tdark\n\
         obsidian-slate\tdark\n\
         osaka-jade\tdark\n\
         pixel-chronicle\tdark\n\
         shades-of-jade\tdark\n\
         spring-easter\tlight\n\
         st-patricks\tlight\n\
         storybook\tdark\n\
         vercel\tdark\n\
         winter-yuletide\tdark\n"
    );
}

#[test]
fn check_without_file_validates_builtins_and_css_parity() {
    let cwd = workspace_dir();
    let output = run(&["themes", "check"], &cwd);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    assert_eq!(
        stdout(&output),
        "ok: 22 builtin themes valid, generated parity ok\n"
    );
}

#[test]
fn css_is_generated_sheet_on_stdout_only() {
    let cwd = workspace_dir();
    let output = run(&["themes", "css"], &cwd);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    let expected = generate_css(&builtin_themes().expect("built-ins")).expect("css");
    assert_eq!(stdout(&output), expected);
    let snapshot = fs::read_to_string(cwd.join("vaelstan-themes/src/builtins/generated.css"))
        .expect("snapshot reads");
    assert_eq!(stdout(&output), snapshot);
    let sheet = stdout(&output);
    assert!(sheet.contains(":root[data-vael-theme=\"obsidian-amethyst\"][data-theme=\"dark\"]"));
    assert!(sheet.contains("@media (prefers-color-scheme: light)"));
    assert!(!sheet.contains("data-vael-theme=\"system\""));
}

#[test]
fn picker_and_prepaint_are_generated_documents_on_stdout_only() {
    let cwd = workspace_dir();
    let themes = builtin_themes().expect("built-ins");

    let picker = run(&["themes", "picker"], &cwd);
    assert_eq!(picker.status.code(), Some(0), "{}", stderr(&picker));
    assert_eq!(stderr(&picker), "");
    assert_eq!(
        stdout(&picker),
        generate_picker_json(&themes).expect("picker")
    );
    let picker_snapshot = fs::read_to_string(cwd.join("vaelstan-themes/src/builtins/picker.json"))
        .expect("picker snapshot reads");
    assert_eq!(stdout(&picker), picker_snapshot);
    assert!(stdout(&picker).contains("\"id\": \"shades-of-jade\""));
    assert!(stdout(&picker).contains("\"label\": \"VaelJS\""));
    assert!(stdout(&picker).contains("\"id\": \"winter-yuletide\""));
    assert!(stdout(&picker).contains("\"label\": \"Christmas\""));
    assert!(stdout(&picker).contains("\"label\": \"Expressive\""));
    assert!(stdout(&picker).contains("\"winter-yuletide\": \"winter-yuletide\""));

    let prepaint = run(&["themes", "prepaint"], &cwd);
    assert_eq!(prepaint.status.code(), Some(0), "{}", stderr(&prepaint));
    assert_eq!(stderr(&prepaint), "");
    assert_eq!(
        stdout(&prepaint),
        generate_prepaint_js(&themes).expect("prepaint")
    );
    let prepaint_snapshot =
        fs::read_to_string(cwd.join("vaelstan-themes/src/builtins/prepaint.js"))
            .expect("prepaint snapshot reads");
    assert_eq!(stdout(&prepaint), prepaint_snapshot);
    assert!(stdout(&prepaint).contains("\"jade-scroll\": \"light\""));
    assert!(stdout(&prepaint).contains("\"winter-yuletide\": \"dark\""));
    assert!(stdout(&prepaint).contains("theme-preference:v2"));
    assert!(!stdout(&prepaint).contains("data-vael-theme=\"system\""));
}

#[test]
fn pack_and_all_flags_render_extended_documents() {
    let cwd = workspace_dir();

    // css --pack: exactly the pack snapshot, no core fallback blocks.
    let pack_css = run(&["themes", "css", "--pack"], &cwd);
    assert_eq!(pack_css.status.code(), Some(0), "{}", stderr(&pack_css));
    assert_eq!(stderr(&pack_css), "");
    assert_eq!(
        stdout(&pack_css),
        generate_pack_css(&pack_themes().expect("pack")).expect("pack css")
    );
    let pack_snapshot = fs::read_to_string(cwd.join("vaelstan-themes/src/builtins/pack.css"))
        .expect("pack snapshot reads");
    assert_eq!(stdout(&pack_css), pack_snapshot);
    assert!(
        stdout(&pack_css).contains(":root[data-vael-theme=\"basic-white\"][data-theme=\"light\"]")
    );
    assert!(!stdout(&pack_css).contains("@media"));

    // css --all: core sheet immediately followed by the pack sheet.
    let all_css = run(&["themes", "css", "--all"], &cwd);
    assert_eq!(all_css.status.code(), Some(0), "{}", stderr(&all_css));
    let core_sheet = generate_css(&builtin_themes().expect("built-ins")).expect("css");
    assert_eq!(
        stdout(&all_css),
        format!("{core_sheet}{}", stdout(&pack_css))
    );

    // --pack and --all together are a usage error.
    let both = run(&["themes", "css", "--pack", "--all"], &cwd);
    assert_eq!(both.status.code(), Some(2));
    assert_eq!(stdout(&both), "");

    // picker/prepaint --all: extended documents over all 52 themes.
    let all = all_themes().expect("all");
    let picker = run(&["themes", "picker", "--all"], &cwd);
    assert_eq!(picker.status.code(), Some(0), "{}", stderr(&picker));
    assert_eq!(
        stdout(&picker),
        generate_all_picker_json(&all).expect("all picker")
    );
    assert!(stdout(&picker).contains("\"id\": \"white-christmas\""));
    assert!(stdout(&picker).contains("\"id\": \"omarchy-tokyo-night\""));
    let prepaint = run(&["themes", "prepaint", "--all"], &cwd);
    assert_eq!(prepaint.status.code(), Some(0), "{}", stderr(&prepaint));
    assert_eq!(
        stdout(&prepaint),
        generate_all_prepaint_js(&all).expect("all prepaint")
    );
    assert!(stdout(&prepaint).contains("\"catppuccin-mocha\": \"dark\""));
    assert!(stdout(&prepaint).contains("\"storybook\": \"dark\""));

    // list --all: 52 sorted id/mode lines including pack IDs.
    let list = run(&["themes", "list", "--all"], &cwd);
    assert_eq!(list.status.code(), Some(0), "{}", stderr(&list));
    let text = stdout(&list);
    assert_eq!(text.lines().count(), 52);
    assert!(text.contains("basic-black\tdark\n"));
    assert!(text.contains("white-christmas\tlight\n"));

    // check --all: full parity message.
    let check = run(&["themes", "check", "--all"], &cwd);
    assert_eq!(check.status.code(), Some(0), "{}", stderr(&check));
    assert_eq!(
        stdout(&check),
        "ok: 52 themes valid (22 core + 30 pack), generated parity ok\n"
    );
}

#[test]
fn check_file_is_read_only_and_reports_the_theme() {
    let dir = temp_dir("valid");
    let theme = builtin_themes()
        .expect("built-ins")
        .into_iter()
        .find(|theme| theme.id().as_str() == "obsidian-amethyst")
        .expect("dark built-in");
    let source = theme.to_json_string();
    fs::write(dir.join("theme.json"), &source).expect("write theme");

    let output = run(&["themes", "check", "theme.json"], &dir);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), "ok: obsidian-amethyst dark\n");
    assert_eq!(stderr(&output), "");
    assert_eq!(
        fs::read_to_string(dir.join("theme.json")).expect("theme reads back"),
        source,
        "check must not modify the file"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn check_file_invalid_is_exit_1_on_stderr() {
    let dir = temp_dir("invalid");
    let theme = builtin_themes()
        .expect("built-ins")
        .into_iter()
        .next()
        .expect("a built-in");
    let source = theme.to_json_string().replace("\"#D97706\"", "\"#00FFFF\"");
    fs::write(dir.join("theme.json"), &source).expect("write theme");

    let output = run(&["themes", "check", "theme.json"], &dir);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), "");
    let diagnostics = stderr(&output);
    assert!(diagnostics.contains("banned"), "{diagnostics}");
    assert!(diagnostics.contains("--vael-chart-1"), "{diagnostics}");

    let malformed = dir.join("broken.json");
    fs::write(&malformed, "{ nope").expect("write broken theme");
    let output = run(&["themes", "check", "broken.json"], &dir);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), "");
    assert!(
        stderr(&output).contains("invalid theme JSON"),
        "{}",
        stderr(&output)
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn usage_and_io_errors_are_exit_2() {
    let dir = temp_dir("usage");
    for args in [
        Vec::new(),
        vec!["bogus"],
        vec!["themes"],
        vec!["themes", "bogus"],
        vec!["themes", "list", "extra"],
        vec!["themes", "css", "extra"],
        vec!["themes", "picker", "extra"],
        vec!["themes", "prepaint", "extra"],
        vec!["themes", "check", "a.json", "b.json"],
    ] {
        let output = run(&args, &dir);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert_eq!(stdout(&output), "", "{args:?}");
        assert!(
            stderr(&output).contains("Usage:"),
            "{args:?}: {}",
            stderr(&output)
        );
    }

    let output = run(&["themes", "check", "missing.json"], &dir);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    assert!(
        stderr(&output).contains("cannot read"),
        "{}",
        stderr(&output)
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn help_is_exit_0_on_stdout() {
    let cwd = workspace_dir();
    let help_args: Vec<Vec<&str>> = vec![vec!["--help"], vec!["-h"], vec!["themes", "--help"]];
    for args in help_args {
        let output = run(&args, &cwd);
        assert_eq!(output.status.code(), Some(0), "{args:?}");
        assert!(stdout(&output).contains("Usage:"), "{args:?}");
        assert_eq!(stderr(&output), "");
    }
}

#[test]
fn nested_help_at_every_leaf_is_exit_0_on_stdout() {
    // Intentional behaviour change from the hand-matched parser: `-h` /
    // `--help` after any valid command path is now that node's help, so
    // `themes check -h` and `themes list --help` flip from file/usage
    // errors to help. `themes check -- -h` (below) keeps the file meaning.
    let cwd = workspace_dir();
    for args in [
        vec!["themes", "list", "--help"],
        vec!["themes", "check", "-h"],
        vec!["themes", "css", "--help"],
        vec!["themes", "picker", "-h"],
        vec!["themes", "prepaint", "--help"],
        vec!["completions", "--help"],
    ] {
        let output = run(&args, &cwd);
        assert_eq!(output.status.code(), Some(0), "{args:?}");
        assert!(stdout(&output).contains("Usage:"), "{args:?}");
        assert_eq!(stderr(&output), "", "{args:?}");
    }
    // Help for a leaf names the leaf, not the root.
    let output = run(&["themes", "check", "--help"], &cwd);
    assert!(
        stdout(&output).contains("vaelstan themes check"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn double_dash_escapes_help_tokens_as_file_names() {
    let dir = temp_dir("dashdash");
    for file in ["-h", "--help"] {
        let output = run(&["themes", "check", "--", file], &dir);
        assert_eq!(output.status.code(), Some(2), "{file}");
        assert_eq!(stdout(&output), "", "{file}");
        assert!(
            stderr(&output).contains(&format!("cannot read '{file}'")),
            "{file}: {}",
            stderr(&output)
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn empty_file_argument_reaches_check_as_a_path() {
    let dir = temp_dir("emptyfile");
    let output = run(&["themes", "check", ""], &dir);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    assert!(
        stderr(&output).contains("cannot read ''"),
        "{}",
        stderr(&output)
    );
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn non_utf8_theme_file_path_is_accepted() {
    use std::os::unix::ffi::OsStringExt;

    let dir = temp_dir("nonutf8");
    let theme = builtin_themes()
        .expect("built-ins")
        .into_iter()
        .next()
        .expect("a built-in");
    let mut name = Vec::from(b"theme-");
    name.push(0xFF);
    name.extend_from_slice(b".json");
    let path = dir.join(std::ffi::OsString::from_vec(name));
    fs::write(&path, theme.to_json_string()).expect("write theme");

    let output = Command::new(env!("CARGO_BIN_EXE_vaelstan"))
        .args(["themes", "check"])
        .arg(&path)
        .current_dir(&dir)
        .output()
        .expect("binary runs");
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        format!("ok: {} {}\n", theme.id(), theme.mode())
    );
    let _ = fs::remove_dir_all(&dir);
}

fn shell_available(program: &str) -> bool {
    let available = Command::new(program)
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success() || !output.stdout.is_empty());
    if !available {
        eprintln!(
            "note: {program} not present; its completion syntax check is skipped, not passed"
        );
    }
    available
}

fn write_completion_temp(name: &str, script: &str) -> PathBuf {
    let dir = temp_dir(name);
    let path = dir.join(format!("vaelstan-{name}.txt"));
    fs::write(&path, script).expect("write completion script");
    path
}

#[test]
fn completions_for_every_shell_are_deterministic_stdout_only() {
    let cwd = workspace_dir();
    for shell in ["bash", "zsh", "fish", "powershell", "nushell", "nu"] {
        let first = run(&["completions", shell], &cwd);
        assert_eq!(first.status.code(), Some(0), "{shell}");
        assert_eq!(stderr(&first), "", "{shell}");
        let script = stdout(&first);
        assert!(script.contains("vaelstan"), "{shell}");
        assert!(script.contains("themes"), "{shell}");
        let second = run(&["completions", shell], &cwd);
        assert_eq!(
            stdout(&second),
            script,
            "{shell}: rendering must be deterministic"
        );
    }
    // The Nushell module and the other scripts must name every leaf.
    let nushell = stdout(&run(&["completions", "nushell"], &cwd));
    for leaf in ["list", "check", "css", "picker", "prepaint"] {
        assert!(nushell.contains(leaf), "nushell completion names {leaf}");
    }
    let bash = stdout(&run(&["completions", "bash"], &cwd));
    assert!(
        bash.contains("prepaint"),
        "bash completion names every leaf"
    );
}

#[test]
fn completions_unknown_shell_is_exit_2() {
    let cwd = workspace_dir();
    let output = run(&["completions", "tcsh"], &cwd);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    assert!(
        stderr(&output).contains("unknown shell 'tcsh'"),
        "{}",
        stderr(&output)
    );
    assert!(stderr(&output).contains("Usage:"));
}

#[test]
fn completions_syntax_checked_with_real_shells_when_present() {
    let cwd = workspace_dir();
    let checks: &[(&str, &str)] = &[
        ("bash", "bash"),
        ("zsh", "zsh"),
        ("fish", "fish"),
        ("nushell", "nu"),
    ];
    for (shell_arg, program) in checks {
        if !shell_available(program) {
            continue;
        }
        let script = stdout(&run(&["completions", shell_arg], &cwd));
        let path = write_completion_temp(shell_arg, &script);
        let output = if *program == "nu" {
            let escaped = path.to_string_lossy().replace('\'', "''");
            Command::new(program)
                .args(["-c", &format!("source '{escaped}'")])
                .output()
                .expect("nu runs")
        } else {
            Command::new(program)
                .args(["-n", &path.to_string_lossy()])
                .output()
                .expect("shell syntax check runs")
        };
        assert!(
            output.status.success(),
            "{program} rejected generated {shell_arg} completion: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let _ = fs::remove_file(&path);
    }
    if let Some(program) = ["pwsh", "powershell"]
        .into_iter()
        .find(|candidate| shell_available(candidate))
    {
        let script = stdout(&run(&["completions", "powershell"], &cwd));
        let path = write_completion_temp("powershell", &script);
        let escaped = path.to_string_lossy().replace('\'', "''");
        let check_script = format!(
            "$tokens = $null; $errors = $null; \
             [void][System.Management.Automation.Language.Parser]::ParseFile('{escaped}', [ref]$tokens, [ref]$errors); \
             if ($errors.Count -gt 0) {{ $errors | ForEach-Object {{ Write-Error $_.Message }}; exit 1 }}"
        );
        let output = Command::new(program)
            .args(["-NoProfile", "-NonInteractive", "-Command", &check_script])
            .output()
            .expect("powershell runs");
        assert!(
            output.status.success(),
            "powershell rejected generated completion: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let _ = fs::remove_file(&path);
    }
}
