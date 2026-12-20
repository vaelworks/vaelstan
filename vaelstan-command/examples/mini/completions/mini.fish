function __mini_path_is
set -l t (commandline -opc)
set -l u (commandline --current-token)
set -l n (count $t)
if test $n -gt 1
if test "$t[$n]" = "$u"
set n (math $n - 1)
end
end
set -l p ""
set -l s 0
set -l d 0
set -l i 2
while test $i -le $n
set -l k $t[$i]
if test $s -eq 1
set s 0
else if test $d -eq 1
true
else if test "$k" = "--"
set d 1
else
switch "$p:$k"
case ':list'
set p 'list'
case ':check'
set p 'check'
case ':completions'
set p 'completions'
case 'list:--limit'
set s 1
case '*'
true
end
end
set i (math $i + 1)
end
if test $s -eq 1
return 1
end
if test $d -eq 1
return 1
end
test "$p" = "$argv[1]"
end
complete -c 'mini' -f -n '__mini_path_is \'\'' -a 'list'
complete -c 'mini' -f -n '__mini_path_is \'\'' -a 'check'
complete -c 'mini' -f -n '__mini_path_is \'\'' -a 'completions'
complete -c 'mini' -f -n '__mini_path_is \'\'' -s h -l help
complete -c 'mini' -f -n '__mini_path_is \'list\'' -l limit -r
complete -c 'mini' -f -n '__mini_path_is \'list\'' -s h -l help
complete -c 'mini' -f -n '__mini_path_is \'check\'' -s h -l help
complete -c 'mini' -f -n '__mini_path_is \'completions\'' -s h -l help
