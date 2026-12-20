Register-ArgumentCompleter -CommandName 'mini' -ScriptBlock {
param($w, $a, $z)
if ($null -eq $w) { $w = '' }
$p = ''
$s = $false
$d = $false
$e = @($a.CommandElements)
for ($i = 1; $i -lt $e.Count - 1; $i++) {
$k = $e[$i].Text
if ($s) {
$s = $false
continue
}
if ($d) {
continue
}
if ($k -eq '--') {
$d = $true
continue
}
switch -CaseSensitive ($p + ':' + $k) {
':list' { $p = 'list' }
':check' { $p = 'check' }
':completions' { $p = 'completions' }
'list:--limit' { $s = $true }
default { }
}
}
$c = @()
switch -CaseSensitive $p {
'' {
if ($w.StartsWith('-')) {
$c = @('-h', '--help')
} else {
$c = @('list', 'check', 'completions')
}
}
'list' {
if ($w.StartsWith('-')) {
$c = @('--limit', '-h', '--help')
} else {
$c = @()
}
}
'check', 'completions' {
if ($w.StartsWith('-')) {
$c = @('-h', '--help')
} else {
$c = @()
}
}
}
if ($s -or $d) {
$c = @()
}
foreach ($x in $c) {
if ($x.StartsWith($w, [System.StringComparison]::Ordinal)) {
[System.Management.Automation.CompletionResult]::new($x, $x)
}
}
}
