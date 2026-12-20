//! PowerShell integration generation. Runtime-untested in the measurement
//! environment (no PowerShell binary there); see the crate README. The
//! semantics mirror the POSIX generators, with PowerShell specifics:
//! state in `$global:` prefixed variables, `PATH` as a `;`-joined string
//! split and rejoined as a list, reconciliation from the `prompt` function
//! (there is no location-change event), and deactivation outside
//! FileSystem locations.

use crate::render::{header, ordered_root_indices, powershell_single_quote};
use crate::{EnvOp, Shell, ValidatedPlan};

pub(crate) fn render(plan: &ValidatedPlan) -> String {
    let mut out = header(Shell::PowerShell);
    out.push_str(
        "# Opt-in: dot-source this file from $PROFILE. Reconcile runs before each prompt.\n",
    );
    out.push_str("# Invoke-ShellEnvCd <dir> changes directory and reconciles immediately.\n\n");
    render_state_init(plan, &mut out);
    out.push_str(HELPERS);
    for (root_idx, rule) in plan.roots().iter().enumerate() {
        render_apply(root_idx, rule, &mut out);
        render_rollback(root_idx, rule, &mut out);
    }
    render_reconcile(plan, &mut out);
    out.push_str(CD_AND_PROMPT);
    out
}

fn state_var(root_idx: usize, op_idx: usize, suffix: &str) -> String {
    format!("__AS_SHELLENV_R{root_idx}_O{op_idx}_{suffix}")
}

