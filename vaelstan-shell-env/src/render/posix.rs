//! Bash and zsh integration generation.
//!
//! The two shells share one reconciliation algorithm and most generated
//! text; they differ in array indexing (bash is 0-based, zsh 1-based),
//! in three helper functions that index arrays, and in hook registration
//! (`PROMPT_COMMAND` versus `chpwd_functions`/`precmd_functions`). The
//! generator below parameterizes exactly those points and unrolls one
//! apply/rollback function pair per root, so scalar names and values are
//! always quoted literals — never indirect or dynamic names.
//!
//! Semantics (identical in every generated shell):
//! - The desired stack is recomputed from the current physical directory
//!   on every reconciliation, so coalesced or skipped hook events heal at
//!   the next firing.
//! - Frames pop innermost-first and push outermost-first; only the suffix
//!   beyond the common prefix changes, which is what makes a jump out of
//!   two nested roots, or sideways between sibling roots, unwind and
//!   re-apply cleanly while an unchanged outer frame stays applied.
//! - Rollback is delta-based: a scalar `Set` restores its prior only if
//!   the current value is still the applied one, path insertions remove
//!   exactly the entries recorded at apply time, and manual edits made
//!   while inside a root survive leaving it.

use crate::render::{bash_single_quote, header, ordered_root_indices};
use crate::{EnvOp, Shell, ValidatedPlan};

/// Per-shell dialect switches for the shared POSIX-shaped generator.
struct Dialect {
    zsh: bool,
}

impl Dialect {
    /// Array subscript expression for logical (0-based) index stored in
    /// the variable `var`.
    fn subscript(&self, var: &str) -> String {
        if self.zsh {
            format!("{var} + 1")
        } else {
            var.to_string()
        }
    }
}

pub(crate) fn render(plan: &ValidatedPlan, shell: Shell) -> String {
    let dialect = Dialect {
        zsh: shell == Shell::Zsh,
    };
    let mut out = header(shell);
    if dialect.zsh {
        out.push_str(
            "# Opt-in: source this file from ~/.zshrc. Reconcile runs on chpwd and precmd.\n",
        );
    } else {
        out.push_str(
            "# Opt-in: source this file from ~/.bashrc. Reconcile runs before each prompt.\n",
        );
    }
    out.push_str("# shellenv-cd <dir> changes directory and reconciles immediately.\n\n");

    render_state_init(plan, &mut out);
    out.push_str(&helpers(&dialect));
    for (root_idx, rule) in plan.roots().iter().enumerate() {
        render_apply(root_idx, rule, &dialect, &mut out);
        render_rollback(root_idx, rule, &dialect, &mut out);
    }
    render_reconcile(plan, &dialect, &mut out);
    out.push_str(CD_FUNCTION);
    if dialect.zsh {
        out.push_str(ZSH_REGISTRATION);
    } else {
        out.push_str(BASH_REGISTRATION);
    }
    out
}

fn state_var(root_idx: usize, op_idx: usize, suffix: &str) -> String {
    format!("__AS_SHELLENV_R{root_idx}_O{op_idx}_{suffix}")
}

fn render_state_init(plan: &ValidatedPlan, out: &mut String) {
    out.push_str("__AS_SHELLENV_STACK=()\n");
    out.push_str("__AS_SHELLENV_LIST=()\n__AS_SHELLENV_BLOCK=()\n__AS_SHELLENV_KEPT=()\n");
    out.push_str("__AS_SHELLENV_IDXS=()\n__AS_SHELLENV_NORM=\"\"\n__AS_SHELLENV_JOINED=\"\"\n");
    out.push_str("__AS_SHELLENV_COUNT=0\n");
    for (root_idx, rule) in plan.roots().iter().enumerate() {
        for (op_idx, op) in rule.ops.iter().enumerate() {
            out.push_str(&format!("{}=0\n", state_var(root_idx, op_idx, "PP")));
            out.push_str(&format!("{}=\"\"\n", state_var(root_idx, op_idx, "PV")));
            match op {
                EnvOp::PathPrepend { .. } | EnvOp::PathAppend { .. } => {
                    out.push_str(&format!("{}=\"\"\n", state_var(root_idx, op_idx, "INS")));
                }
                EnvOp::PathRemove { .. } => {
                    out.push_str(&format!(
                        "{}=\"\"\n",
                        state_var(root_idx, op_idx, "REM_IDX")
                    ));
                    out.push_str(&format!(
                        "{}=\"\"\n",
                        state_var(root_idx, op_idx, "REM_VAL")
                    ));
                }
                EnvOp::Set { .. } | EnvOp::Unset { .. } => {}
            }
        }
    }
    out.push('\n');
}

/// Records the prior state (present + exact value, or unset) of variable
/// `name` into the op's state variables. Shared by every op kind; for path
/// operations `name` is `PATH`.
fn record_prior(out: &mut String, state_pp: &str, state_pv: &str, name: &str) {
    out.push_str(&format!("    if [[ -n \"${{{name}+x}}\" ]]; then\n"));
    out.push_str(&format!("        {state_pp}=1\n"));
    out.push_str(&format!("        {state_pv}=\"${name}\"\n"));
    out.push_str("    else\n");
    out.push_str(&format!("        {state_pp}=0\n"));
    out.push_str(&format!("        {state_pv}=\"\"\n"));
    out.push_str("    fi\n");
}

