# Round 44 — Differential-scan convergence

## Context

Round 43 (v0.5.23, commit 05ef34b) shipped `scripts/difftest-scan.sh` with 55 green
cases. An in-flight edit (uncommitted, 2026-11-28 21:51) expanded it to ~95 cases
adding join/od/fmt/expand/basename/expr/factor/numfmt/split/base64/comm/strings/
tsort/pr plus deeper sort/uniq/sed/cut coverage. Running it yields pass=71 fail=24.

This plan converges the expanded scan. Root causes found by probing both sides
(GNU = /usr/bin, RuxCmd = release binaries):

1. **Script artifacts** — path normalization only stripped `/tmp/` from GNU and a
   `C:/.../Temp/` pattern from RuxCmd while `$D` itself stayed literal on each side
   (sort -c/head -v/wc/md5sum); `sort -b` diff was the same path; `sort -M` case was
   broken shell quoting (`sh -c` with unquoted $BIN); `pr -h` was asserted with -l 10
   where GNU suppresses headers (needs >=2 pages, i.e. 9 lines at -l 5); `split`
   cases used a positional prefix, but this split takes `-o PREFIX`.
2. **Genuine CLI gaps** exposed by the new cases:
   - join: `-a1/-a2/--check-order` and `-o FIELDS` options absent
   - od: `-b` shorthand absent
   - uniq: `-w N` option absent
   - sort: `-k2.3` (field-character offsets) and `-M` (month sort) absent
   - sed: a/i/c commands, step/star-step addresses, `~`, `addr,+N`, `!` absent
   - split: script must use `-o` (implementation supports -l/-n)

## Global constraints

- Every expectation comes from `/usr/bin` GNU output actually observed (never from
  PATH, which has RuxCmd binaries installed).
- Every CLI behavior change gets a Rust integration test written first (RED), then
  minimal implementation (GREEN), then the full difftest-scan green.
- Keep the expanded coverage; do not delete genuine gaps to force green.
- Do not commit to `main` before the final review; use the SDD ledger in
  `.superpowers/sdd/2026-11-29-round44-diffscan-convergence/progress.md`.

## Task 1 — Script artifacts: make assertions match both CLIs

- [x] Fix path normalization in `cmp_case` and `cmp_sh` to canonicalize `$D` on both sides.
- [x] Fix `sort -M` to use a file operand, not `sh -c` quoting.
- [x] Fix `pr -h` case to force headers (9 lines / `-l 5`).
- [x] Fix `split -l 2` / `split -n 3` to use `-o PREFIX`.
- [x] Run scan; expect only genuine CLI gaps remain.

## Task 2 — join `-a`/`-o` and od `-b`, uniq `-w`

- [x] RED: integration tests in crates/join, crates/od, crates/uniq.
- [x] GREEN: implement options with GNU semantics observed above.
- [x] Scan: join -a1/-o, od -b, uniq -w2 green.

## Task 3 — sort `-M` and `-k F.C`

- [x] RED: integration tests in crates/sort/tests.
- [x] GREEN: month comparison + field-character offsets (see main.rs parse_key_spec / extract_key).
- [x] Scan: sort -M, sort -k2.3 green.

## Task 4 — sed a/i/c + address extensions

- [x] RED: integration tests in crates/sed/tests for `2a text`, `2i text`, `2c text`,
      `1~2d`, `2,+1d`, `2!d`.
- [x] GREEN: extend parser/executor; preserve existing p/d/q/s/y/z behavior.
- [x] Scan: all six sed cases green.

## Task 5 — Full verification + ledger + commit

- [x] Run `bash scripts/difftest-scan.sh` → pass=N fail=0.
- [x] Run workspace verification (fmt/check/clippy/tests, excluding the four
      restricted packages per Round 41-43 convention).
- [x] Write Round 44 ledger entry in `.superpowers/sdd/progress.md`.
- [x] Final whole-branch review; commit.
