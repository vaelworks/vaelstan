//! Nushell integration generation. Runtime-untested in the measurement
//! environment (no Nushell binary there); see the crate README.
//! Semantics mirror the other generators, with Nushell specifics:
//! `env_change` hook on `PWD` (interactive only), state in `$env` under
//! the prefixed names (closures keep no other persistent state, so state
//! is visible to child processes while a root is active), `PATH` as a
//! list, raw-string literals for every interpolated value, and physical
//! directory resolution through the external `realpath` — if that is
//! unavailable the reconciler deactivates everything (fail closed)
//! rather than matching against a logical path.

use crate::render::{header, nushell_raw_string, ordered_root_indices};
use crate::{EnvOp, Shell, ValidatedPlan};

pub(crate) fn render(plan: &ValidatedPlan) -> String {
    let mut out = header(Shell::Nushell);
    out.push_str("# Opt-in: source this file from config.nu (interactive shells only;\n");
    out.push_str("# env_change hooks do not run under `nu script.nu` or `nu -c`).\n");
    out.push_str("# shellenv-cd <dir> changes directory and reconciles immediately.\n\n");
    render_state_init(plan, &mut out);
    out.push_str(HELPERS);
    for (root_idx, rule) in plan.roots().iter().enumerate() {
        render_apply(root_idx, rule, &mut out);
        render_rollback(root_idx, rule, &mut out);
    }
    render_reconcile(plan, &mut out);
    out.push_str(CD_AND_HOOK);
    out
}

fn state_var(root_idx: usize, op_idx: usize, suffix: &str) -> String {
    format!("__AS_SHELLENV_R{root_idx}_O{op_idx}_{suffix}")
}

fn raw(value: &str) -> String {
    nushell_raw_string(value)
}

fn render_state_init(plan: &ValidatedPlan, out: &mut String) {
    out.push_str("$env.__AS_SHELLENV_STACK = []\n");
    out.push_str("$env.__AS_SHELLENV_LIST = []\n$env.__AS_SHELLENV_BLOCK = []\n");
    out.push_str("$env.__AS_SHELLENV_IDXS = []\n");
    for (root_idx, rule) in plan.roots().iter().enumerate() {
        for (op_idx, op) in rule.ops.iter().enumerate() {
            out.push_str(&format!(
                "$env.{} = false\n",
                state_var(root_idx, op_idx, "PP")
            ));
            out.push_str(&format!(
                "$env.{} = \"\"\n",
                state_var(root_idx, op_idx, "PV")
            ));
            match op {
                EnvOp::PathPrepend { .. } | EnvOp::PathAppend { .. } => {
                    out.push_str(&format!(
                        "$env.{} = \"\"\n",
                        state_var(root_idx, op_idx, "INS")
                    ));
                }
                EnvOp::PathRemove { .. } => {
                    out.push_str(&format!(
                        "$env.{} = \"\"\n",
                        state_var(root_idx, op_idx, "REM_IDX")
                    ));
                    out.push_str(&format!(
                        "$env.{} = \"\"\n",
                        state_var(root_idx, op_idx, "REM_VAL")
                    ));
                }
                EnvOp::Set { .. } | EnvOp::Unset { .. } => {}
            }
        }
    }
    out.push('\n');
}

fn record_prior(out: &mut String, pp: &str, pv: &str, name: &str) {
    out.push_str(&format!("    if \"{name}\" in $env {{\n"));
    out.push_str(&format!("        $env.{pp} = true\n"));
    out.push_str(&format!("        $env.{pv} = $env.{name}\n"));
    out.push_str("    } else {\n");
    out.push_str(&format!("        $env.{pp} = false\n"));
    out.push_str(&format!("        $env.{pv} = \"\"\n"));
    out.push_str("    }\n");
}

fn clear_scalar(out: &mut String, pp: &str, pv: &str) {
    out.push_str(&format!("    $env.{pp} = false\n    $env.{pv} = \"\"\n"));
}

