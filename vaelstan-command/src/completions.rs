//! Build-time shell completion generation from the same static tree.
//!
//! Everything in this module is behind the `completions` feature. The
//! intended workflow links it only into a generator (an example, xtask, or
//! build dependency), never into the shipped binary: generate one script
//! per shell at build time, then ship the scripts as files or embed them
//! with `include_str!`. A binary built without the feature contains none
//! of this code.
//!
//! Scripts are static and names-only: they contain validated command,
//! flag, and program names from the specification and nothing else — no
//! `about` or help text is interpolated, and no script evaluates or calls
//! back into the binary at completion time. Validation runs before any
//! output is produced ([`render`] returns the [`SpecError`] instead), and
//! literal quoting is applied per shell as defence in depth on top of the
//! validated name character sets.

use crate::{Command, OptionKind, PositionalKind, SpecError};

/// A shell whose completion script can be generated from a specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    /// Bash (`complete -F`).
    Bash,
    /// Zsh (`#compdef`).
    Zsh,
    /// Fish (`complete` builtin definitions).
    Fish,
    /// PowerShell (`Register-ArgumentCompleter`).
    PowerShell,
    /// Nushell (`export extern` signatures in a module file).
    Nushell,
}

impl Shell {
    /// Every supported shell, in a fixed order.
    pub const ALL: [Shell; 5] = [
        Shell::Bash,
        Shell::Zsh,
        Shell::Fish,
        Shell::PowerShell,
        Shell::Nushell,
    ];

    /// Parses a shell name exactly (`"bash"`, `"zsh"`, `"fish"`,
    /// `"powershell"`, or `"nushell"`/`"nu"`). Matching is case-sensitive.
    #[must_use]
    pub fn parse(name: &str) -> Option<Shell> {
        match name {
            "bash" => Some(Shell::Bash),
            "zsh" => Some(Shell::Zsh),
            "fish" => Some(Shell::Fish),
            "powershell" => Some(Shell::PowerShell),
            "nushell" | "nu" => Some(Shell::Nushell),
            _ => None,
        }
    }

    /// The canonical lowercase shell name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Shell::Bash => "bash",
            Shell::Zsh => "zsh",
            Shell::Fish => "fish",
            Shell::PowerShell => "powershell",
            Shell::Nushell => "nushell",
        }
    }

    /// Renders this shell's completion script for `spec`.
    ///
    /// # Errors
    ///
    /// Returns the [`SpecError`] from [`Command::validate`] without
    /// producing output when the specification is invalid.
    pub fn render(self, spec: &Command) -> Result<String, SpecError> {
        render(spec, self)
    }
}

/// Renders the completion script for `shell` from `spec` (the root node).
///
/// The output is a pure, deterministic function of the specification —
/// rendering twice yields identical bytes — and ends with a newline.
///
/// # Errors
///
/// Returns the [`SpecError`] from [`Command::validate`] without producing
/// output when the specification is invalid, so hostile names (quotes,
/// substitutions, newlines) can never reach a script.
pub fn render(spec: &Command, shell: Shell) -> Result<String, SpecError> {
    spec.validate()?;
    Ok(match shell {
        Shell::Bash => dedent(render_bash(spec)),
        Shell::Zsh => dedent(render_zsh(spec)),
        Shell::Fish => dedent(render_fish(spec)),
        Shell::PowerShell => dedent(render_powershell(spec)),
        Shell::Nushell => render_nushell(spec),
    })
}

/// Strips leading indentation from every generated line. The bash, zsh,
/// fish, and PowerShell templates indent for readability in this source
/// file, but the generated scripts contain no here-docs, here-strings, or
/// multi-line string literals, and all four shells ignore leading
/// whitespace — so the emitted scripts are flush-left, keeping the
/// embedded text (and the binaries embedding it) smaller.
///
/// Category: private helper (exact output preserves line content and the
/// trailing newline).
fn dedent(script: String) -> String {
    let mut out = String::with_capacity(script.len());
    for line in script.lines() {
        out.push_str(line.trim_start_matches(' '));
        out.push('\n');
    }
    out
}

/// One node of the tree with its command path (`[]` for the root).
struct NodePath<'a> {
    path: Vec<&'static str>,
    command: &'a Command,
}

