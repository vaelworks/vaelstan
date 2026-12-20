#!/bin/sh
# Offline fake provider for vaelstan-server tests and the local smoke
# run ONLY. Never a production provider.
#
# Speaks the provider protocol the server consumes from
# `opencode run --format json`: newline-delimited JSON events with a `type`.
# Arguments: [--session <id>]  (mirrors the real provider's session capture)
# Stdin: the full prompt text.
#
# Behaviour is steered by markers inside the prompt text:
#   __sleep__     emit step_start + one text event, record pid, sleep 60
#   __malformed__ emit a non-JSON line after step_start
#   __error__     emit an error event (with a secret-looking string that
#                 must never reach the browser) and exit 3
# Otherwise two text events: "reply session=<id> count=<n>" and "second-part".
# Counters live in the working directory (the per-conversation scratch dir),
# so continuity and isolation are observable from the reply text.

session=""
prev=""
for a in "$@"; do
  if [ "$prev" = "--session" ]; then
    session="$a"
  fi
  prev="$a"
done

prompt=$(cat)

if [ -z "$session" ]; then
  # Session numbering is global to the scratch root (the parent of the
  # per-conversation working directory), so distinct conversations get
  # distinct fake sessions within one server run.
  global_dir=$(dirname "$PWD")
  n=0
  if [ -f "$global_dir/fake_next" ]; then
    n=$(cat "$global_dir/fake_next")
  fi
  n=$((n + 1))
  printf %s "$n" > "$global_dir/fake_next"
  session="ses_fake_$n"
fi

counter_file="fake_count_$session"
count=0
if [ -f "$counter_file" ]; then
  count=$(cat "$counter_file")
fi
count=$((count + 1))
printf %s "$count" > "$counter_file"

printf '{"type":"step_start","sessionID":"%s","part":{"type":"step-start"}}\n' "$session"

case "$prompt" in
  *__sleep__*)
    printf '{"type":"text","sessionID":"%s","part":{"type":"text","text":"started"}}\n' "$session"
    printf %s "$$" > fake-sleep.pid
    exec sleep 60
    ;;
  *__malformed__*)
    printf 'this is not json at all\n'
    exit 0
    ;;
  *__error__*)
    printf '{"type":"error","sessionID":"%s","error":{"name":"FakeError","data":{"message":"fake failure FAKE_SECRET_SHOULD_NOT_LEAK"}}}\n' "$session"
    exit 3
    ;;
esac

printf '{"type":"text","sessionID":"%s","part":{"type":"text","text":"reply session=%s count=%s"}}\n' "$session" "$session" "$count"
printf '{"type":"text","sessionID":"%s","part":{"type":"text","text":"second-part"}}\n' "$session"
printf '{"type":"step_finish","sessionID":"%s","part":{"type":"step-finish","reason":"stop"}}\n' "$session"
exit 0