fn render_apply(root_idx: usize, rule: &crate::RootRule, out: &mut String) {
    out.push_str(&format!("def --env __as-shellenv-apply-{root_idx} [] {{\n"));
    for (op_idx, op) in rule.ops.iter().enumerate() {
        let pp = state_var(root_idx, op_idx, "PP");
        let pv = state_var(root_idx, op_idx, "PV");
        match op {
            EnvOp::Set { name, value } => {
                let name = name.as_str();
                out.push_str(&format!("    # set {name}\n"));
                record_prior(out, &pp, &pv, name);
                out.push_str(&format!("    $env.{name} = {}\n", raw(value)));
            }
            EnvOp::Unset { name } => {
                let name = name.as_str();
                out.push_str(&format!("    # unset {name}\n"));
                record_prior(out, &pp, &pv, name);
                out.push_str(&format!("    hide-env -i {name}\n"));
            }
            EnvOp::PathPrepend { entries } => {
                render_path_apply(out, root_idx, op_idx, &pp, &pv, entries, true);
            }
            EnvOp::PathAppend { entries } => {
                render_path_apply(out, root_idx, op_idx, &pp, &pv, entries, false);
            }
            EnvOp::PathRemove { entries } => {
                render_path_remove_apply(out, root_idx, op_idx, &pp, &pv, entries);
            }
        }
    }
    out.push_str("}\n\n");
}

fn render_path_apply(
    out: &mut String,
    root_idx: usize,
    op_idx: usize,
    pp: &str,
    pv: &str,
    entries: &[std::path::PathBuf],
    prepend: bool,
) {
    let ins = state_var(root_idx, op_idx, "INS");
    out.push_str(if prepend {
        "    # path-prepend PATH\n"
    } else {
        "    # path-append PATH\n"
    });
    record_prior(out, pp, pv, "PATH");
    out.push_str("    __as-shellenv-list-from-path\n    $env.__AS_SHELLENV_BLOCK = []\n");
    out.push_str(&format!("    $env.{ins} = \"\"\n"));
    for entry in entries {
        let literal = raw(entry.to_str().unwrap_or_default());
        out.push_str(&format!(
            "    if (__as-shellenv-list-contains {literal}) == false {{\n"
        ));
        out.push_str(&format!(
            "        if (__as-shellenv-block-contains {literal}) == false {{\n"
        ));
        out.push_str(&format!(
            "            $env.__AS_SHELLENV_BLOCK = ($env.__AS_SHELLENV_BLOCK | append {literal})\n"
        ));
        out.push_str(&format!(
            "            if $env.{ins} != \"\" {{ $env.{ins} = ($env.{ins} ++ (char esep)) }}\n"
        ));
        out.push_str(&format!(
            "            $env.{ins} = ($env.{ins} ++ {literal})\n"
        ));
        out.push_str("        }\n    }\n");
    }
    if prepend {
        out.push_str(
            "    $env.__AS_SHELLENV_LIST = ($env.__AS_SHELLENV_BLOCK ++ $env.__AS_SHELLENV_LIST)\n",
        );
    } else {
        out.push_str(
            "    $env.__AS_SHELLENV_LIST = ($env.__AS_SHELLENV_LIST ++ $env.__AS_SHELLENV_BLOCK)\n",
        );
    }
    out.push_str(&format!(
        "    __as-shellenv-store-path $env.{pp} (($env.{pp}) == false)\n"
    ));
}

fn render_path_remove_apply(
    out: &mut String,
    root_idx: usize,
    op_idx: usize,
    pp: &str,
    pv: &str,
    entries: &[std::path::PathBuf],
) {
    let rem_idx = state_var(root_idx, op_idx, "REM_IDX");
    let rem_val = state_var(root_idx, op_idx, "REM_VAL");
    out.push_str("    # path-remove PATH\n");
    record_prior(out, pp, pv, "PATH");
    out.push_str("    __as-shellenv-list-from-path\n");
    out.push_str(&format!(
        "    $env.{rem_idx} = \"\"\n    $env.{rem_val} = \"\"\n"
    ));
    out.push_str("    mut kept = []\n    mut idx = 0\n");
    out.push_str("    for el in $env.__AS_SHELLENV_LIST {\n");
    out.push_str("        let cur_norm = (__as-shellenv-norm $el)\n");
    out.push_str("        mut keep = true\n");
    for entry in entries {
        let literal = raw(entry.to_str().unwrap_or_default());
        out.push_str(&format!(
            "        if $cur_norm == (__as-shellenv-norm {literal}) {{ $keep = false }}\n"
        ));
    }
    out.push_str("        if $keep {\n");
    out.push_str("            $kept = ($kept | append $el)\n");
    out.push_str("        } else {\n");
    out.push_str(&format!(
        "            if $env.{rem_idx} != \"\" {{ $env.{rem_idx} = ($env.{rem_idx} ++ (char esep)); $env.{rem_val} = ($env.{rem_val} ++ (char esep)) }}\n"
    ));
    out.push_str(&format!(
        "            $env.{rem_idx} = ($env.{rem_idx} ++ ($idx | into string))\n"
    ));
    out.push_str(&format!(
        "            $env.{rem_val} = ($env.{rem_val} ++ $el)\n"
    ));
    out.push_str("        }\n");
    out.push_str("        $idx = $idx + 1\n");
    out.push_str("    }\n");
    out.push_str("    $env.__AS_SHELLENV_LIST = $kept\n");
    out.push_str(&format!(
        "    __as-shellenv-store-path $env.{pp} (($env.{pp}) == false)\n"
    ));
}