fn collect_nodes<'a>(spec: &'a Command) -> Vec<NodePath<'a>> {
    fn walk<'a>(command: &'a Command, path: Vec<&'static str>, out: &mut Vec<NodePath<'a>>) {
        out.push(NodePath {
            path: path.clone(),
            command,
        });
        for child in command.subcommands {
            let mut child_path = path.clone();
            child_path.push(child.name);
            walk(child, child_path, out);
        }
    }
    let mut out = Vec::new();
    walk(spec, Vec::new(), &mut out);
    out
}

/// The subcommand names accepted at a node, in definition order.
fn subcommand_names(command: &Command) -> Vec<&'static str> {
    command.subcommands.iter().map(|child| child.name).collect()
}

/// Option spellings offered when the current word starts with `-`:
/// long and short names in definition order, then `-h` and `--help`.
fn option_tokens(command: &Command) -> Vec<String> {
    let mut tokens = Vec::new();
    for option in command.options {
        tokens.push(format!("--{}", option.name));
        if let Some(short) = option.short {
            tokens.push(format!("-{short}"));
        }
    }
    tokens.push("-h".to_string());
    tokens.push("--help".to_string());
    tokens
}

/// Spellings of options that take a separate-form value, in definition
/// order. Completion walkers use these to skip the word after such an
/// option, so a value that happens to equal a subcommand name is never
/// mistaken for that subcommand. The `--name=value` form is a single word
/// and needs no skipping; flags take no value and never skip.
fn value_option_tokens(command: &Command) -> Vec<String> {
    let mut tokens = Vec::new();
    for option in command.options {
        if option.kind == OptionKind::Flag {
            continue;
        }
        tokens.push(format!("--{}", option.name));
        if let Some(short) = option.short {
            tokens.push(format!("-{short}"));
        }
    }
    tokens
}