fn clear_scalar_state(out: &mut String, pp: &str, pv: &str) {
    out.push_str(&format!("    {pp}=0\n    {pv}=\"\"\n"));
}

fn fn_header(out: &mut String, root_idx: usize, kind: &str) {
    out.push_str(&format!(
        "__as_shellenv_{kind}_{root_idx}() {{\n    \
         local __as_i=0 __as_j=0 __as_k=0 __as_el=\"\" __as_keep=1 __as_cur_norm=\"\" \
         __as_cur_unset=0 __as_rec_n=0 __as_target_norm=\"\"\n"
    ));
}

fn render_apply(root_idx: usize, rule: &crate::RootRule, dialect: &Dialect, out: &mut String) {
    fn_header(out, root_idx, "apply");
    for (op_idx, op) in rule.ops.iter().enumerate() {
        let pp = state_var(root_idx, op_idx, "PP");
        let pv = state_var(root_idx, op_idx, "PV");
        match op {
            EnvOp::Set { name, value } => {
                out.push_str(&format!("    # set {}\n", name.as_str()));
                record_prior(out, &pp, &pv, name.as_str());
                out.push_str(&format!(
                    "    export {}={}\n",
                    name.as_str(),
                    bash_single_quote(value)
                ));
            }
            EnvOp::Unset { name } => {
                out.push_str(&format!("    # unset {}\n", name.as_str()));
                record_prior(out, &pp, &pv, name.as_str());
                out.push_str(&format!("    unset {}\n", name.as_str()));
            }
            EnvOp::PathPrepend { entries } => {
                render_path_apply(out, root_idx, op_idx, &pp, &pv, entries, true);
            }
            EnvOp::PathAppend { entries } => {
                render_path_apply(out, root_idx, op_idx, &pp, &pv, entries, false);
            }
            EnvOp::PathRemove { entries } => {
                render_path_remove_apply(out, root_idx, op_idx, &pp, &pv, entries, dialect);
            }
        }
    }
    out.push_str("}\n\n");
}