fn render_rollback(root_idx: usize, rule: &crate::RootRule, out: &mut String) {
    out.push_str(&format!(
        "def --env __as-shellenv-rollback-{root_idx} [] {{\n"
    ));
    for (op_idx, op) in rule.ops.iter().enumerate() {
        let pp = state_var(root_idx, op_idx, "PP");
        let pv = state_var(root_idx, op_idx, "PV");
        match op {
            EnvOp::Set { name, value } => {
                let name = name.as_str();
                out.push_str(&format!(
                    "    # restore {name} only if still the applied value\n"
                ));
                out.push_str(&format!("    if \"{name}\" in $env {{\n"));
                out.push_str(&format!("        if $env.{name} == {} {{\n", raw(value)));
                out.push_str(&format!("            if $env.{pp} {{\n"));
                out.push_str(&format!("                $env.{name} = $env.{pv}\n"));
                out.push_str("            } else {\n");
                out.push_str(&format!("                hide-env -i {name}\n"));
                out.push_str("            }\n        }\n    }\n");
                clear_scalar(out, &pp, &pv);
            }
            EnvOp::Unset { name } => {
                let name = name.as_str();
                out.push_str(&format!("    # restore {name} only if still unset\n"));
                out.push_str(&format!("    if \"{name}\" in $env {{ }} else {{\n"));
                out.push_str(&format!("        if $env.{pp} {{\n"));
                out.push_str(&format!("            $env.{name} = $env.{pv}\n"));
                out.push_str("        }\n    }\n");
                clear_scalar(out, &pp, &pv);
            }
            EnvOp::PathPrepend { .. } => {
                let ins = state_var(root_idx, op_idx, "INS");
                render_path_rollback(out, &pp, &pv, &ins, "__as-shellenv-remove-first");
                out.push_str(&format!("    $env.{ins} = \"\"\n"));
            }
            EnvOp::PathAppend { .. } => {
                let ins = state_var(root_idx, op_idx, "INS");
                render_path_rollback(out, &pp, &pv, &ins, "__as-shellenv-remove-last");
                out.push_str(&format!("    $env.{ins} = \"\"\n"));
            }
            EnvOp::PathRemove { .. } => {
                let rem_idx = state_var(root_idx, op_idx, "REM_IDX");
                let rem_val = state_var(root_idx, op_idx, "REM_VAL");
                out.push_str(
                    "    mut cur_unset = false\n    if \"PATH\" in $env { } else { $cur_unset = true }\n",
                );
                out.push_str("    __as-shellenv-list-from-path\n");
                out.push_str(&format!("    __as-shellenv-split-block $env.{rem_val}\n"));
                out.push_str(&format!("    __as-shellenv-split-idxs $env.{rem_idx}\n"));
                out.push_str("    mut k = 0\n");
                out.push_str("    while $k < ($env.__AS_SHELLENV_BLOCK | length) {\n");
                out.push_str("        let val = ($env.__AS_SHELLENV_BLOCK | get $k)\n");
                out.push_str("        let tn = (__as-shellenv-norm $val)\n        mut rec = 1\n        mut j = 0\n");
                out.push_str(
                    "        while $j < $k {\n            if (__as-shellenv-norm ($env.__AS_SHELLENV_BLOCK | get $j)) == $tn { $rec = $rec + 1 }\n            $j = $j + 1\n        }\n",
                );
                out.push_str("        if (__as-shellenv-count-equal $tn) < $rec {\n");
                out.push_str(
                    "            __as-shellenv-insert-at ($env.__AS_SHELLENV_IDXS | get $k) $val\n",
                );
                out.push_str("        }\n");
                out.push_str("        $k = $k + 1\n");
                out.push_str("    }\n");
                out.push_str(&format!(
                    "    __as-shellenv-store-path $env.{pp} $cur_unset\n"
                ));
                clear_scalar(out, &pp, &pv);
                out.push_str(&format!(
                    "    $env.{rem_idx} = \"\"\n    $env.{rem_val} = \"\"\n"
                ));
            }
        }
    }
    out.push_str("}\n\n");
}

