#!/usr/bin/env bash
# Self-hosting bootstrap check for tools/selfhost/nsc.ns
#
#   stage1: reference compiler (nospace20) compiles nsc.ns -> tmp/selfhost/nsc1.ws
#   stage2: nsc1.ws compiles nsc.ns                       -> tmp/selfhost/nsc2.ws
#   stage3: nsc2.ws compiles nsc.ns                       -> tmp/selfhost/nsc3.ws
#   nsc2.ws and nsc3.ws must be byte-identical (fixpoint)
#
# extra arguments are passed to whitespace20 when running nsc
# (e.g. --strict-heap, --randomize-heap)
set -euo pipefail
cd "$(dirname "$0")/../.."
NOSPACE20=${NOSPACE20:-target/release/nospace20}
WHITESPACE20=${WHITESPACE20:-target/release/whitespace20}
SRC=tools/selfhost/nsc.ns
OUT=tmp/selfhost
mkdir -p "$OUT"

"$NOSPACE20" --opt all "$SRC" -o "$OUT/nsc1.ws"
echo "stage1: $OUT/nsc1.ws ($(wc -c < "$OUT/nsc1.ws") bytes, by reference compiler)"

for n in 2 3; do
  prev=$((n - 1))
  "$WHITESPACE20" "$@" -i "$SRC" "$OUT/nsc${prev}.ws" > "$OUT/nsc${n}.ws"
  if [ "$(tr -d ' \t\n' < "$OUT/nsc${n}.ws" | wc -c)" -ne 0 ]; then
    echo "stage${n}: compile error: $(cat "$OUT/nsc${n}.ws")"
    exit 1
  fi
  echo "stage${n}: $OUT/nsc${n}.ws ($(wc -c < "$OUT/nsc${n}.ws") bytes, by nsc${prev}.ws)"
done

if cmp -s "$OUT/nsc2.ws" "$OUT/nsc3.ws"; then
  echo "OK: fixpoint reached (nsc2.ws == nsc3.ws)"
else
  echo "NG: nsc2.ws and nsc3.ws differ"
  exit 1
fi