fn render_rollback(root_idx: usize, rule: &crate::RootRule, dialect: &Dialect, out: &mut String) {
    fn_header(out, root_idx, "rollback");
    for (op_idx, op) in rule.ops.iter().enumerate() {
        let pp = state_var(root_idx, op_idx, "PP");
        let pv = state_var(root_idx, op_idx, "PV");
        match op {
            EnvOp::Set { name, value } => {
                let name = name.as_str();
                out.push_str(&format!(
                    "    # restore {} only if still the applied value\n",
                    name
                ));
                out.push_str(&format!("    if [[ -n \"${{{name}+x}}\" ]]; then\n"));
                out.push_str(&format!(
                    "        if [[ \"${name}\" == {} ]]; then\n",
                    bash_single_quote(value)
                ));
                out.push_str(&format!("            if [[ \"${pp}\" == \"1\" ]]; then\n"));
                out.push_str(&format!("                export {name}=\"${pv}\"\n"));
                out.push_str("            else\n");
                out.push_str(&format!("                unset {name}\n"));
                out.push_str("            fi\n        fi\n    fi\n");
                clear_scalar_state(out, &pp, &pv);
            }
            EnvOp::Unset { name } => {
                let name = name.as_str();
                out.push_str(&format!("    # restore {} only if still unset\n", name));
                out.push_str(&format!("    if [[ -z \"${{{name}+x}}\" ]]; then\n"));
                out.push_str(&format!("        if [[ \"${pp}\" == \"1\" ]]; then\n"));
                out.push_str(&format!("            export {name}=\"${pv}\"\n"));
                out.push_str("        fi\n    fi\n");
                clear_scalar_state(out, &pp, &pv);
            }
            EnvOp::PathPrepend { .. } => {
                let ins = state_var(root_idx, op_idx, "INS");
                render_path_rollback(out, &pp, &pv, &ins, "remove_first", dialect);
                out.push_str(&format!("    {ins}=\"\"\n"));
            }
            EnvOp::PathAppend { .. } => {
                let ins = state_var(root_idx, op_idx, "INS");
                render_path_rollback(out, &pp, &pv, &ins, "remove_last", dialect);
                out.push_str(&format!("    {ins}=\"\"\n"));
            }
            EnvOp::PathRemove { .. } => {
                let rem_idx = state_var(root_idx, op_idx, "REM_IDX");
                let rem_val = state_var(root_idx, op_idx, "REM_VAL");
                render_path_remove_rollback(out, &pp, &pv, &rem_idx, &rem_val, dialect);
                out.push_str(&format!("    {rem_idx}=\"\"\n    {rem_val}=\"\"\n"));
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
    out.push_str("    __as_shellenv_list_from_path\n    __AS_SHELLENV_BLOCK=()\n");
    out.push_str(&format!("    {ins}=\"\"\n"));
    for entry in entries {
        let text = entry.to_str().unwrap_or_default();
        let quoted = bash_single_quote(text);
        out.push_str(&format!(
            "    if ! __as_shellenv_list_contains {quoted}; then\n"
        ));
        out.push_str(&format!(
            "        if ! __as_shellenv_block_contains {quoted}; then\n"
        ));
        out.push_str(&format!("            __AS_SHELLENV_BLOCK+=({quoted})\n"));
        out.push_str(&format!(
            "            if [[ -n \"${ins}\" ]]; then {ins}+=\":\"; fi\n"
        ));
        out.push_str(&format!("            {ins}+={quoted}\n"));
        out.push_str("        fi\n    fi\n");
    }
    out.push_str("    if (( ${#__AS_SHELLENV_BLOCK[@]} > 0 )); then\n");
    out.push_str("        if (( ${#__AS_SHELLENV_LIST[@]} > 0 )); then\n");
    if prepend {
        out.push_str(
            "            __AS_SHELLENV_LIST=(\"${__AS_SHELLENV_BLOCK[@]}\" \"${__AS_SHELLENV_LIST[@]}\")\n",
        );
    } else {
        out.push_str(
            "            __AS_SHELLENV_LIST=(\"${__AS_SHELLENV_LIST[@]}\" \"${__AS_SHELLENV_BLOCK[@]}\")\n",
        );
    }
    out.push_str("        else\n");
    out.push_str("            __AS_SHELLENV_LIST=(\"${__AS_SHELLENV_BLOCK[@]}\")\n");
    out.push_str("        fi\n    fi\n");
    out.push_str(&format!(
        "    __as_shellenv_store_path \"${pp}\" \"$((1 - {pp}))\"\n"
    ));
}

fn render_path_remove_apply(
    out: &mut String,
    root_idx: usize,
    op_idx: usize,
    pp: &str,
    pv: &str,
    entries: &[std::path::PathBuf],
    dialect: &Dialect,
) {
    let rem_idx = state_var(root_idx, op_idx, "REM_IDX");
    let rem_val = state_var(root_idx, op_idx, "REM_VAL");
    out.push_str("    # path-remove PATH\n");
    record_prior(out, pp, pv, "PATH");
    out.push_str("    __as_shellenv_list_from_path\n    __AS_SHELLENV_KEPT=()\n");
    out.push_str(&format!("    {rem_idx}=\"\"\n    {rem_val}=\"\"\n"));
    if dialect.zsh {
        out.push_str("    for ((__as_i = 1; __as_i <= ${#__AS_SHELLENV_LIST[@]}; __as_i++)); do\n");
    } else {
        out.push_str("    for ((__as_i = 0; __as_i < ${#__AS_SHELLENV_LIST[@]}; __as_i++)); do\n");
    }
    out.push_str("        __as_shellenv_norm \"${__AS_SHELLENV_LIST[__as_i]}\"\n");
    out.push_str("        __as_cur_norm=\"$__AS_SHELLENV_NORM\"\n        __as_keep=1\n");
    for entry in entries {
        let text = entry.to_str().unwrap_or_default();
        out.push_str(&format!(
            "        __as_shellenv_norm {}\n",
            bash_single_quote(text)
        ));
        out.push_str(
            "        if [[ \"$__as_cur_norm\" == \"$__AS_SHELLENV_NORM\" ]]; then __as_keep=0; fi\n",
        );
    }
    out.push_str("        if (( __as_keep )); then\n");
    out.push_str("            __AS_SHELLENV_KEPT+=(\"${__AS_SHELLENV_LIST[__as_i]}\")\n");
    out.push_str("        else\n");
    out.push_str(&format!(
        "            if [[ -n \"${rem_idx}\" ]]; then {rem_idx}+=\":\"; {rem_val}+=\":\"; fi\n"
    ));
    if dialect.zsh {
        out.push_str(&format!("            {rem_idx}+=\"$((__as_i - 1))\"\n"));
    } else {
        out.push_str(&format!("            {rem_idx}+=\"$__as_i\"\n"));
    }
    out.push_str(&format!(
        "            {rem_val}+=\"${{__AS_SHELLENV_LIST[__as_i]}}\"\n"
    ));
    out.push_str("        fi\n    done\n");
    out.push_str(
        "    if (( ${#__AS_SHELLENV_KEPT[@]} > 0 )); then\n        \
         __AS_SHELLENV_LIST=(\"${__AS_SHELLENV_KEPT[@]}\")\n    \
         else\n        __AS_SHELLENV_LIST=()\n    fi\n",
    );
    out.push_str(&format!(
        "    __as_shellenv_store_path \"${pp}\" \"$((1 - {pp}))\"\n"
    ));
}

fn render_path_rollback(
    out: &mut String,
    pp: &str,
    pv: &str,
    ins: &str,
    remove_fn: &str,
    _dialect: &Dialect,
) {
    out.push_str("    __as_cur_unset=0\n");
    out.push_str("    if [[ -z \"${PATH+x}\" ]]; then __as_cur_unset=1; fi\n");
    out.push_str("    __as_shellenv_list_from_path\n");
    out.push_str(&format!("    __as_shellenv_split_block \"${ins}\"\n"));
    out.push_str("    if (( ${#__AS_SHELLENV_BLOCK[@]} > 0 )); then\n");
    out.push_str("        for __as_el in \"${__AS_SHELLENV_BLOCK[@]}\"; do\n");
    out.push_str(&format!(
        "            __as_shellenv_{remove_fn} \"$__as_el\"\n"
    ));
    out.push_str("        done\n    fi\n");
    out.push_str(&format!(
        "    __as_shellenv_store_path \"${pp}\" \"$__as_cur_unset\"\n"
    ));
    clear_scalar_state(out, pp, pv);
}

fn render_path_remove_rollback(
    out: &mut String,
    pp: &str,
    pv: &str,
    rem_idx: &str,
    rem_val: &str,
    dialect: &Dialect,
) {
    out.push_str("    __as_cur_unset=0\n");
    out.push_str("    if [[ -z \"${PATH+x}\" ]]; then __as_cur_unset=1; fi\n");
    out.push_str("    __as_shellenv_list_from_path\n");
    out.push_str(&format!("    __as_shellenv_split_block \"${rem_val}\"\n"));
    out.push_str(&format!("    __as_shellenv_split_idxs \"${rem_idx}\"\n"));
    // Count-based reinsertion: the n-th recorded occurrence of an entry is
    // reinserted only while fewer than n equal entries are present, so a
    // user who re-added a copy meanwhile keeps theirs without duplicating
    // or losing occurrences the plan removed.
    if dialect.zsh {
        out.push_str(
            "    for ((__as_k = 1; __as_k <= ${#__AS_SHELLENV_BLOCK[@]}; __as_k++)); do\n",
        );
        out.push_str("        __as_shellenv_norm \"${__AS_SHELLENV_BLOCK[__as_k]}\"\n");
        out.push_str("        __as_target_norm=\"$__AS_SHELLENV_NORM\"\n        __as_rec_n=1\n");
        out.push_str(
            "        for ((__as_j = 1; __as_j < __as_k; __as_j++)); do\n            \
             __as_shellenv_norm \"${__AS_SHELLENV_BLOCK[__as_j]}\"\n            \
             if [[ \"$__AS_SHELLENV_NORM\" == \"$__as_target_norm\" ]]; then __as_rec_n=$((__as_rec_n + 1)); fi\n        done\n",
        );
    } else {
        out.push_str("    for ((__as_k = 0; __as_k < ${#__AS_SHELLENV_BLOCK[@]}; __as_k++)); do\n");
        out.push_str("        __as_shellenv_norm \"${__AS_SHELLENV_BLOCK[__as_k]}\"\n");
        out.push_str("        __as_target_norm=\"$__AS_SHELLENV_NORM\"\n        __as_rec_n=1\n");
        out.push_str(
            "        for ((__as_j = 0; __as_j < __as_k; __as_j++)); do\n            \
             __as_shellenv_norm \"${__AS_SHELLENV_BLOCK[__as_j]}\"\n            \
             if [[ \"$__AS_SHELLENV_NORM\" == \"$__as_target_norm\" ]]; then __as_rec_n=$((__as_rec_n + 1)); fi\n        done\n",
        );
    }
    out.push_str("        __as_shellenv_count_equal \"$__as_target_norm\"\n");
    out.push_str("        if (( __AS_SHELLENV_COUNT < __as_rec_n )); then\n");
    out.push_str(
        "            __as_shellenv_insert_at \"${__AS_SHELLENV_IDXS[__as_k]}\" \
         \"${__AS_SHELLENV_BLOCK[__as_k]}\"\n",
    );
    out.push_str("        fi\n    done\n");
    out.push_str(&format!(
        "    __as_shellenv_store_path \"${pp}\" \"$__as_cur_unset\"\n"
    ));
    clear_scalar_state(out, pp, pv);
}

fn render_reconcile(plan: &ValidatedPlan, dialect: &Dialect, out: &mut String) {
    let ordered = ordered_root_indices(plan);
    out.push_str("__as_shellenv_reconcile() {\n");
    out.push_str("    local __as_saved_status=$?\n");
    out.push_str("    local __as_cwd=\"\" __as_prefix=0 __as_i=0\n");
    out.push_str("    local -a __as_desired=()\n");
    out.push_str("    if __as_cwd=\"$(pwd -P 2>/dev/null)\"; then\n        :\n    else\n        __as_cwd=\"\"\n    fi\n");
    // A deleted cwd can make pwd fall back to the logical $PWD (zsh);
    // a physical path that no longer resolves as a directory must count
    // as outside every root.
    out.push_str(
        "    if [[ -n \"$__as_cwd\" && ! -d \"$__as_cwd\" ]]; then\n        __as_cwd=\"\"\n    fi\n",
    );
    out.push_str("    if [[ -n \"$__as_cwd\" ]]; then\n");
    for &idx in &ordered {
        let root = plan.roots()[idx].root.to_str().unwrap_or_default();
        out.push_str(&format!(
            "        if __as_shellenv_matches \"$__as_cwd\" {}; then __as_desired+=({idx}); fi\n",
            bash_single_quote(root)
        ));
    }
    out.push_str("    fi\n");
    // Common prefix of active stack and desired stack.
    out.push_str(
        "    while (( __as_prefix < ${#__AS_SHELLENV_STACK[@]} && __as_prefix < ${#__as_desired[@]} )); do\n",
    );
    let stack_at_prefix = format!(
        "${{__AS_SHELLENV_STACK[{}]}}",
        dialect.subscript("__as_prefix")
    );
    let desired_at_prefix = format!("${{__as_desired[{}]}}", dialect.subscript("__as_prefix"));
    out.push_str(&format!(
        "        if [[ \"{stack_at_prefix}\" == \"{desired_at_prefix}\" ]]; then\n"
    ));
    out.push_str("            __as_prefix=$((__as_prefix + 1))\n        else\n            break\n        fi\n    done\n");
    // Pop beyond the prefix, innermost first.
    if dialect.zsh {
        out.push_str(
            "    for ((__as_i = ${#__AS_SHELLENV_STACK[@]}; __as_i > __as_prefix; __as_i--)); do\n",
        );
    } else {
        out.push_str(
            "    for ((__as_i = ${#__AS_SHELLENV_STACK[@]} - 1; __as_i >= __as_prefix; __as_i--)); do\n",
        );
    }
    render_stack_case(out, plan, "rollback", "__AS_SHELLENV_STACK", "__as_i");
    out.push_str("    done\n");
    if dialect.zsh {
        // NOTE: a quoted zsh range slice ("${arr[1,n]}") joins elements
        // into one word, so the kept prefix is rebuilt element by element.
        out.push_str(
            "    __AS_SHELLENV_KEPT=()\n    \
             for ((__as_i = 1; __as_i <= __as_prefix; __as_i++)); do\n        \
             __AS_SHELLENV_KEPT+=(\"${__AS_SHELLENV_STACK[__as_i]}\")\n    \
             done\n    \
             __AS_SHELLENV_STACK=(\"${__AS_SHELLENV_KEPT[@]}\")\n",
        );
    } else {
        out.push_str("    __AS_SHELLENV_STACK=(\"${__AS_SHELLENV_STACK[@]:0:__as_prefix}\")\n");
    }
    // Push newly matched roots, outermost first.
    if dialect.zsh {
        out.push_str(
            "    for ((__as_i = __as_prefix + 1; __as_i <= ${#__as_desired[@]}; __as_i++)); do\n",
        );
        render_stack_case(out, plan, "apply", "__as_desired", "__as_i");
        out.push_str("        __AS_SHELLENV_STACK+=(\"${__as_desired[__as_i]}\")\n    done\n");
    } else {
        out.push_str(
            "    for ((__as_i = __as_prefix; __as_i < ${#__as_desired[@]}; __as_i++)); do\n",
        );
        render_stack_case(out, plan, "apply", "__as_desired", "__as_i");
        out.push_str("        __AS_SHELLENV_STACK+=(\"${__as_desired[__as_i]}\")\n    done\n");
    }
    out.push_str("    return \"$__as_saved_status\"\n}\n\n");
}

fn render_stack_case(
    out: &mut String,
    plan: &ValidatedPlan,
    kind: &str,
    array_var: &str,
    index_var: &str,
) {
    out.push_str(&format!(
        "        case \"${{{array_var}[{index_var}]}}\" in\n"
    ));
    for root_idx in 0..plan.roots().len() {
        out.push_str(&format!(
            "            {root_idx}) __as_shellenv_{kind}_{root_idx} ;;\n"
        ));
    }
    out.push_str("        esac\n");
}

const CD_FUNCTION: &str = r##"# Explicit entry: change directory, then reconcile immediately.
# A failed builtin cd returns its own status and reconciles nothing, so the
# environment and the frame stack are left exactly as they were.
shellenv-cd() {
    builtin cd "$@" || return $?
    __as_shellenv_reconcile
}

"##;

const BASH_REGISTRATION: &str = r##"# Registration: append the reconciler to PROMPT_COMMAND exactly once.
# Bash runs PROMPT_COMMAND before each primary prompt, so activation lands
# before the next prompt (shellenv-cd above is the immediate form).
if declare -p PROMPT_COMMAND >/dev/null 2>&1; then
    __as_shellenv_reg_decl="$(declare -p PROMPT_COMMAND)"
    case "$__as_shellenv_reg_decl" in
        "declare -a"*)
            __AS_SHELLENV_REG_FOUND=0
            if (( ${#PROMPT_COMMAND[@]} > 0 )); then
                for __as_shellenv_reg_el in "${PROMPT_COMMAND[@]}"; do
                    if [[ "$__as_shellenv_reg_el" == "__as_shellenv_reconcile" ]]; then
                        __AS_SHELLENV_REG_FOUND=1
                    fi
                done
            fi
            if (( __AS_SHELLENV_REG_FOUND == 0 )); then
                PROMPT_COMMAND+=(__as_shellenv_reconcile)
            fi
            ;;
        *)
            if [[ "${PROMPT_COMMAND:-}" != *"__as_shellenv_reconcile"* ]]; then
                if (( BASH_VERSINFO[0] >= 5 )); then
                    __AS_SHELLENV_REG_OLD="${PROMPT_COMMAND:-}"
                    PROMPT_COMMAND=()
                    if [[ -n "$__AS_SHELLENV_REG_OLD" ]]; then
                        PROMPT_COMMAND+=("$__AS_SHELLENV_REG_OLD")
                    fi
                    PROMPT_COMMAND+=(__as_shellenv_reconcile)
                elif [[ -z "${PROMPT_COMMAND:-}" ]]; then
                    PROMPT_COMMAND="__as_shellenv_reconcile"
                else
                    case "${PROMPT_COMMAND}" in
                        *\;) PROMPT_COMMAND="${PROMPT_COMMAND}__as_shellenv_reconcile" ;;
                        *) PROMPT_COMMAND="${PROMPT_COMMAND};__as_shellenv_reconcile" ;;
                    esac
                fi
            fi
            ;;
    esac
else
    PROMPT_COMMAND="__as_shellenv_reconcile"
fi
unset __as_shellenv_reg_decl __as_shellenv_reg_el __AS_SHELLENV_REG_FOUND __AS_SHELLENV_REG_OLD
"##;

const ZSH_REGISTRATION: &str = r##"# Registration: append the reconciler to chpwd_functions and, as a
# safety net for `cd -q` (which suppresses chpwd hooks), precmd_functions.
if (( ${+chpwd_functions} == 0 )); then
    typeset -g -a chpwd_functions
fi
if (( ${+precmd_functions} == 0 )); then
    typeset -g -a precmd_functions
fi
__AS_SHELLENV_REG_FOUND=0
if (( ${#chpwd_functions[@]} > 0 )); then
    for __as_shellenv_reg_el in "${chpwd_functions[@]}"; do
        if [[ "$__as_shellenv_reg_el" == "__as_shellenv_reconcile" ]]; then
            __AS_SHELLENV_REG_FOUND=1
        fi
    done
fi
if (( __AS_SHELLENV_REG_FOUND == 0 )); then
    chpwd_functions+=(__as_shellenv_reconcile)
fi
__AS_SHELLENV_REG_FOUND=0
if (( ${#precmd_functions[@]} > 0 )); then
    for __as_shellenv_reg_el in "${precmd_functions[@]}"; do
        if [[ "$__as_shellenv_reg_el" == "__as_shellenv_reconcile" ]]; then
            __AS_SHELLENV_REG_FOUND=1
        fi
    done
fi
if (( __AS_SHELLENV_REG_FOUND == 0 )); then
    precmd_functions+=(__as_shellenv_reconcile)
fi
unset __as_shellenv_reg_el __AS_SHELLENV_REG_FOUND
"##;

fn helpers(dialect: &Dialect) -> String {
    let mut out = String::from(SHARED_HELPERS_HEAD);
    out.push_str(if dialect.zsh { NORM_ZSH } else { NORM_BASH });
    out.push_str(SHARED_HELPERS_MID);
    out.push_str(if dialect.zsh {
        REMOVE_LAST_ZSH
    } else {
        REMOVE_LAST_BASH
    });
    out.push_str(if dialect.zsh {
        INSERT_AT_ZSH
    } else {
        INSERT_AT_BASH
    });
    out.push_str(SHARED_HELPERS_TAIL);
    out
}

const SHARED_HELPERS_HEAD: &str = r##"# --- helpers -------------------------------------------------------------
# Lexical normalization for PATH equality: duplicate separators and "."
# components dropped, ".." resolved against preceding components, trailing
# separator stripped except for the root itself. Symlinks in existing
# entries are deliberately not resolved. Result in __AS_SHELLENV_NORM.
"##;

const NORM_BASH: &str = r##"__as_shellenv_norm() {
    local __as_in="$1" __as_rest="$1" __as_part="" __as_out="" __as_abs=0 __as_el=""
    local -a __as_parts=()
    case "$__as_in" in
        /*) __as_abs=1 ;;
    esac
    while [[ -n "$__as_rest" ]]; do
        if [[ "$__as_rest" == */* ]]; then
            __as_part="${__as_rest%%/*}"
            __as_rest="${__as_rest#*/}"
        else
            __as_part="$__as_rest"
            __as_rest=""
        fi
        case "$__as_part" in
            ""|.) ;;
            ..)
                if (( ${#__as_parts[@]} > 0 )); then
                    __as_parts=("${__as_parts[@]:0:${#__as_parts[@]}-1}")
                fi
                ;;
            *) __as_parts+=("$__as_part") ;;
        esac
    done
    if (( ${#__as_parts[@]} > 0 )); then
        for __as_el in "${__as_parts[@]}"; do
            if [[ -n "$__as_out" ]]; then __as_out+="/"; fi
            __as_out+="$__as_el"
        done
    fi
    if (( __as_abs )); then __as_out="/$__as_out"; fi
    __AS_SHELLENV_NORM="$__as_out"
}

"##;

const NORM_ZSH: &str = r##"__as_shellenv_norm() {
    local __as_in="$1" __as_rest="$1" __as_part="" __as_out="" __as_abs=0 __as_el="" __as_j=0
    local -a __as_parts=() __as_newparts=()
    case "$__as_in" in
        /*) __as_abs=1 ;;
    esac
    while [[ -n "$__as_rest" ]]; do
        if [[ "$__as_rest" == */* ]]; then
            __as_part="${__as_rest%%/*}"
            __as_rest="${__as_rest#*/}"
        else
            __as_part="$__as_rest"
            __as_rest=""
        fi
        case "$__as_part" in
            ""|.) ;;
            ..)
                if (( ${#__as_parts[@]} > 0 )); then
                    __as_newparts=()
                    for ((__as_j = 1; __as_j < ${#__as_parts[@]}; __as_j++)); do
                        __as_newparts+=("${__as_parts[__as_j]}")
                    done
                    __as_parts=("${__as_newparts[@]}")
                fi
                ;;
            *) __as_parts+=("$__as_part") ;;
        esac
    done
    if (( ${#__as_parts[@]} > 0 )); then
        for __as_el in "${__as_parts[@]}"; do
            if [[ -n "$__as_out" ]]; then __as_out+="/"; fi
            __as_out+="$__as_el"
        done
    fi
    if (( __as_abs )); then __as_out="/$__as_out"; fi
    __AS_SHELLENV_NORM="$__as_out"
}

"##;

const SHARED_HELPERS_MID: &str = r##"__as_shellenv_list_from_path() {
    __AS_SHELLENV_LIST=()
    if [[ -n "${PATH+x}" && -n "$PATH" ]]; then
        local __as_rest="$PATH"
        while [[ "$__as_rest" == *:* ]]; do
            __AS_SHELLENV_LIST+=("${__as_rest%%:*}")
            __as_rest="${__as_rest#*:}"
        done
        __AS_SHELLENV_LIST+=("$__as_rest")
    fi
}

__as_shellenv_join_list() {
    __AS_SHELLENV_JOINED=""
    local __as_el="" __as_first=1
    for __as_el in "${__AS_SHELLENV_LIST[@]}"; do
        if (( __as_first )); then
            __as_first=0
        else
            __AS_SHELLENV_JOINED+=":"
        fi
        __AS_SHELLENV_JOINED+="$__as_el"
    done
}

__as_shellenv_list_contains() {
    local __as_target_norm="" __as_el=""
    __as_shellenv_norm "$1"
    __as_target_norm="$__AS_SHELLENV_NORM"
    for __as_el in "${__AS_SHELLENV_LIST[@]}"; do
        __as_shellenv_norm "$__as_el"
        if [[ "$__AS_SHELLENV_NORM" == "$__as_target_norm" ]]; then
            return 0
        fi
    done
    return 1
}

__as_shellenv_block_contains() {
    local __as_target_norm="" __as_el=""
    __as_shellenv_norm "$1"
    __as_target_norm="$__AS_SHELLENV_NORM"
    for __as_el in "${__AS_SHELLENV_BLOCK[@]}"; do
        __as_shellenv_norm "$__as_el"
        if [[ "$__AS_SHELLENV_NORM" == "$__as_target_norm" ]]; then
            return 0
        fi
    done
    return 1
}

__as_shellenv_count_equal() {
    # $1 is an already-normalized entry; result in __AS_SHELLENV_COUNT.
    __AS_SHELLENV_COUNT=0
    local __as_el=""
    for __as_el in "${__AS_SHELLENV_LIST[@]}"; do
        __as_shellenv_norm "$__as_el"
        if [[ "$__AS_SHELLENV_NORM" == "$1" ]]; then
            __AS_SHELLENV_COUNT=$((__AS_SHELLENV_COUNT + 1))
        fi
    done
}

__as_shellenv_split_block() {
    __AS_SHELLENV_BLOCK=()
    local __as_rest="$1"
    if [[ -n "$__as_rest" ]]; then
        while [[ "$__as_rest" == *:* ]]; do
            __AS_SHELLENV_BLOCK+=("${__as_rest%%:*}")
            __as_rest="${__as_rest#*:}"
        done
        __AS_SHELLENV_BLOCK+=("$__as_rest")
    fi
}

__as_shellenv_split_idxs() {
    __AS_SHELLENV_IDXS=()
    local __as_rest="$1"
    if [[ -n "$__as_rest" ]]; then
        while [[ "$__as_rest" == *:* ]]; do
            __AS_SHELLENV_IDXS+=("${__as_rest%%:*}")
            __as_rest="${__as_rest#*:}"
        done
        __AS_SHELLENV_IDXS+=("$__as_rest")
    fi
}

__as_shellenv_store_path() {
    # $1: prior PATH present (0/1). $2: PATH was unset when rollback began.
    __as_shellenv_join_list
    if (( ${#__AS_SHELLENV_LIST[@]} == 0 )); then
        if [[ "$1" == "0" || "$2" == "1" ]]; then
            unset PATH
        else
            export PATH=""
        fi
    else
        export PATH="$__AS_SHELLENV_JOINED"
    fi
}

__as_shellenv_matches() {
    if [[ "$2" == "/" ]]; then
        case "$1" in
            /*) return 0 ;;
            *) return 1 ;;
        esac
    fi
    if [[ "$1" == "$2" ]]; then
        return 0
    fi
    case "$1" in
        "$2"/*) return 0 ;;
        *) return 1 ;;
    esac
}

__as_shellenv_remove_first() {
    local __as_target_norm="" __as_el="" __as_removed=0
    __as_shellenv_norm "$1"
    __as_target_norm="$__AS_SHELLENV_NORM"
    __AS_SHELLENV_KEPT=()
    for __as_el in "${__AS_SHELLENV_LIST[@]}"; do
        if (( __as_removed == 0 )); then
            __as_shellenv_norm "$__as_el"
            if [[ "$__AS_SHELLENV_NORM" == "$__as_target_norm" ]]; then
                __as_removed=1
                continue
            fi
        fi
        __AS_SHELLENV_KEPT+=("$__as_el")
    done
    if (( ${#__AS_SHELLENV_KEPT[@]} > 0 )); then
        __AS_SHELLENV_LIST=("${__AS_SHELLENV_KEPT[@]}")
    else
        __AS_SHELLENV_LIST=()
    fi
}

"##;

const REMOVE_LAST_BASH: &str = r##"__as_shellenv_remove_last() {
    local __as_target_norm="" __as_el="" __as_removed=0 __as_i=0
    __as_shellenv_norm "$1"
    __as_target_norm="$__AS_SHELLENV_NORM"
    __AS_SHELLENV_KEPT=()
    for ((__as_i = ${#__AS_SHELLENV_LIST[@]} - 1; __as_i >= 0; __as_i--)); do
        __as_el="${__AS_SHELLENV_LIST[__as_i]}"
        if (( __as_removed == 0 )); then
            __as_shellenv_norm "$__as_el"
            if [[ "$__AS_SHELLENV_NORM" == "$__as_target_norm" ]]; then
                __as_removed=1
                continue
            fi
        fi
        __AS_SHELLENV_KEPT+=("$__as_el")
    done
    __AS_SHELLENV_LIST=()
    for ((__as_i = ${#__AS_SHELLENV_KEPT[@]} - 1; __as_i >= 0; __as_i--)); do
        __AS_SHELLENV_LIST+=("${__AS_SHELLENV_KEPT[__as_i]}")
    done
}

"##;

const REMOVE_LAST_ZSH: &str = r##"__as_shellenv_remove_last() {
    local __as_target_norm="" __as_el="" __as_removed=0 __as_i=0
    __as_shellenv_norm "$1"
    __as_target_norm="$__AS_SHELLENV_NORM"
    __AS_SHELLENV_KEPT=()
    for ((__as_i = ${#__AS_SHELLENV_LIST[@]}; __as_i >= 1; __as_i--)); do
        __as_el="${__AS_SHELLENV_LIST[__as_i]}"
        if (( __as_removed == 0 )); then
            __as_shellenv_norm "$__as_el"
            if [[ "$__AS_SHELLENV_NORM" == "$__as_target_norm" ]]; then
                __as_removed=1
                continue
            fi
        fi
        __AS_SHELLENV_KEPT+=("$__as_el")
    done
    __AS_SHELLENV_LIST=()
    for ((__as_i = ${#__AS_SHELLENV_KEPT[@]}; __as_i >= 1; __as_i--)); do
        __AS_SHELLENV_LIST+=("${__AS_SHELLENV_KEPT[__as_i]}")
    done
}

"##;

const INSERT_AT_BASH: &str = r##"__as_shellenv_insert_at() {
    local __as_idx="$1" __as_val="$2" __as_el="" __as_i=0
    __AS_SHELLENV_KEPT=()
    for __as_el in "${__AS_SHELLENV_LIST[@]}"; do
        if (( __as_i == __as_idx )); then
            __AS_SHELLENV_KEPT+=("$__as_val")
        fi
        __AS_SHELLENV_KEPT+=("$__as_el")
        __as_i=$((__as_i + 1))
    done
    if (( __as_i <= __as_idx )); then
        __AS_SHELLENV_KEPT+=("$__as_val")
    fi
    if (( ${#__AS_SHELLENV_KEPT[@]} > 0 )); then
        __AS_SHELLENV_LIST=("${__AS_SHELLENV_KEPT[@]}")
    else
        __AS_SHELLENV_LIST=()
    fi
}

"##;

const INSERT_AT_ZSH: &str = r##"__as_shellenv_insert_at() {
    local __as_idx="$1" __as_val="$2" __as_el="" __as_i=1
    __AS_SHELLENV_KEPT=()
    for __as_el in "${__AS_SHELLENV_LIST[@]}"; do
        if (( __as_i == __as_idx + 1 )); then
            __AS_SHELLENV_KEPT+=("$__as_val")
        fi
        __AS_SHELLENV_KEPT+=("$__as_el")
        __as_i=$((__as_i + 1))
    done
    if (( __as_idx + 1 >= __as_i )); then
        __AS_SHELLENV_KEPT+=("$__as_val")
    fi
    if (( ${#__AS_SHELLENV_KEPT[@]} > 0 )); then
        __AS_SHELLENV_LIST=("${__AS_SHELLENV_KEPT[@]}")
    else
        __AS_SHELLENV_LIST=()
    fi
}

"##;

const SHARED_HELPERS_TAIL: &str = r##"# --- end helpers ---------------------------------------------------------
"##;