fn render_path_rollback(out: &mut String, pp: &str, pv: &str, ins: &str, remove_fn: &str) {
    out.push_str(
        "    mut cur_unset = false\n    if \"PATH\" in $env { } else { $cur_unset = true }\n",
    );
    out.push_str("    __as-shellenv-list-from-path\n");
    out.push_str(&format!("    __as-shellenv-split-block $env.{ins}\n"));
    out.push_str("    for el in $env.__AS_SHELLENV_BLOCK {\n");
    out.push_str(&format!("        {remove_fn} $el\n"));
    out.push_str("    }\n");
    out.push_str(&format!(
        "    __as-shellenv-store-path $env.{pp} $cur_unset\n"
    ));
    clear_scalar(out, pp, pv);
}

fn render_reconcile(plan: &ValidatedPlan, out: &mut String) {
    let ordered = ordered_root_indices(plan);
    out.push_str("def --env __as-shellenv-reconcile [] {\n");
    out.push_str("    mut cwd = \"\"\n");
    out.push_str("    try { $cwd = (^realpath $env.PWD | str trim) } catch { $cwd = \"\" }\n");
    out.push_str("    mut desired = []\n");
    out.push_str("    if $cwd != \"\" {\n");
    for &idx in &ordered {
        let root = plan.roots()[idx].root.to_str().unwrap_or_default();
        out.push_str(&format!(
            "        if (__as-shellenv-matches $cwd {}) {{ $desired = ($desired | append {idx}) }}\n",
            raw(root)
        ));
    }
    out.push_str("    }\n");
    out.push_str("    mut prefix = 0\n");
    out.push_str(
        "    while (($prefix < ($env.__AS_SHELLENV_STACK | length)) and ($prefix < ($desired | length))) {\n",
    );
    out.push_str(
        "        if (($env.__AS_SHELLENV_STACK | get $prefix) == ($desired | get $prefix)) { $prefix = $prefix + 1 } else { break }\n",
    );
    out.push_str("    }\n");
    out.push_str("    mut i = ($env.__AS_SHELLENV_STACK | length) - 1\n");
    out.push_str("    while $i >= $prefix {\n");
    out.push_str("        match ($env.__AS_SHELLENV_STACK | get $i) {\n");
    for root_idx in 0..plan.roots().len() {
        out.push_str(&format!(
            "            {root_idx} => {{ __as-shellenv-rollback-{root_idx} }},\n"
        ));
    }
    out.push_str("            _ => {}\n        }\n");
    out.push_str("        $env.__AS_SHELLENV_STACK = ($env.__AS_SHELLENV_STACK | drop 1)\n");
    out.push_str("        $i = $i - 1\n");
    out.push_str("    }\n");
    out.push_str("    while $prefix < ($desired | length) {\n");
    out.push_str("        let root = ($desired | get $prefix)\n");
    out.push_str("        match $root {\n");
    for root_idx in 0..plan.roots().len() {
        out.push_str(&format!(
            "            {root_idx} => {{ __as-shellenv-apply-{root_idx} }},\n"
        ));
    }
    out.push_str("            _ => {}\n        }\n");
    out.push_str("        $env.__AS_SHELLENV_STACK = ($env.__AS_SHELLENV_STACK | append $root)\n");
    out.push_str("        $prefix = $prefix + 1\n");
    out.push_str("    }\n");
    out.push_str("}\n\n");
}

const CD_AND_HOOK: &str = r##"# Explicit entry: change directory, then reconcile immediately. A failed
# cd raises an error, so the reconcile line below it never runs and the
# environment and frame stack are left exactly as they were.
def --env shellenv-cd [path: string] {
    cd $path
    __as-shellenv-reconcile
}

# Registration: append one closure to the env_change PWD hook list, exactly
# once per session (marker variable). String hooks are re-parsed on every
# run as dynamic code, so they are deliberately not used. env_change
# hooks are interactive-only: `nu script.nu` and `nu -c` never fire them.
if ("__AS_SHELLENV_INSTALLED" in $env) == false {
    $env.__AS_SHELLENV_INSTALLED = true
    let existing = ($env.config.hooks.env_change | get -i PWD | default [])
    $env.config.hooks.env_change.PWD = ($existing | append {|before, after| __as-shellenv-reconcile })
}
"##;