fn render_state_init(plan: &ValidatedPlan, out: &mut String) {
    out.push_str("$global:__AS_SHELLENV_STACK = @()\n");
    out.push_str("$global:__AS_SHELLENV_LIST = @()\n$global:__AS_SHELLENV_BLOCK = @()\n");
    out.push_str("$global:__AS_SHELLENV_KEPT = @()\n$global:__AS_SHELLENV_IDXS = @()\n");
    for (root_idx, rule) in plan.roots().iter().enumerate() {
        for (op_idx, op) in rule.ops.iter().enumerate() {
            out.push_str(&format!(
                "$global:{} = $false\n",
                state_var(root_idx, op_idx, "PP")
            ));
            out.push_str(&format!(
                "$global:{} = ''\n",
                state_var(root_idx, op_idx, "PV")
            ));
            match op {
                EnvOp::PathPrepend { .. } | EnvOp::PathAppend { .. } => {
                    out.push_str(&format!(
                        "$global:{} = ''\n",
                        state_var(root_idx, op_idx, "INS")
                    ));
                }
                EnvOp::PathRemove { .. } => {
                    out.push_str(&format!(
                        "$global:{} = ''\n",
                        state_var(root_idx, op_idx, "REM_IDX")
                    ));
                    out.push_str(&format!(
                        "$global:{} = ''\n",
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
    out.push_str(&format!("    $global:{pp} = Test-Path 'Env:{name}'\n"));
    out.push_str(&format!("    if ($global:{pp}) {{\n"));
    out.push_str(&format!("        $global:{pv} = $env:{name}\n"));
    out.push_str("    } else {\n");
    out.push_str(&format!("        $global:{pv} = ''\n"));
    out.push_str("    }\n");
}

fn clear_scalar(out: &mut String, pp: &str, pv: &str) {
    out.push_str(&format!(
        "    $global:{pp} = $false\n    $global:{pv} = ''\n"
    ));
}

fn render_apply(root_idx: usize, rule: &crate::RootRule, out: &mut String) {
    out.push_str(&format!("function __AS-ShellEnv-Apply{root_idx} {{\n"));
    for (op_idx, op) in rule.ops.iter().enumerate() {
        let pp = state_var(root_idx, op_idx, "PP");
        let pv = state_var(root_idx, op_idx, "PV");
        match op {
            EnvOp::Set { name, value } => {
                let name = name.as_str();
                out.push_str(&format!("    # set {name}\n"));
                record_prior(out, &pp, &pv, name);
                out.push_str(&format!(
                    "    $env:{name} = {}\n",
                    powershell_single_quote(value)
                ));
            }
            EnvOp::Unset { name } => {
                let name = name.as_str();
                out.push_str(&format!("    # unset {name}\n"));
                record_prior(out, &pp, &pv, name);
                out.push_str(&format!(
                    "    Remove-Item 'Env:{name}' -ErrorAction SilentlyContinue\n"
                ));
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
    out.push_str("    __AS-ShellEnv-ListFromPath\n    $global:__AS_SHELLENV_BLOCK = @()\n");
    out.push_str(&format!("    $global:{ins} = ''\n"));
    for entry in entries {
        let quoted = powershell_single_quote(entry.to_str().unwrap_or_default());
        out.push_str(&format!(
            "    if (-not (__AS-ShellEnv-ListContains {quoted})) {{\n"
        ));
        out.push_str(&format!(
            "        if (-not (__AS-ShellEnv-BlockContains {quoted})) {{\n"
        ));
        out.push_str(&format!(
            "            $global:__AS_SHELLENV_BLOCK += {quoted}\n"
        ));
        out.push_str(&format!(
            "            if ($global:{ins} -ne '') {{ $global:{ins} += ';' }}\n"
        ));
        out.push_str(&format!("            $global:{ins} += {quoted}\n"));
        out.push_str("        }\n    }\n");
    }
    out.push_str("    if ($global:__AS_SHELLENV_BLOCK.Count -gt 0) {\n");
    out.push_str("        if ($global:__AS_SHELLENV_LIST.Count -gt 0) {\n");
    if prepend {
        out.push_str(
            "            $global:__AS_SHELLENV_LIST = @($global:__AS_SHELLENV_BLOCK) + @($global:__AS_SHELLENV_LIST)\n",
        );
    } else {
        out.push_str(
            "            $global:__AS_SHELLENV_LIST = @($global:__AS_SHELLENV_LIST) + @($global:__AS_SHELLENV_BLOCK)\n",
        );
    }
    out.push_str("        } else {\n");
    out.push_str("            $global:__AS_SHELLENV_LIST = @($global:__AS_SHELLENV_BLOCK)\n");
    out.push_str("        }\n    }\n");
    out.push_str(&format!(
        "    __AS-ShellEnv-StorePath $global:{pp} (-not $global:{pp})\n"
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
    out.push_str("    __AS-ShellEnv-ListFromPath\n");
    out.push_str(&format!(
        "    $global:{rem_idx} = ''\n    $global:{rem_val} = ''\n"
    ));
    out.push_str("    $kept = @()\n");
    out.push_str("    for ($idx = 0; $idx -lt $global:__AS_SHELLENV_LIST.Count; $idx++) {\n");
    out.push_str("        $el = [string]$global:__AS_SHELLENV_LIST[$idx]\n");
    out.push_str("        $curNorm = __AS-ShellEnv-Norm $el\n");
    out.push_str("        $keep = $true\n");
    for entry in entries {
        let quoted = powershell_single_quote(entry.to_str().unwrap_or_default());
        out.push_str(&format!(
            "        if (__AS-ShellEnv-StrEq $curNorm (__AS-ShellEnv-Norm {quoted})) {{ $keep = $false }}\n"
        ));
    }
    out.push_str("        if ($keep) {\n            $kept += $el\n        } else {\n");
    out.push_str(&format!(
        "            if ($global:{rem_idx} -ne '') {{ $global:{rem_idx} += ';'; $global:{rem_val} += ';' }}\n"
    ));
    out.push_str(&format!(
        "            $global:{rem_idx} += [string]$idx\n            $global:{rem_val} += $el\n"
    ));
    out.push_str("        }\n    }\n");
    out.push_str("    $global:__AS_SHELLENV_LIST = @($kept)\n");
    out.push_str(&format!(
        "    __AS-ShellEnv-StorePath $global:{pp} (-not $global:{pp})\n"
    ));
}

fn render_rollback(root_idx: usize, rule: &crate::RootRule, out: &mut String) {
    out.push_str(&format!("function __AS-ShellEnv-Rollback{root_idx} {{\n"));
    for (op_idx, op) in rule.ops.iter().enumerate() {
        let pp = state_var(root_idx, op_idx, "PP");
        let pv = state_var(root_idx, op_idx, "PV");
        match op {
            EnvOp::Set { name, value } => {
                let name = name.as_str();
                out.push_str(&format!(
                    "    # restore {name} only if still the applied value\n"
                ));
                out.push_str(&format!("    if (Test-Path 'Env:{name}') {{\n"));
                out.push_str(&format!(
                    "        if ($env:{name} -ceq {}) {{\n",
                    powershell_single_quote(value)
                ));
                out.push_str(&format!("            if ($global:{pp}) {{\n"));
                out.push_str(&format!("                $env:{name} = $global:{pv}\n"));
                out.push_str("            } else {\n");
                out.push_str(&format!(
                    "                Remove-Item 'Env:{name}' -ErrorAction SilentlyContinue\n"
                ));
                out.push_str("            }\n        }\n    }\n");
                clear_scalar(out, &pp, &pv);
            }
            EnvOp::Unset { name } => {
                let name = name.as_str();
                out.push_str(&format!("    # restore {name} only if still unset\n"));
                out.push_str(&format!("    if (-not (Test-Path 'Env:{name}')) {{\n"));
                out.push_str(&format!("        if ($global:{pp}) {{\n"));
                out.push_str(&format!("            $env:{name} = $global:{pv}\n"));
                out.push_str("        }\n    }\n");
                clear_scalar(out, &pp, &pv);
            }
            EnvOp::PathPrepend { .. } => {
                let ins = state_var(root_idx, op_idx, "INS");
                render_path_rollback(out, &pp, &pv, &ins, "__AS-ShellEnv-RemoveFirst");
                out.push_str(&format!("    $global:{ins} = ''\n"));
            }
            EnvOp::PathAppend { .. } => {
                let ins = state_var(root_idx, op_idx, "INS");
                render_path_rollback(out, &pp, &pv, &ins, "__AS-ShellEnv-RemoveLast");
                out.push_str(&format!("    $global:{ins} = ''\n"));
            }
            EnvOp::PathRemove { .. } => {
                let rem_idx = state_var(root_idx, op_idx, "REM_IDX");
                let rem_val = state_var(root_idx, op_idx, "REM_VAL");
                out.push_str("    $curUnset = -not (Test-Path 'Env:PATH')\n");
                out.push_str("    __AS-ShellEnv-ListFromPath\n");
                out.push_str(&format!("    __AS-ShellEnv-SplitBlock $global:{rem_val}\n"));
                out.push_str(&format!("    __AS-ShellEnv-SplitIdxs $global:{rem_idx}\n"));
                out.push_str(
                    "    for ($k = 0; $k -lt $global:__AS_SHELLENV_BLOCK.Count; $k++) {\n",
                );
                out.push_str("        $val = [string]$global:__AS_SHELLENV_BLOCK[$k]\n");
                out.push_str("        $tn = __AS-ShellEnv-Norm $val\n        $rec = 1\n");
                out.push_str(
                    "        for ($j = 0; $j -lt $k; $j++) {\n            if (__AS-ShellEnv-StrEq (__AS-ShellEnv-Norm ([string]$global:__AS_SHELLENV_BLOCK[$j])) $tn) { $rec++ }\n        }\n",
                );
                out.push_str("        if ((__AS-ShellEnv-CountEqual $tn) -lt $rec) {\n");
                out.push_str(
                    "            __AS-ShellEnv-InsertAt $global:__AS_SHELLENV_IDXS[$k] $val\n",
                );
                out.push_str("        }\n    }\n");
                out.push_str(&format!(
                    "    __AS-ShellEnv-StorePath $global:{pp} $curUnset\n"
                ));
                clear_scalar(out, &pp, &pv);
                out.push_str(&format!(
                    "    $global:{rem_idx} = ''\n    $global:{rem_val} = ''\n"
                ));
            }
        }
    }
    out.push_str("}\n\n");
}

fn render_path_rollback(out: &mut String, pp: &str, pv: &str, ins: &str, remove_fn: &str) {
    out.push_str("    $curUnset = -not (Test-Path 'Env:PATH')\n");
    out.push_str("    __AS-ShellEnv-ListFromPath\n");
    out.push_str(&format!("    __AS-ShellEnv-SplitBlock $global:{ins}\n"));
    out.push_str("    if ($global:__AS_SHELLENV_BLOCK.Count -gt 0) {\n");
    out.push_str("        foreach ($el in $global:__AS_SHELLENV_BLOCK) {\n");
    out.push_str(&format!("            {remove_fn} [string]$el\n"));
    out.push_str("        }\n    }\n");
    out.push_str(&format!(
        "    __AS-ShellEnv-StorePath $global:{pp} $curUnset\n"
    ));
    clear_scalar(out, pp, pv);
}

fn render_reconcile(plan: &ValidatedPlan, out: &mut String) {
    let ordered = ordered_root_indices(plan);
    out.push_str("function __AS-ShellEnv-Reconcile {\n");
    out.push_str("    $desired = @()\n");
    out.push_str("    $loc = Get-Location\n");
    out.push_str("    if ($loc.Provider.Name -eq 'FileSystem') {\n");
    out.push_str("        $cwd = [string]$loc.ProviderPath\n");
    for &idx in &ordered {
        let root = plan.roots()[idx].root.to_str().unwrap_or_default();
        out.push_str(&format!(
            "        if (__AS-ShellEnv-Matches $cwd {}) {{ $desired += {idx} }}\n",
            powershell_single_quote(root)
        ));
    }
    out.push_str("    }\n");
    out.push_str("    $prefix = 0\n");
    out.push_str(
        "    while ($prefix -lt $global:__AS_SHELLENV_STACK.Count -and $prefix -lt $desired.Count) {\n",
    );
    out.push_str(
        "        if ($global:__AS_SHELLENV_STACK[$prefix] -eq $desired[$prefix]) { $prefix++ } else { break }\n",
    );
    out.push_str("    }\n");
    out.push_str("    for ($i = $global:__AS_SHELLENV_STACK.Count - 1; $i -ge $prefix; $i--) {\n");
    out.push_str("        switch ($global:__AS_SHELLENV_STACK[$i]) {\n");
    for root_idx in 0..plan.roots().len() {
        out.push_str(&format!(
            "            {root_idx} {{ __AS-ShellEnv-Rollback{root_idx} }}\n"
        ));
    }
    out.push_str("        }\n    }\n");
    out.push_str("    if ($prefix -eq 0) {\n        $global:__AS_SHELLENV_STACK = @()\n    } elseif ($prefix -lt $global:__AS_SHELLENV_STACK.Count) {\n        $global:__AS_SHELLENV_STACK = @($global:__AS_SHELLENV_STACK[0..($prefix - 1)])\n    }\n");
    out.push_str("    for ($i = $prefix; $i -lt $desired.Count; $i++) {\n");
    out.push_str("        switch ($desired[$i]) {\n");
    for root_idx in 0..plan.roots().len() {
        out.push_str(&format!(
            "            {root_idx} {{ __AS-ShellEnv-Apply{root_idx} }}\n"
        ));
    }
    out.push_str("        }\n");
    out.push_str("        $global:__AS_SHELLENV_STACK += $desired[$i]\n");
    out.push_str("    }\n");
    out.push_str("}\n\n");
}

const CD_AND_PROMPT: &str = r##"# Explicit entry: change directory, then reconcile immediately. A failed
# Set-Location writes an error and reconciles nothing.
function Invoke-ShellEnvCd {
    param([string]$Path)
    try {
        if ([string]::IsNullOrEmpty($Path)) {
            Set-Location -ErrorAction Stop
        } else {
            Set-Location -LiteralPath $Path -ErrorAction Stop
        }
    } catch {
        Write-Error $_
        return
    }
    __AS-ShellEnv-Reconcile
}

# Registration: wrap the incumbent prompt function exactly once (marker
# guarded). The wrapper reconciles, then delegates and returns the saved
# prompt's output. If a theme later replaces prompt, this shim is gone and
# Invoke-ShellEnvCd remains the explicit entry point. Only FileSystem
# locations reconcile; any other provider deactivates every frame.
if (-not $global:__AS_SHELLENV_PROMPT_WRAPPED) {
    $global:__AS_SHELLENV_PROMPT_WRAPPED = $true
    $existingPrompt = Get-Command prompt -CommandType Function -ErrorAction SilentlyContinue
    if ($null -ne $existingPrompt) {
        $global:__AS_SHELLENV_SAVED_PROMPT = $existingPrompt.ScriptBlock
    } else {
        $global:__AS_SHELLENV_SAVED_PROMPT = { "PS $($executionContext.SessionState.Path.CurrentLocation.Path)> " }
    }
    function global:prompt {
        __AS-ShellEnv-Reconcile
        & $global:__AS_SHELLENV_SAVED_PROMPT
    }
}
"##;

const HELPERS: &str = r##"# --- helpers -------------------------------------------------------------
function __AS-ShellEnv-StrEq {
    param([AllowEmptyString()][string]$A, [AllowEmptyString()][string]$B)
    if ($env:OS -eq 'Windows_NT') {
        return ($A -ieq $B)
    }
    return ($A -ceq $B)
}

function __AS-ShellEnv-Norm {
    param([AllowEmptyString()][string]$Entry)
    if ($Entry -eq '') {
        return ''
    }
    $isAbs = $Entry.StartsWith('/')
    $work = $Entry
    if ($env:OS -eq 'Windows_NT') {
        $work = $work.Replace('\', '/')
    }
    $parts = @()
    foreach ($part in ($work -split '/')) {
        if ($part -eq '' -or $part -eq '.') {
            continue
        }
        if ($part -eq '..') {
            if ($parts.Count -gt 1) {
                $parts = @($parts[0..($parts.Count - 2)])
            } elseif ($parts.Count -eq 1) {
                $parts = @()
            }
            continue
        }
        $parts += $part
    }
    $joined = $parts -join '/'
    if ($isAbs) {
        return "/$joined"
    }
    return $joined
}

function __AS-ShellEnv-ListFromPath {
    $global:__AS_SHELLENV_LIST = @()
    if (Test-Path 'Env:PATH') {
        $value = $env:PATH
        if ($value -ne '') {
            $global:__AS_SHELLENV_LIST = @($value -split ';')
        }
    }
}

function __AS-ShellEnv-StorePath {
    param([bool]$PriorPresent, [bool]$CurUnset)
    if ($global:__AS_SHELLENV_LIST.Count -eq 0) {
        if ((-not $PriorPresent) -or $CurUnset) {
            Remove-Item 'Env:PATH' -ErrorAction SilentlyContinue
        } else {
            $env:PATH = ''
        }
    } else {
        $env:PATH = ($global:__AS_SHELLENV_LIST -join ';')
    }
}

function __AS-ShellEnv-ListContains {
    param([AllowEmptyString()][string]$Entry)
    $target = __AS-ShellEnv-Norm $Entry
    foreach ($el in $global:__AS_SHELLENV_LIST) {
        if (__AS-ShellEnv-StrEq (__AS-ShellEnv-Norm ([string]$el)) $target) {
            return $true
        }
    }
    return $false
}

function __AS-ShellEnv-BlockContains {
    param([AllowEmptyString()][string]$Entry)
    $target = __AS-ShellEnv-Norm $Entry
    foreach ($el in $global:__AS_SHELLENV_BLOCK) {
        if (__AS-ShellEnv-StrEq (__AS-ShellEnv-Norm ([string]$el)) $target) {
            return $true
        }
    }
    return $false
}

function __AS-ShellEnv-CountEqual {
    param([AllowEmptyString()][string]$NormalizedTarget)
    $count = 0
    foreach ($el in $global:__AS_SHELLENV_LIST) {
        if (__AS-ShellEnv-StrEq (__AS-ShellEnv-Norm ([string]$el)) $NormalizedTarget) {
            $count++
        }
    }
    return $count
}

function __AS-ShellEnv-SplitBlock {
    param([AllowEmptyString()][string]$Text)
    $global:__AS_SHELLENV_BLOCK = @()
    if ($Text -ne '') {
        $global:__AS_SHELLENV_BLOCK = @($Text -split ';')
    }
}

function __AS-ShellEnv-SplitIdxs {
    param([AllowEmptyString()][string]$Text)
    $global:__AS_SHELLENV_IDXS = @()
    if ($Text -ne '') {
        $global:__AS_SHELLENV_IDXS = @($Text -split ';' | ForEach-Object { [int]$_ })
    }
}

function __AS-ShellEnv-Matches {
    param([AllowEmptyString()][string]$Cwd, [AllowEmptyString()][string]$Root)
    $c = __AS-ShellEnv-Norm $Cwd
    $r = __AS-ShellEnv-Norm $Root
    if (__AS-ShellEnv-StrEq $c $r) {
        return $true
    }
    if ($r -eq '/') {
        return $c.StartsWith('/')
    }
    $prefix = "$r/"
    if ($env:OS -eq 'Windows_NT') {
        return $c.StartsWith($prefix, [System.StringComparison]::OrdinalIgnoreCase)
    }
    return $c.StartsWith($prefix, [System.StringComparison]::Ordinal)
}

function __AS-ShellEnv-RemoveFirst {
    param([AllowEmptyString()][string]$Entry)
    $target = __AS-ShellEnv-Norm $Entry
    $kept = @()
    $removed = $false
    foreach ($el in $global:__AS_SHELLENV_LIST) {
        if (-not $removed) {
            if (__AS-ShellEnv-StrEq (__AS-ShellEnv-Norm ([string]$el)) $target) {
                $removed = $true
                continue
            }
        }
        $kept += $el
    }
    $global:__AS_SHELLENV_LIST = @($kept)
}

function __AS-ShellEnv-RemoveLast {
    param([AllowEmptyString()][string]$Entry)
    $target = __AS-ShellEnv-Norm $Entry
    $kept = @()
    $removed = $false
    for ($i = $global:__AS_SHELLENV_LIST.Count - 1; $i -ge 0; $i--) {
        $el = $global:__AS_SHELLENV_LIST[$i]
        if (-not $removed) {
            if (__AS-ShellEnv-StrEq (__AS-ShellEnv-Norm ([string]$el)) $target) {
                $removed = $true
                continue
            }
        }
        $kept = @($el) + $kept
    }
    $global:__AS_SHELLENV_LIST = @($kept)
}

function __AS-ShellEnv-InsertAt {
    param([int]$Index, [AllowEmptyString()][string]$Value)
    $kept = @()
    $pos = 0
    foreach ($el in $global:__AS_SHELLENV_LIST) {
        if ($pos -eq $Index) {
            $kept += $Value
        }
        $kept += $el
        $pos++
    }
    if ($Index -ge $pos) {
        $kept += $Value
    }
    $global:__AS_SHELLENV_LIST = @($kept)
}

# --- end helpers ---------------------------------------------------------
"##;
