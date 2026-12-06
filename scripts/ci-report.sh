#!/usr/bin/env bash
# Turn a cargo build/clippy/test log into GitHub annotations with context.
#
# Usage: scripts/ci-report.sh <title> <log> [--fail-on-error]
#
# Every Rust error is emitted with its message plus the source line it points
# at, so the failure can be understood from the PR annotation alone (the
# sandbox used for development cannot download the raw CI logs).
set -euo pipefail

TITLE="${1:?title}"
LOG="${2:?log file}"
MODE="${3:-}"

emit() {
  local line="$1"
  # `::` and `%` are reserved by the workflow-command protocol.
  line="${line//'%'/'%25'}"
  line="${line//$'\r'/}"
  line="${line//$'\n'/ }"
  line="${line:0:1800}"
  echo "::error title=${TITLE}::${line}"
}

if [[ ! -s "$LOG" ]]; then
  echo "no diagnostics produced"
  exit 0
fi

total=$(grep -cE '^(error|warning)(\[[A-Za-z0-9]+\])?:' "$LOG" || true)
echo "== $TITLE: $total compiler messages in $LOG"

# Emit each error with up to 6 following lines (the `--> file:line` and code).
awk '
  /^error(\[[A-Za-z0-9]+\])?:/ {
    buf = $0; n = 0; collecting = 1; next
  }
  collecting {
    if ($0 ~ /^(error|warning)(\[[A-Za-z0-9]+\])?:/ || $0 ~ /^$/) {
      print buf; collecting = 0
    } else {
      buf = buf " ⏎ " $0; n++
      if (n >= 6) { print buf; collecting = 0 }
    }
  }
  END { if (collecting) print buf }
' "$LOG" | head -80 > /tmp/error-blocks.txt

while IFS= read -r block; do
  emit "$block"
done < /tmp/error-blocks.txt

# Test failures: `---- name stdout ----` blocks and the failures list.
awk '
  /^---- .* stdout ----$/ { printing = 1; buf = $0; n = 0; next }
  printing {
    if (/^failures:$/ || /^---- .* stdout ----$/) { print buf; printing = 0; next }
    buf = buf " ⏎ " $0; n++
    if (n >= 8) { print buf; printing = 0 }
  }
  END { if (printing) print buf }
' "$LOG" | head -40 | while IFS= read -r block; do echo "::error title=${TITLE}-FAIL::$block"; done || true
grep -A20 '^failures:$' "$LOG" | head -24 | while IFS= read -r line; do
  echo "::error title=${TITLE}-FAILED-TEST::$line"
done || true

echo "== last 80 log lines =="
tail -80 "$LOG"

# Gate mode: fail when the compiler reported an error or the test harness
# reported failures. (A plain `::error` annotation does not fail a step; the
# exit code does.)
if [[ "$MODE" == "--fail-on-error" ]]; then
  if grep -qE '^(error(\[[A-Za-z0-9]+\])?:|error: )' "$LOG"; then
    echo "gate: compiler errors present"
    exit 1
  fi
  if grep -qE '^test result: FAILED' "$LOG"; then
    echo "gate: failing tests"
    exit 1
  fi
  if grep -qE '^error: test failed' "$LOG"; then
    echo "gate: test target failed to run"
    exit 1
  fi
fi
exit 0
