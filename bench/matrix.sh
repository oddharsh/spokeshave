#!/bin/bash
# Every parser x corpus x mode x runtime, each cell in a fresh process, the whole
# matrix twice and interleaved so a slow patch of machine time hits every parser.
# PARSERS, CORPORA, MODES and RUNTIMES narrow it; results land in results.jsonl.
set -euo pipefail
cd "$(dirname "$0")"
PARSERS=${PARSERS:-"terser acorn meriyah babel swc-core swc-wasm oxc oxc-raw swc-next yuku"}
CORPORA=${CORPORA:-"minified twins census"}
MODES=${MODES:-"parse walk scope"}
RUNTIMES=${RUNTIMES:-"bun node"}
out=results.jsonl
: > $out
for rep in 1 2; do
  for rt in $RUNTIMES; do
    for corpus in $CORPORA; do
      for mode in $MODES; do
        for p in $PARSERS; do
          # oxc's raw transfer needs Node's buffer APIs; rawTransferSupported() is false on Bun.
          [ "$rt" = bun ] && [ "$p" = oxc-raw ] && continue
          line=$(timeout 300 "$rt" bench.ts "$p" "$corpus" "$mode" | tail -1) || { echo "$rt $p $corpus $mode failed" >&2; continue; }
          echo "{\"rep\":$rep,\"rt\":\"$rt\",${line:1}" >> $out
        done
      done
    done
  done
done