fn join_path(path: &[&'static str]) -> String {
    path.join(" ")
}

/// Nodes grouped by identical candidate strings (option tokens and
/// subcommand names), preserving first-appearance order of groups and
/// node order within a group. Leaf nodes with no subcommands and only
/// `-h`/`--help` options all share one candidate set, so the shells'
/// candidate switches emit a single grouped arm for them instead of one
/// arm per leaf. Each group is `(paths, options joined, subcommands
/// joined)`.
fn candidate_groups(nodes: &[NodePath<'_>]) -> Vec<(Vec<String>, String, String)> {
    let mut groups: Vec<(Vec<String>, String, String)> = Vec::new();
    for node in nodes {
        let options = option_tokens(node.command).join(" ");
        let subcommands = subcommand_names(node.command).join(" ");
        let path = join_path(&node.path);
        match groups
            .iter_mut()
            .find(|(_, existing_options, existing_subcommands)| {
                existing_options == &options && existing_subcommands == &subcommands
            }) {
            Some((paths, _, _)) => paths.push(path),
            None => groups.push((vec![path], options, subcommands)),
        }
    }
    groups
}

/// The function name for bash/zsh: `_` plus the program name with `-` and
/// `.` replaced by `_` (validated programs otherwise contain only
/// alphanumerics and `_`).
fn function_name(program: &str) -> String {
    let mut name = String::from("_");
    for c in program.chars() {
        name.push(if c == '-' || c == '.' { '_' } else { c });
    }
    name
}

// Category: private-helper escape (exact output). Names are validated to a
// safe charset before rendering, so this is defence in depth; the helper
// itself is exercised directly here with hostile inputs.
fn bash_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

// Category: private-helper escape (exact output).
fn fish_single_quote(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('\'', "\\'");
    format!("'{escaped}'")
}

// Category: private-helper escape (exact output).
fn powershell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

// Category: private-helper escape (exact output). Nushell double-quoted
// strings escape `\` and `"`; validated names contain neither, and never
// contain `$`, so no other escape is needed for generated output.
fn nushell_double_quote(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn render_bash(spec: &Command) -> String {
    let nodes = collect_nodes(spec);
    let function = function_name(spec.name);
    let mut out = format!("{function}() {{\n");
    out.push_str("    local w=\"${COMP_WORDS[COMP_CWORD]}\" p=\"\" k s=0 d=0 i\n");
    // Walk prior words, following only exact subcommand transitions for
    // the current path. A known value option in separate form consumes
    // the next word as its value (so a value equal to a subcommand name
    // never transitions), `--opt=value` is one word and consumes nothing,
    // and after `--` nothing transitions. Unknown options are treated as
    // valueless; completion for a malformed line is best-effort.
    out.push_str("    for ((i = 1; i < COMP_CWORD; i++)); do\n");
    out.push_str("        k=\"${COMP_WORDS[i]}\"\n");
    out.push_str("        if (( s )); then\n");
    out.push_str("            s=0\n");
    out.push_str("            continue\n");
    out.push_str("        fi\n");
    out.push_str("        if (( d )); then\n");
    out.push_str("            continue\n");
    out.push_str("        fi\n");
    out.push_str("        if [[ \"$k\" == \"--\" ]]; then\n");
    out.push_str("            d=1\n");
    out.push_str("            continue\n");
    out.push_str("        fi\n");
    out.push_str("        case \"$p:$k\" in\n");
    for node in &nodes {
        let parent = join_path(&node.path);
        for child in node.command.subcommands {
            let mut child_path = node.path.clone();
            child_path.push(child.name);
            let key = format!("{parent}:{}", child.name);
            out.push_str(&format!(
                "            {}) p={} ;;\n",
                bash_single_quote(&key),
                bash_single_quote(&join_path(&child_path))
            ));
        }
        for token in value_option_tokens(node.command) {
            let key = format!("{parent}:{token}");
            out.push_str(&format!(
                "            {}) s=1 ;;\n",
                bash_single_quote(&key)
            ));
        }
    }
    out.push_str("            *) ;;\n");
    out.push_str("        esac\n");
    out.push_str("    done\n");
    out.push_str("    local c=\"\"\n");
    out.push_str("    case \"$p\" in\n");
    for (paths, options_text, subcommands_text) in candidate_groups(&nodes) {
        let key = paths
            .iter()
            .map(|path| bash_single_quote(path))
            .collect::<Vec<_>>()
            .join("|");
        let options = bash_single_quote(&options_text);
        let subcommands = bash_single_quote(&subcommands_text);
        out.push_str(&format!(
            "        {key}) if [[ \"$w\" == -* ]]; then c={options}; else c={subcommands}; fi ;;\n"
        ));
    }
    out.push_str("    esac\n");
    // While completing an option value, or anything after `--`, there is
    // no subcommand or option name to offer.
    out.push_str("    if (( s || d )); then\n");
    out.push_str("        c=\"\"\n");
    out.push_str("    fi\n");
    out.push_str("    COMPREPLY=()\n");
    out.push_str("    if [[ -n \"$c\" ]]; then\n");
    out.push_str("        COMPREPLY=( $(compgen -W \"$c\" -- \"$w\") )\n");
    out.push_str("    fi\n");
    out.push_str("}\n");
    out.push_str(&format!("complete -F {function} {}\n", spec.name));
    out
}

fn render_zsh(spec: &Command) -> String {
    let nodes = collect_nodes(spec);
    let function = function_name(spec.name);
    let mut out = format!("#compdef {}\n", spec.name);
    out.push_str(&format!("{function}() {{\n"));
    out.push_str("    local w=\"${words[CURRENT]}\" p=\"\" k s=0 d=0 i\n");
    // Same walk as bash: known separate-form value options consume the
    // next word, `--opt=value` consumes nothing, and after `--` nothing
    // transitions.
    out.push_str("    for ((i = 2; i < CURRENT; i++)); do\n");
    out.push_str("        k=\"${words[i]}\"\n");
    out.push_str("        if (( s )); then\n");
    out.push_str("            s=0\n");
    out.push_str("            continue\n");
    out.push_str("        fi\n");
    out.push_str("        if (( d )); then\n");
    out.push_str("            continue\n");
    out.push_str("        fi\n");
    out.push_str("        if [[ \"$k\" == \"--\" ]]; then\n");
    out.push_str("            d=1\n");
    out.push_str("            continue\n");
    out.push_str("        fi\n");
    out.push_str("        case \"$p:$k\" in\n");
    for node in &nodes {
        let parent = join_path(&node.path);
        for child in node.command.subcommands {
            let mut child_path = node.path.clone();
            child_path.push(child.name);
            let key = format!("{parent}:{}", child.name);
            out.push_str(&format!(
                "            {}) p={} ;;\n",
                zsh_pattern(&key),
                bash_single_quote(&join_path(&child_path))
            ));
        }
        for token in value_option_tokens(node.command) {
            let key = format!("{parent}:{token}");
            out.push_str(&format!("            {}) s=1 ;;\n", zsh_pattern(&key)));
        }
    }
    out.push_str("            (*) ;;\n");
    out.push_str("        esac\n");
    out.push_str("    done\n");
    out.push_str("    local -a c=()\n");
    out.push_str("    case \"$p\" in\n");
    for (paths, options, subcommands) in candidate_groups(&nodes) {
        let key = paths
            .iter()
            .map(|path| zsh_pattern(path))
            .collect::<Vec<_>>()
            .join("|");
        out.push_str(&format!(
            "        {key}) if [[ \"$w\" == -* ]]; then c=({options}); else c=({subcommands}); fi ;;\n"
        ));
    }
    out.push_str("    esac\n");
    out.push_str("    if (( s || d )); then\n");
    out.push_str("        c=()\n");
    out.push_str("    fi\n");
    out.push_str("    if (( ${#c[@]} )); then\n");
    out.push_str("        compadd -- \"${c[@]}\"\n");
    out.push_str("    fi\n");
    out.push_str("}\n");
    out.push_str("if (( ${+functions[compdef]} )); then\n");
    out.push_str(&format!("    compdef {function} {}\n", spec.name));
    out.push_str("fi\n");
    out
}

/// A zsh case pattern for a path key: double-quoted when the key is a
/// plain validated name sequence, which is always the case here.
fn zsh_pattern(key: &str) -> String {
    bash_single_quote(key)
}

fn render_fish(spec: &Command) -> String {
    let nodes = collect_nodes(spec);
    let bin = fish_single_quote(spec.name);
    // Fish's built-in `__fish_seen_subcommand_from` helpers scan every
    // token, so an option value equal to a subcommand name would falsely
    // register as that subcommand. Instead the generated file defines a
    // walker helper (the pattern git's fish completion uses) that follows
    // the same rules as the bash walker: known separate-form value
    // options consume the next token, `--opt=value` consumes nothing,
    // and after `--` nothing transitions. It also reports false while an
    // option value is being completed or after `--`.
    let helper = format!("__{}_path_is", &function_name(spec.name)[1..]);
    let mut out = String::new();
    out.push_str(&format!("function {helper}\n"));
    out.push_str("    set -l t (commandline -opc)\n");
    out.push_str("    set -l u (commandline --current-token)\n");
    out.push_str("    set -l n (count $t)\n");
    out.push_str("    if test $n -gt 1\n");
    out.push_str("        if test \"$t[$n]\" = \"$u\"\n");
    out.push_str("            set n (math $n - 1)\n");
    out.push_str("        end\n");
    out.push_str("    end\n");
    out.push_str("    set -l p \"\"\n");
    out.push_str("    set -l s 0\n");
    out.push_str("    set -l d 0\n");
    out.push_str("    set -l i 2\n");
    out.push_str("    while test $i -le $n\n");
    out.push_str("        set -l k $t[$i]\n");
    out.push_str("        if test $s -eq 1\n");
    out.push_str("            set s 0\n");
    out.push_str("        else if test $d -eq 1\n");
    out.push_str("            true\n");
    out.push_str("        else if test \"$k\" = \"--\"\n");
    out.push_str("            set d 1\n");
    out.push_str("        else\n");
    out.push_str("            switch \"$p:$k\"\n");
    for node in &nodes {
        let parent = join_path(&node.path);
        for child in node.command.subcommands {
            let mut child_path = node.path.clone();
            child_path.push(child.name);
            let key = format!("{parent}:{}", child.name);
            out.push_str(&format!(
                "                case {}\n                    set p {}\n",
                fish_single_quote(&key),
                fish_single_quote(&join_path(&child_path))
            ));
        }
        for token in value_option_tokens(node.command) {
            let key = format!("{parent}:{token}");
            out.push_str(&format!(
                "                case {}\n                    set s 1\n",
                fish_single_quote(&key)
            ));
        }
    }
    out.push_str("                case '*'\n");
    out.push_str("                    true\n");
    out.push_str("            end\n");
    out.push_str("        end\n");
    out.push_str("        set i (math $i + 1)\n");
    out.push_str("    end\n");
    out.push_str("    if test $s -eq 1\n");
    out.push_str("        return 1\n");
    out.push_str("    end\n");
    out.push_str("    if test $d -eq 1\n");
    out.push_str("        return 1\n");
    out.push_str("    end\n");
    out.push_str("    test \"$p\" = \"$argv[1]\"\n");
    out.push_str("end\n");
    for node in &nodes {
        let children = subcommand_names(node.command);
        // The helper already distinguishes "at this node" from "below it",
        // before it, a value, or after `--`, so one exact-path condition
        // serves subcommand and option lines alike.
        let condition = format!("{helper} {}", fish_single_quote(&join_path(&node.path)));
        let condition_arg = format!(" -n {}", fish_single_quote(&condition));
        for child in &children {
            out.push_str(&format!(
                "complete -c {bin} -f{condition_arg} -a {}\n",
                fish_single_quote(child)
            ));
        }
        for option in node.command.options {
            let mut line = format!("complete -c {bin} -f{condition_arg} -l {}", option.name);
            if let Some(short) = option.short {
                line.push_str(&format!(" -s {short}"));
            }
            if option.kind != OptionKind::Flag {
                line.push_str(" -r");
            }
            out.push_str(&line);
            out.push('\n');
        }
        out.push_str(&format!(
            "complete -c {bin} -f{condition_arg} -s h -l help\n"
        ));
    }
    out
}

fn render_powershell(spec: &Command) -> String {
    let nodes = collect_nodes(spec);
    let bin = powershell_single_quote(spec.name);
    let mut out = String::new();
    out.push_str(&format!(
        "Register-ArgumentCompleter -CommandName {bin} -ScriptBlock {{\n"
    ));
    out.push_str("    param($w, $a, $z)\n");
    out.push_str("    if ($null -eq $w) { $w = '' }\n");
    out.push_str("    $p = ''\n");
    out.push_str("    $s = $false\n");
    out.push_str("    $d = $false\n");
    // Walk prior command elements (same walk as bash): a known
    // separate-form value option consumes the next element as its value,
    // `--opt=value` is one element and consumes nothing, and after `--`
    // nothing transitions.
    out.push_str("    $e = @($a.CommandElements)\n");
    out.push_str("    for ($i = 1; $i -lt $e.Count - 1; $i++) {\n");
    out.push_str("        $k = $e[$i].Text\n");
    out.push_str("        if ($s) {\n");
    out.push_str("            $s = $false\n");
    out.push_str("            continue\n");
    out.push_str("        }\n");
    out.push_str("        if ($d) {\n");
    out.push_str("            continue\n");
    out.push_str("        }\n");
    out.push_str("        if ($k -eq '--') {\n");
    out.push_str("            $d = $true\n");
    out.push_str("            continue\n");
    out.push_str("        }\n");
    out.push_str("        switch -CaseSensitive ($p + ':' + $k) {\n");
    for node in &nodes {
        let parent = join_path(&node.path);
        for child in node.command.subcommands {
            let mut child_path = node.path.clone();
            child_path.push(child.name);
            let key = format!("{parent}:{}", child.name);
            out.push_str(&format!(
                "            {} {{ $p = {} }}\n",
                powershell_single_quote(&key),
                powershell_single_quote(&join_path(&child_path))
            ));
        }
        for token in value_option_tokens(node.command) {
            let key = format!("{parent}:{token}");
            out.push_str(&format!(
                "            {} {{ $s = $true }}\n",
                powershell_single_quote(&key)
            ));
        }
    }
    out.push_str("            default { }\n");
    out.push_str("        }\n");
    out.push_str("    }\n");
    out.push_str("    $c = @()\n");
    out.push_str("    switch -CaseSensitive $p {\n");
    for (paths, options_text, subcommands_text) in candidate_groups(&nodes) {
        let key = paths
            .iter()
            .map(|path| powershell_single_quote(path))
            .collect::<Vec<_>>()
            .join(", ");
        let options = options_text
            .split(' ')
            .filter(|token| !token.is_empty())
            .map(powershell_single_quote)
            .collect::<Vec<_>>()
            .join(", ");
        let subcommands = subcommands_text
            .split(' ')
            .filter(|name| !name.is_empty())
            .map(powershell_single_quote)
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!(
            "        {key} {{\n            if ($w.StartsWith('-')) {{\n                $c = @({options})\n            }} else {{\n                $c = @({subcommands})\n            }}\n        }}\n"
        ));
    }
    out.push_str("    }\n");
    out.push_str("    if ($s -or $d) {\n");
    out.push_str("        $c = @()\n");
    out.push_str("    }\n");
    out.push_str("    foreach ($x in $c) {\n");
    out.push_str("        if ($x.StartsWith($w, [System.StringComparison]::Ordinal)) {\n");
    out.push_str("            [System.Management.Automation.CompletionResult]::new($x, $x)\n");
    out.push_str("        }\n");
    out.push_str("    }\n");
    out.push_str("}\n");
    out
}

/// The Nushell type name for a value option kind.
fn nushell_option_type(kind: OptionKind) -> Option<&'static str> {
    match kind {
        OptionKind::Flag => None,
        OptionKind::String => Some("string"),
        OptionKind::Path => Some("path"),
        OptionKind::U64 | OptionKind::I64 => Some("int"),
    }
}

/// The Nushell type name for a positional kind.
fn nushell_positional_type(kind: PositionalKind) -> &'static str {
    match kind {
        PositionalKind::String => "string",
        PositionalKind::Path => "path",
    }
}