const HELPERS: &str = r##"# --- helpers -------------------------------------------------------------
# Lexical normalization for PATH equality over POSIX-style paths.
def __as-shellenv-norm [entry: string] {
    if $entry == "" {
        return ""
    }
    let is_abs = ($entry | str starts-with "/")
    mut parts = []
    for part in ($entry | split row "/") {
        if $part == "" or $part == "." {
            continue
        } else if $part == ".." {
            if ($parts | length) > 0 {
                $parts = ($parts | enumerate | where index < (($parts | length) - 1) | each {|e| $e.item })
            }
        } else {
            $parts = ($parts | append $part)
        }
    }
    mut joined = ($parts | str join "/")
    if $is_abs {
        $joined = ("/" ++ $joined)
    }
    $joined
}

def __as-shellenv-matches [cwd: string, root: string] {
    let c = (__as-shellenv-norm $cwd)
    let r = (__as-shellenv-norm $root)
    if $c == $r {
        return true
    }
    if $r == "/" {
        return ($c | str starts-with "/")
    }
    $c | str starts-with ($r ++ "/")
}

def __as-shellenv-list-contains [entry: string] {
    let target = (__as-shellenv-norm $entry)
    ($env.__AS_SHELLENV_LIST | any {|el| (__as-shellenv-norm $el) == $target })
}

def __as-shellenv-block-contains [entry: string] {
    let target = (__as-shellenv-norm $entry)
    ($env.__AS_SHELLENV_BLOCK | any {|el| (__as-shellenv-norm $el) == $target })
}

def --env __as-shellenv-list-from-path [] {
    if "PATH" in $env {
        $env.__AS_SHELLENV_LIST = $env.PATH
    } else {
        $env.__AS_SHELLENV_LIST = []
    }
}

def --env __as-shellenv-store-path [prior_present: bool, cur_unset: bool] {
    if ($env.__AS_SHELLENV_LIST | length) == 0 {
        if (($prior_present == false) or ($cur_unset)) {
            hide-env -i PATH
        } else {
            $env.PATH = []
        }
    } else {
        $env.PATH = $env.__AS_SHELLENV_LIST
    }
}

def __as-shellenv-count-equal [target: string] {
    mut count = 0
    for el in $env.__AS_SHELLENV_LIST {
        if (__as-shellenv-norm $el) == $target {
            $count = $count + 1
        }
    }
    $count
}

def --env __as-shellenv-split-block [text: string] {
    if $text == "" {
        $env.__AS_SHELLENV_BLOCK = []
    } else {
        $env.__AS_SHELLENV_BLOCK = ($text | split row (char esep))
    }
}

def --env __as-shellenv-split-idxs [text: string] {
    if $text == "" {
        $env.__AS_SHELLENV_IDXS = []
    } else {
        $env.__AS_SHELLENV_IDXS = ($text | split row (char esep) | each {|x| $x | into int })
    }
}

def --env __as-shellenv-remove-first [entry: string] {
    let target = (__as-shellenv-norm $entry)
    mut kept = []
    mut removed = false
    for el in $env.__AS_SHELLENV_LIST {
        if (($removed == false) and ((__as-shellenv-norm $el) == $target)) {
            $removed = true
            continue
        }
        $kept = ($kept | append $el)
    }
    $env.__AS_SHELLENV_LIST = $kept
}

def --env __as-shellenv-remove-last [entry: string] {
    let target = (__as-shellenv-norm $entry)
    mut kept = []
    mut removed = false
    for el in ($env.__AS_SHELLENV_LIST | reverse) {
        if (($removed == false) and ((__as-shellenv-norm $el) == $target)) {
            $removed = true
            continue
        }
        $kept = ($kept | append $el)
    }
    $env.__AS_SHELLENV_LIST = ($kept | reverse)
}

def --env __as-shellenv-insert-at [index: int, value: string] {
    mut kept = []
    mut pos = 0
    for el in $env.__AS_SHELLENV_LIST {
        if $pos == $index {
            $kept = ($kept | append $value)
        }
        $kept = ($kept | append $el)
        $pos = $pos + 1
    }
    if $index >= $pos {
        $kept = ($kept | append $value)
    }
    $env.__AS_SHELLENV_LIST = $kept
}

# --- end helpers ---------------------------------------------------------
"##;
