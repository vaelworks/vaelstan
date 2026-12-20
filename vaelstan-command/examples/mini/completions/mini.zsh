#compdef mini
_mini() {
local w="${words[CURRENT]}" p="" k s=0 d=0 i
for ((i = 2; i < CURRENT; i++)); do
k="${words[i]}"
if (( s )); then
s=0
continue
fi
if (( d )); then
continue
fi
if [[ "$k" == "--" ]]; then
d=1
continue
fi
case "$p:$k" in
':list') p='list' ;;
':check') p='check' ;;
':completions') p='completions' ;;
'list:--limit') s=1 ;;
(*) ;;
esac
done
local -a c=()
case "$p" in
'') if [[ "$w" == -* ]]; then c=(-h --help); else c=(list check completions); fi ;;
'list') if [[ "$w" == -* ]]; then c=(--limit -h --help); else c=(); fi ;;
'check'|'completions') if [[ "$w" == -* ]]; then c=(-h --help); else c=(); fi ;;
esac
if (( s || d )); then
c=()
fi
if (( ${#c[@]} )); then
compadd -- "${c[@]}"
fi
}
if (( ${+functions[compdef]} )); then
compdef _mini mini
fi