/// A Nushell parameter name for a positional. Validated names are
/// kebab-case identifiers, except that a leading digit (legal in this
/// crate's specifications) is not a legal Nushell parameter start, so it
/// gains a `p-` prefix.
fn nushell_parameter_name(name: &str) -> String {
    if name.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("p-{name}")
    } else {
        name.to_string()
    }
}

fn nushell_option_parameter(option: &crate::OptionSpec) -> String {
    let mut parameter = format!("--{}", option.name);
    if let Some(short) = option.short {
        parameter.push_str(&format!("(-{short})"));
    }
    if let Some(type_name) = nushell_option_type(option.kind) {
        parameter.push_str(&format!(": {type_name}"));
    }
    parameter
}

fn nushell_positional_parameter(positional: &crate::PositionalSpec) -> String {
    let type_name = nushell_positional_type(positional.kind);
    let name = nushell_parameter_name(positional.name);
    if positional.variadic {
        format!("...{name}: {type_name}")
    } else if positional.required {
        format!("{name}: {type_name}")
    } else {
        format!("{name}?: {type_name}")
    }
}

fn render_nushell(spec: &Command) -> String {
    let nodes = collect_nodes(spec);
    let mut out = String::new();
    out.push_str(&format!(
        "# Load with `use <this-file> *` or `source <this-file>`; do not name it `{}`.\n",
        spec.name
    ));
    for node in &nodes {
        let mut full = String::from(spec.name);
        for segment in &node.path {
            full.push(' ');
            full.push_str(segment);
        }
        let mut parameters: Vec<String> = node
            .command
            .positionals
            .iter()
            .map(nushell_positional_parameter)
            .collect();
        parameters.extend(node.command.options.iter().map(nushell_option_parameter));
        out.push_str(&format!(
            "export extern {} [\n",
            nushell_double_quote(&full)
        ));
        for parameter in &parameters {
            out.push_str(&format!("    {parameter}\n"));
        }
        out.push_str("]\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        bash_single_quote, fish_single_quote, nushell_double_quote, powershell_single_quote,
    };

    // Category: private-helper escape (exact output).
    #[test]
    fn bash_single_quote_escapes() {
        assert_eq!(bash_single_quote("plain"), "'plain'");
        assert_eq!(bash_single_quote("a'b"), "'a'\\''b'");
        assert_eq!(bash_single_quote("$(rm) `x` ;y"), "'$(rm) `x` ;y'");
        assert_eq!(bash_single_quote(""), "''");
    }

    // Category: private-helper escape (exact output).
    #[test]
    fn fish_single_quote_escapes() {
        assert_eq!(fish_single_quote("plain"), "'plain'");
        assert_eq!(fish_single_quote("a'b"), "'a\\'b'");
        assert_eq!(fish_single_quote("a\\b"), "'a\\\\b'");
        assert_eq!(fish_single_quote("$(x)"), "'$(x)'");
    }

    // Category: private-helper escape (exact output).
    #[test]
    fn powershell_single_quote_escapes() {
        assert_eq!(powershell_single_quote("plain"), "'plain'");
        assert_eq!(powershell_single_quote("a'b"), "'a''b'");
        assert_eq!(powershell_single_quote("$(x)"), "'$(x)'");
    }

    // Category: private-helper escape (exact output).
    #[test]
    fn nushell_double_quote_escapes() {
        assert_eq!(nushell_double_quote("mini list"), "\"mini list\"");
        assert_eq!(nushell_double_quote("a\"b"), "\"a\\\"b\"");
        assert_eq!(nushell_double_quote("a\\b"), "\"a\\\\b\"");
    }
}
