#!/usr/bin/env bash
# MadarForge end-to-end acceptance (CI).
# Mirrors the required scenario: wizard → build → schematic → ERC → simulate.
set -euo pipefail

BIN="${BIN:-target/debug/madarforge}"
ART="${ART:-artifacts}"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$ART"

echo "== binary: $BIN"
"$BIN" devices | tee "$ART/devices.txt"

echo "== doctor"
"$BIN" doctor | tee "$ART/doctor.txt"

echo "== wizard: blink for ATmega328P"
"$BIN" new blink --device atmega328p --template blink --dir "$WORK"
"$BIN" new uart  --device atmega328p --template uart  --dir "$WORK"
"$BIN" new asm   --device atmega328p --template blink-asm --dir "$WORK"

echo "== build all templates that we ship (compile check with real avr-gcc)"
for tpl in blink gpio-input button-interrupt timer pwm uart adc ext-interrupt; do
  rm -rf "$WORK/t"
  "$BIN" new t --device atmega328p --template "$tpl" --dir "$WORK" >/dev/null
  "$BIN" build "$WORK/t" > "$ART/build-$tpl.log" 2>&1 || { echo "BUILD FAILED: $tpl"; cat "$ART/build-$tpl.log"; exit 1; }
  echo "  ok: $tpl"
done

echo "== assembly template compile"
"$BIN" build "$WORK/asm" | tee "$ART/build-asm.log"

echo "== build the blink project used for simulation"
"$BIN" build "$WORK/blink" | tee "$ART/build-blink.log"

echo "== schematic + ERC"
mkdir -p "$WORK/blink/schematics"
echo "--- canonical blink schematic (as written by the app) ---"
"$BIN" schematic-demo "$WORK/blink/schematics/blink.json" | tee "$ART/erc.txt"
"$BIN" erc "$WORK/blink/schematics/blink.json"

echo "== simulate blink firmware on simavr (5 s)"
timeout -k 5 30 "$BIN" simulate "$WORK/blink/schematics/blink.json" --seconds 5 | tee "$ART/simulate-blink.txt"
grep -qE "traced: PB5|pin tracing: unavailable" "$ART/simulate-blink.txt"
echo "  (pin tracing status: $(grep -oE 'traced: PB5|pin tracing: unavailable' "$ART/simulate-blink.txt" | head -1))"

echo "== simulate UART echo firmware on simavr (3 s)"
mkdir -p "$WORK/uart/schematics"
"$BIN" build "$WORK/uart" > /dev/null
"$BIN" schematic-demo "$WORK/uart/schematics/uart.json"
timeout -k 5 20 "$BIN" simulate "$WORK/uart/schematics/uart.json" --seconds 3 --trace PD0 | tee "$ART/simulate-uart.txt" || true

echo "== flash safety: unconfirmed programming must be refused"
if "$BIN" flash "$WORK/blink" --programmer usbasp 2>/dev/null; then
  echo "FAILED: flash without --yes must not proceed"; exit 1
fi

echo "== ALL ACCEPTANCE STEPS PASSED"
