//! Fish integration generation. Runtime-untested in the measurement
//! environment (no fish binary there); see the crate README. The semantics
//! mirror the POSIX generators: desired-state reconciliation from the
//! physical `PWD`, delta-based rollback, one `--on-variable PWD` function
//! (redefinition on re-source replaces, never duplicates).

use crate::render::{fish_single_quote, header, ordered_root_indices};
use crate::{EnvOp, Shell, ValidatedPlan};

pub(crate) fn render(plan: &ValidatedPlan) -> String {
    let mut out = header(Shell::Fish);
    out.push_str(
        "# Opt-in: copy this file to ~/.config/fish/conf.d/ (fish sources it at startup).\n",
    );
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

fn render_state_init(plan: &ValidatedPlan, out: &mut String) {
    out.push_str("set -g __AS_SHELLENV_STACK\n");
    out.push_str("set -g __AS_SHELLENV_LIST\nset -g __AS_SHELLENV_BLOCK\n");
    out.push_str("set -g __AS_SHELLENV_KEPT\nset -g __AS_SHELLENV_IDXS\n");
    out.push_str("set -g __AS_SHELLENV_NORM ''\nset -g __AS_SHELLENV_COUNT 0\n");
    for (root_idx, rule) in plan.roots().iter().enumerate() {
        for (op_idx, op) in rule.ops.iter().enumerate() {
            out.push_str(&format!("set -g {} 0\n", state_var(root_idx, op_idx, "PP")));
            out.push_str(&format!(
                "set -g {} ''\n",
                state_var(root_idx, op_idx, "PV")
            ));
            match op {
                EnvOp::PathPrepend { .. } | EnvOp::PathAppend { .. } => {
                    out.push_str(&format!(
                        "set -g {} ''\n",
                        state_var(root_idx, op_idx, "INS")
                    ));
                }
                EnvOp::PathRemove { .. } => {
                    out.push_str(&format!(
                        "set -g {} ''\n",
                        state_var(root_idx, op_idx, "REM_IDX")
                    ));
                    out.push_str(&format!(
                        "set -g {} ''\n",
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
    out.push_str(&format!("    if set -q {name}\n"));
    out.push_str(&format!("        set -g {pp} 1\n"));
    out.push_str(&format!("        set -g {pv} ${name}\n"));
    out.push_str("    else\n");
    out.push_str(&format!("        set -g {pp} 0\n"));
    out.push_str(&format!("        set -g {pv} ''\n"));
    out.push_str("    end\n");
}

fn clear_scalar(out: &mut String, pp: &str, pv: &str) {
    out.push_str(&format!("    set -g {pp} 0\n    set -g {pv} ''\n"));
}

fn render_apply(root_idx: usize, rule: &crate::RootRule, out: &mut String) {
    out.push_str(&format!("function __as_shellenv_apply_{root_idx}\n"));
    for (op_idx, op) in rule.ops.iter().enumerate() {
        let pp = state_var(root_idx, op_idx, "PP");
        let pv = state_var(root_idx, op_idx, "PV");
        match op {
            EnvOp::Set { name, value } => {
                let name = name.as_str();
                out.push_str(&format!("    # set {name}\n"));
                record_prior(out, &pp, &pv, name);
                out.push_str(&format!(
                    "    set -gx {name} {}\n",
                    fish_single_quote(value)
                ));
            }
            EnvOp::Unset { name } => {
                let name = name.as_str();
                out.push_str(&format!("    # unset {name}\n"));
                record_prior(out, &pp, &pv, name);
                out.push_str(&format!("    set -e {name}\n"));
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
    out.push_str("end\n\n");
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
    out.push_str("    __as_shellenv_list_from_path\n    set -g __AS_SHELLENV_BLOCK\n");
    out.push_str(&format!("    set -g {ins} ''\n"));
    for entry in entries {
        let quoted = fish_single_quote(entry.to_str().unwrap_or_default());
        out.push_str(&format!(
            "    if not __as_shellenv_list_contains {quoted}\n"
        ));
        out.push_str(&format!(
            "        if not __as_shellenv_block_contains {quoted}\n"
        ));
        out.push_str(&format!(
            "            set -g __AS_SHELLENV_BLOCK $__AS_SHELLENV_BLOCK {quoted}\n"
        ));
        out.push_str(&format!("            if test -n \"${ins}\"\n"));
        out.push_str(&format!("                set -g {ins} \"${ins}:\"\n"));
        out.push_str("            end\n");
        out.push_str(&format!("            set -g {ins} \"${ins}\"{quoted}\n"));
        out.push_str("        end\n    end\n");
    }
    out.push_str("    if test (count $__AS_SHELLENV_BLOCK) -gt 0\n");
    out.push_str("        if test (count $__AS_SHELLENV_LIST) -gt 0\n");
    if prepend {
        out.push_str(
            "            set -g __AS_SHELLENV_LIST $__AS_SHELLENV_BLOCK $__AS_SHELLENV_LIST\n",
        );
    } else {
        out.push_str(
            "            set -g __AS_SHELLENV_LIST $__AS_SHELLENV_LIST $__AS_SHELLENV_BLOCK\n",
        );
    }
    out.push_str("        else\n");
    out.push_str("            set -g __AS_SHELLENV_LIST $__AS_SHELLENV_BLOCK\n");
    out.push_str("        end\n    end\n");
    out.push_str(&format!(
        "    __as_shellenv_store_path ${pp} (math 1 - ${pp})\n"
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
    out.push_str("    __as_shellenv_list_from_path\n    set -g __AS_SHELLENV_KEPT\n");
    out.push_str(&format!(
        "    set -g {rem_idx} ''\n    set -g {rem_val} ''\n"
    ));
    out.push_str("    set -l __as_i 1\n");
    out.push_str("    for __as_el in $__AS_SHELLENV_LIST\n");
    out.push_str("        __as_shellenv_norm $__as_el\n");
    out.push_str("        set -l __as_cur_norm $__AS_SHELLENV_NORM\n");
    out.push_str("        set -l __as_keep 1\n");
    for entry in entries {
        let quoted = fish_single_quote(entry.to_str().unwrap_or_default());
        out.push_str(&format!("        __as_shellenv_norm {quoted}\n"));
        out.push_str(
            "        if test \"$__as_cur_norm\" = \"$__AS_SHELLENV_NORM\"\n            set __as_keep 0\n        end\n",
        );
    }
    out.push_str("        if test $__as_keep -eq 1\n");
    out.push_str("            set -g __AS_SHELLENV_KEPT $__AS_SHELLENV_KEPT $__as_el\n");
    out.push_str("        else\n");
    out.push_str(&format!("            if test -n \"${rem_idx}\"\n"));
    out.push_str(&format!(
        "                set -g {rem_idx} \"${rem_idx}:\"\n                set -g {rem_val} \"${rem_val}:\"\n"
    ));
    out.push_str("            end\n");
    out.push_str(&format!(
        "            set -g {rem_idx} \"${rem_idx}\"(math $__as_i - 1)\n"
    ));
    out.push_str(&format!(
        "            set -g {rem_val} \"${rem_val}$__as_el\"\n"
    ));
    out.push_str("        end\n");
    out.push_str("        set __as_i (math $__as_i + 1)\n");
    out.push_str("    end\n");
    out.push_str("    set -g __AS_SHELLENV_LIST $__AS_SHELLENV_KEPT\n");
    out.push_str(&format!(
        "    __as_shellenv_store_path ${pp} (math 1 - ${pp})\n"
    ));
}

fn render_rollback(root_idx: usize, rule: &crate::RootRule, out: &mut String) {
    out.push_str(&format!("function __as_shellenv_rollback_{root_idx}\n"));
    for (op_idx, op) in rule.ops.iter().enumerate() {
        let pp = state_var(root_idx, op_idx, "PP");
        let pv = state_var(root_idx, op_idx, "PV");
        match op {
            EnvOp::Set { name, value } => {
                let name = name.as_str();
                out.push_str(&format!(
                    "    # restore {name} only if still the applied value\n"
                ));
                out.push_str(&format!("    if set -q {name}\n"));
                out.push_str(&format!(
                    "        if test (string join : ${name}) = {}\n",
                    fish_single_quote(value)
                ));
                out.push_str(&format!("            if test \"${pp}\" = \"1\"\n"));
                out.push_str(&format!("                set -gx {name} ${pv}\n"));
                out.push_str("            else\n");
                out.push_str(&format!("                set -e {name}\n"));
                out.push_str("            end\n        end\n    end\n");
                clear_scalar(out, &pp, &pv);
            }
            EnvOp::Unset { name } => {
                let name = name.as_str();
                out.push_str(&format!("    # restore {name} only if still unset\n"));
                out.push_str(&format!("    if not set -q {name}\n"));
                out.push_str(&format!("        if test \"${pp}\" = \"1\"\n"));
                out.push_str(&format!("            set -gx {name} ${pv}\n"));
                out.push_str("        end\n    end\n");
                clear_scalar(out, &pp, &pv);
            }
            EnvOp::PathPrepend { .. } => {
                let ins = state_var(root_idx, op_idx, "INS");
                render_path_rollback(out, &pp, &pv, &ins, "remove_first");
                out.push_str(&format!("    set -g {ins} ''\n"));
            }
            EnvOp::PathAppend { .. } => {
                let ins = state_var(root_idx, op_idx, "INS");
                render_path_rollback(out, &pp, &pv, &ins, "remove_last");
                out.push_str(&format!("    set -g {ins} ''\n"));
            }
            EnvOp::PathRemove { .. } => {
                let rem_idx = state_var(root_idx, op_idx, "REM_IDX");
                let rem_val = state_var(root_idx, op_idx, "REM_VAL");
                out.push_str("    set -l __as_cur_unset 0\n");
                out.push_str("    if not set -q PATH\n        set __as_cur_unset 1\n    end\n");
                out.push_str("    __as_shellenv_list_from_path\n");
                out.push_str(&format!("    __as_shellenv_split_block ${rem_val}\n"));
                out.push_str(&format!("    __as_shellenv_split_idxs ${rem_idx}\n"));
                out.push_str("    set -l __as_k 1\n");
                out.push_str("    while test $__as_k -le (count $__AS_SHELLENV_BLOCK)\n");
                out.push_str("        set -l __as_val $__AS_SHELLENV_BLOCK[$__as_k]\n");
                out.push_str("        __as_shellenv_norm $__as_val\n");
                out.push_str("        set -l __as_tn $__AS_SHELLENV_NORM\n");
                out.push_str("        set -l __as_rec_n 1\n        set -l __as_j 1\n");
                out.push_str("        while test $__as_j -lt $__as_k\n");
                out.push_str("            __as_shellenv_norm $__AS_SHELLENV_BLOCK[$__as_j]\n");
                out.push_str(
                    "            if test \"$__AS_SHELLENV_NORM\" = \"$__as_tn\"\n                set __as_rec_n (math $__as_rec_n + 1)\n            end\n",
                );
                out.push_str("            set __as_j (math $__as_j + 1)\n        end\n");
                out.push_str("        __as_shellenv_count_equal $__as_tn\n");
                out.push_str("        if test $__AS_SHELLENV_COUNT -lt $__as_rec_n\n");
                out.push_str(
                    "            __as_shellenv_insert_at $__AS_SHELLENV_IDXS[$__as_k] $__as_val\n",
                );
                out.push_str("        end\n");
                out.push_str("        set __as_k (math $__as_k + 1)\n");
                out.push_str("    end\n");
                out.push_str(&format!(
                    "    __as_shellenv_store_path ${pp} $__as_cur_unset\n"
                ));
                clear_scalar(out, &pp, &pv);
                out.push_str(&format!(
                    "    set -g {rem_idx} ''\n    set -g {rem_val} ''\n"
                ));
            }
        }
    }
    out.push_str("end\n\n");
}

fn render_path_rollback(out: &mut String, pp: &str, pv: &str, ins: &str, remove_fn: &str) {
    out.push_str("    set -l __as_cur_unset 0\n");
    out.push_str("    if not set -q PATH\n        set __as_cur_unset 1\n    end\n");
    out.push_str("    __as_shellenv_list_from_path\n");
    out.push_str(&format!("    __as_shellenv_split_block ${ins}\n"));
    out.push_str("    if test (count $__AS_SHELLENV_BLOCK) -gt 0\n");
    out.push_str("        for __as_el in $__AS_SHELLENV_BLOCK\n");
    out.push_str(&format!("            __as_shellenv_{remove_fn} $__as_el\n"));
    out.push_str("        end\n    end\n");
    out.push_str(&format!(
        "    __as_shellenv_store_path ${pp} $__as_cur_unset\n"
    ));
    clear_scalar(out, pp, pv);
}

fn render_reconcile(plan: &ValidatedPlan, out: &mut String) {
    let ordered = ordered_root_indices(plan);
    out.push_str("function __as_shellenv_reconcile\n");
    out.push_str("    set -l __as_cwd (pwd -P 2>/dev/null)\n");
    out.push_str("    set -l __as_desired\n");
    out.push_str("    if test -n \"$__as_cwd\"\n");
    for &idx in &ordered {
        let root = plan.roots()[idx].root.to_str().unwrap_or_default();
        out.push_str(&format!(
            "        if __as_shellenv_matches $__as_cwd {}\n            set __as_desired $__as_desired {idx}\n        end\n",
            fish_single_quote(root)
        ));
    }
    out.push_str("    end\n");
    out.push_str("    set -l __as_prefix 0\n");
    out.push_str(
        "    while test (count $__AS_SHELLENV_STACK) -gt $__as_prefix; and test (count $__as_desired) -gt $__as_prefix\n",
    );
    out.push_str("        set -l __as_i (math $__as_prefix + 1)\n");
    out.push_str(
        "        if test \"$__AS_SHELLENV_STACK[$__as_i]\" = \"$__as_desired[$__as_i]\"\n",
    );
    out.push_str("            set __as_prefix (math $__as_prefix + 1)\n");
    out.push_str("        else\n            break\n        end\n    end\n");
    // Pop beyond the common prefix, innermost first.
    out.push_str("    while test (count $__AS_SHELLENV_STACK) -gt $__as_prefix\n");
    out.push_str("        set -l __as_top $__AS_SHELLENV_STACK[(count $__AS_SHELLENV_STACK)]\n");
    out.push_str("        switch $__as_top\n");
    for root_idx in 0..plan.roots().len() {
        out.push_str(&format!(
            "            case {root_idx}\n                __as_shellenv_rollback_{root_idx}\n"
        ));
    }
    out.push_str("        end\n");
    out.push_str("        set -l __as_new_stack\n");
    out.push_str("        set -l __as_i 1\n");
    out.push_str(
        "        while test $__as_i -lt (count $__AS_SHELLENV_STACK)\n            set __as_new_stack $__as_new_stack $__AS_SHELLENV_STACK[$__as_i]\n            set __as_i (math $__as_i + 1)\n        end\n",
    );
    out.push_str("        set -g __AS_SHELLENV_STACK $__as_new_stack\n");
    out.push_str("    end\n");
    // Push newly matched roots, outermost first.
    out.push_str(
        "    while test $__as_prefix -lt (count $__as_desired)\n        set __as_prefix (math $__as_prefix + 1)\n",
    );
    out.push_str("        set -l __as_root $__as_desired[$__as_prefix]\n");
    out.push_str("        switch $__as_root\n");
    for root_idx in 0..plan.roots().len() {
        out.push_str(&format!(
            "            case {root_idx}\n                __as_shellenv_apply_{root_idx}\n"
        ));
    }
    out.push_str("        end\n");
    out.push_str("        set -g __AS_SHELLENV_STACK $__AS_SHELLENV_STACK $__as_root\n    end\n");
    out.push_str("end\n\n");
}

const CD_AND_HOOK: &str = r##"# Explicit entry: change directory, then reconcile immediately. A failed
# cd returns its own status and reconciles nothing.
function shellenv-cd
    builtin cd $argv; or return $status
    __as_shellenv_reconcile
end

# Registration: one --on-variable PWD function. Fish documents no timing
# guarantee for variable events and may coalesce values; reconciliation
# always recomputes from the current PWD, so that is harmless. Redefining
# the function on re-source replaces it instead of stacking duplicates.
function __as_shellenv_on_pwd_change --on-variable PWD
    __as_shellenv_reconcile
end
"##;

const HELPERS: &str = r##"# --- helpers -------------------------------------------------------------
# Lexical normalization for PATH equality; result in $__AS_SHELLENV_NORM.
function __as_shellenv_norm
    set -l __as_in $argv[1]
    set -l __as_abs 0
    if string match -q -- '/*' $__as_in
        set __as_abs 1
    end
    set -l __as_parts
    for __as_part in (string split / $__as_in)
        if test "$__as_part" = "" -o "$__as_part" = "."
        else if test "$__as_part" = ".."
            if test (count $__as_parts) -gt 0
                set -l __as_new_parts
                set -l __as_i 1
                while test $__as_i -lt (count $__as_parts)
                    set __as_new_parts $__as_new_parts $__as_parts[$__as_i]
                    set __as_i (math $__as_i + 1)
                end
                set __as_parts $__as_new_parts
            end
        else
            set __as_parts $__as_parts $__as_part
        end
    end
    set -l __as_joined (string join / $__as_parts)
    if test $__as_abs -eq 1
        set -g __AS_SHELLENV_NORM "/$__as_joined"
    else
        set -g __AS_SHELLENV_NORM $__as_joined
    end
end

function __as_shellenv_list_from_path
    set -g __AS_SHELLENV_LIST
    if set -q PATH
        if test (count $PATH) -eq 1; and test "$PATH[1]" = ""
        else
            set -g __AS_SHELLENV_LIST $PATH
        end
    end
end

function __as_shellenv_store_path
    if test (count $__AS_SHELLENV_LIST) -eq 0
        if test "$argv[1]" = "0"; or test "$argv[2]" = "1"
            set -e PATH
        else
            set -gx PATH ''
        end
    else
        set -gx PATH $__AS_SHELLENV_LIST
    end
end

function __as_shellenv_list_contains
    __as_shellenv_norm $argv[1]
    set -l __as_tn $__AS_SHELLENV_NORM
    for __as_el in $__AS_SHELLENV_LIST
        __as_shellenv_norm $__as_el
        if test "$__AS_SHELLENV_NORM" = "$__as_tn"
            return 0
        end
    end
    return 1
end

function __as_shellenv_block_contains
    __as_shellenv_norm $argv[1]
    set -l __as_tn $__AS_SHELLENV_NORM
    for __as_el in $__AS_SHELLENV_BLOCK
        __as_shellenv_norm $__as_el
        if test "$__AS_SHELLENV_NORM" = "$__as_tn"
            return 0
        end
    end
    return 1
end

function __as_shellenv_count_equal
    set -g __AS_SHELLENV_COUNT 0
    for __as_el in $__AS_SHELLENV_LIST
        __as_shellenv_norm $__as_el
        if test "$__AS_SHELLENV_NORM" = "$argv[1]"
            set -g __AS_SHELLENV_COUNT (math $__AS_SHELLENV_COUNT + 1)
        end
    end
end

function __as_shellenv_split_block
    set -g __AS_SHELLENV_BLOCK
    if test -n "$argv[1]"
        set -g __AS_SHELLENV_BLOCK (string split : $argv[1])
    end
end

function __as_shellenv_split_idxs
    set -g __AS_SHELLENV_IDXS
    if test -n "$argv[1]"
        set -g __AS_SHELLENV_IDXS (string split : $argv[1])
    end
end

function __as_shellenv_matches
    if test "$argv[2]" = "/"
        return 0
    end
    if test "$argv[1]" = "$argv[2]"
        return 0
    end
    set -l __as_prefix "$argv[2]/"
    test (string sub -s 1 -l (string length $__as_prefix) -- $argv[1]) = $__as_prefix
end

function __as_shellenv_remove_first
    __as_shellenv_norm $argv[1]
    set -l __as_tn $__AS_SHELLENV_NORM
    set -g __AS_SHELLENV_KEPT
    set -l __as_removed 0
    for __as_el in $__AS_SHELLENV_LIST
        if test $__as_removed -eq 0
            __as_shellenv_norm $__as_el
            if test "$__AS_SHELLENV_NORM" = "$__as_tn"
                set __as_removed 1
                continue
            end
        end
        set -g __AS_SHELLENV_KEPT $__AS_SHELLENV_KEPT $__as_el
    end
    set -g __AS_SHELLENV_LIST $__AS_SHELLENV_KEPT
end

function __as_shellenv_remove_last
    __as_shellenv_norm $argv[1]
    set -l __as_tn $__AS_SHELLENV_NORM
    set -g __AS_SHELLENV_KEPT
    set -l __as_removed 0
    set -l __as_i (count $__AS_SHELLENV_LIST)
    while test $__as_i -ge 1
        set -l __as_el $__AS_SHELLENV_LIST[$__as_i]
        if test $__as_removed -eq 0
            __as_shellenv_norm $__as_el
            if test "$__AS_SHELLENV_NORM" = "$__as_tn"
                set __as_removed 1
                set __as_i (math $__as_i - 1)
                continue
            end
        end
        set -g __AS_SHELLENV_KEPT $__AS_SHELLENV_KEPT $__as_el
        set __as_i (math $__as_i - 1)
    end
    set -g __AS_SHELLENV_LIST
    set __as_i (count $__AS_SHELLENV_KEPT)
    while test $__as_i -ge 1
        set -g __AS_SHELLENV_LIST $__AS_SHELLENV_LIST $__AS_SHELLENV_KEPT[$__as_i]
        set __as_i (math $__as_i - 1)
    end
end

function __as_shellenv_insert_at
    set -l __as_idx $argv[1]
    set -l __as_val $argv[2]
    set -g __AS_SHELLENV_KEPT
    set -l __as_pos 1
    for __as_el in $__AS_SHELLENV_LIST
        if test $__as_pos -eq (math $__as_idx + 1)
            set -g __AS_SHELLENV_KEPT $__AS_SHELLENV_KEPT $__as_val
        end
        set -g __AS_SHELLENV_KEPT $__AS_SHELLENV_KEPT $__as_el
        set __as_pos (math $__as_pos + 1)
    end
    if test $__as_idx -ge (math $__as_pos - 1)
        set -g __AS_SHELLENV_KEPT $__AS_SHELLENV_KEPT $__as_val
    end
    set -g __AS_SHELLENV_LIST $__AS_SHELLENV_KEPT
end

# --- end helpers ---------------------------------------------------------
"##;
