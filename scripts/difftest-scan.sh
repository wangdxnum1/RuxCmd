#!/usr/bin/env bash
# Systematic GNU vs RuxCmd differential scan over core commands and
# argument combinations. Deterministic inputs; compares stdout+stderr+exit.
# Usage: bash scripts/difftest-scan.sh
set -u
R=${1:-/c/Users/Tim/Work/my-projects/RuxCmd/target/x86_64-pc-windows-msvc/release}
# cmp_sh cd's into the temp dir before invoking "$R/<tool>.exe"; a relative R
# would then dangle. Resolve R to an absolute path once, up front.
R=$(cd "$R" 2>/dev/null && pwd -P || printf '%s' "$R")
export R
export GNU_BIN=/usr/bin
D=$(mktemp -d 2>/dev/null || echo /tmp/ruxcmd-scan)
TDIR=$D
export TDIR
mkdir -p "$D"
fail=0
pass=0
known=0
lagging=0
skipped=0
failed_cases=()

# Exit contract: any failed scenario makes the whole scan fail. Keeping this
# in finish() lets --self-test exercise the exact same path as a real scan.
finish() {
  echo "=== pass=$pass fail=$fail known=$known lagging=$lagging skipped=$skipped ==="
  if [ "$fail" -gt 0 ]; then
    printf '%s\n' "${failed_cases[@]}"
    exit 1
  fi
  exit 0
}

# Classify the reference by its --version banner. "winux" means the binary at
# $GNU_BIN is WinuxCmd, NOT GNU, so a difference against it is evidence about
# the reference, not about RuxCmd. A probe that cannot run the binary fails
# (return 2); callers must treat that as an error, never as "gnu".
probe_ref_kind() {
  local bin="$1" banner
  if ! banner=$("$bin" --version 2>&1); then return 2; fi
  case "$banner" in
    *WinuxCmd*) echo winux ;;
    *)          echo gnu ;;
  esac
}

# Controlled proof of the exit contract (Round 46 acceptance):
#   bash scripts/difftest-scan.sh --self-test match     -> exit 0
#   bash scripts/difftest-scan.sh --self-test mismatch  -> exit 1
# No product binary or reference tool is involved.


if [ "${1:-}" = "--self-test" ] && { [ -z "${2:-}" ] || [ "${2:-}" = "match" ] || [ "${2:-}" = "mismatch" ]; }; then
  left=$(printf 'same'); right=$(printf 'same')
  if [ "${2:-match}" = "mismatch" ]; then right=$(printf 'different'); fi
  if [ "$left" = "$right" ]; then
    pass=$((pass+1))
  else
    fail=$((fail+1)); failed_cases+=("self-test controlled mismatch")
    echo "FAIL: self-test controlled mismatch"
  fi
  finish
fi

# Deterministic fixtures.
printf 'banana\nApple\ncherry\napple\nbanana\ndate\n' > "$D/w.txt"
printf 'a,b,c\n1,2,3\nx,y\n' > "$D/c.csv"
printf '10\n2\n33\n1\n' > "$D/n.txt"
printf '  lead\ntrail   \nmiddle\n\nend\n' > "$D/s.txt"
printf 'k1 v1\nk2 v2\nk1 v3\n' > "$D/kv.txt"
printf 'one\ntwo\nthree\nfour\nfive\n' > "$D/m.txt"

chk() {
  local desc="$1"; shift
  local gout rout
  gout=$("$@" 2>&1; echo "XEXIT=$?")
  rout=$(RUXCMD_OUT=yes "$@" 2>&1; echo "XEXIT=$?")
  return 0
}

# Compare helper: runs the same argv with GNU binary or RuxCmd binary and
# compares stdout, stderr and exit code. When STDIN_FILE is set, each side
# gets its own redirect so one run cannot exhaust shared stdin.
# NORMALIZE_PR collapses GNU's 3-line centered page header and RuxCmd's
# 5-line banner header to a common token for pr -h comparisons.
STDIN_FILE=""
NORMALIZE_PR=0
cmp_case() {
  local desc="$1"; shift
  local gnu_cmd="$1"; shift   # name of GNU binary
  local rux="$1"; shift       # path of RuxCmd binary
  local normalize_sep="${NORMALIZE_PATH_SEP:-0}"
  local g_out r_out g_err r_err g_code r_code
  # The reference is a bare command name (e.g. "rev"). If the reference tree does
  # not ship that tool (util-linux `rev` is absent from Git-for-Windows), there is
  # nothing to compare against: skip with a visible line instead of a false red.
  if ! command -v "$gnu_cmd" >/dev/null 2>&1; then
    skipped=$((skipped+1)); echo "SKIP (reference tool missing): $desc ($gnu_cmd)"; return 0
  fi
  if [ -n "$STDIN_FILE" ]; then
    g_out=$("$gnu_cmd" "$@" < "$STDIN_FILE" 2>/tmp/g.err; echo "XEXIT=$?")
    r_out=$("$rux" "$@" < "$STDIN_FILE" 2>/tmp/r.err; echo "XEXIT=$?")
  else
    g_out=$("$gnu_cmd" "$@" 2>/tmp/g.err; echo "XEXIT=$?")
    r_out=$("$rux" "$@" 2>/tmp/r.err; echo "XEXIT=$?")
  fi
  g_err=$(cat /tmp/g.err)
  r_err=$(cat /tmp/r.err)
  g_code="${g_out##*XEXIT=}"
  r_code="${r_out##*XEXIT=}"
  # Path display differs by construction (MSYS converts native exe argv), so
  # normalize temp-dir paths before comparing.
  # $D is an MSYS path (/tmp/...) for GNU but a native path (C:/.../Temp/...)
  # for RuxCmd. Normalize both to a fixed token so path-bearing output
  # (sort -c diagnostics, head -v headers, wc/md5sum filenames) compares.
  g_out=$(printf '%s' "$g_out" | sed "s|$D|T|g; s|/tmp/[^/]*/|T/|g")
  r_out=$(printf '%s' "$r_out" | sed "s|$D|T|g; s|C:/[^ ]*Temp/.*tmp[^/]*/|T/|g")
  if [ "$normalize_sep" = 1 ]; then
    # Round 46: recursive grep prints '/' on the reference side and '\' on
    # the native Windows side. Fold only the path separator; bytes inside
    # matched lines (spaces, newlines, grouping) are otherwise untouched.
    g_out=$(printf '%s' "$g_out" | tr '/' '\\')
    r_out=$(printf '%s' "$r_out" | tr '/' '\\')
  fi
  if [ "$NORMALIZE_PR" = 1 ]; then
    # GNU and RuxCmd render the page banner differently (3 vs 5 lines,
    # different layout). Strip banner lines from both and compare only the
    # paginated content plus trailing blanks.
    # Only exact full-page-header shapes become PRHEADER; a bare date-time
    # prefix (e.g. a content line "2026-11-29 10:30 DATA") is left intact.
    g_out=$(printf '%s' "$g_out" | sed '/./,$!d' | sed -E 's/^[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2} +HEADER +Page [0-9]+$/PRHEADER/')
    # Rux banners are 3 lines; collapse the exact trio to one token.
    r_out=$(printf '%s' "$r_out" | sed '/./,$!d' | awk '
      BEGIN { done=0 }
      !done && $0 ~ /^[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2} +Page [0-9]+$/ {
        if ((getline a)>0 && a ~ /^ +HEADER +$/ && (getline b)>0 && b ~ /^=+$/) {
          print "PRHEADER"; done=1; next
        }
      }
      { print }
    ')
  fi
  g_err=$(printf '%s' "$g_err" | sed "s|$D|T|g; s|/tmp/[^/]*/|T/|g")
  r_err=$(printf '%s' "$r_err" | sed "s|$D|T|g; s|C:/[^ ]*Temp/.*tmp[^/]*/|T/|g")
  if [ "$g_out" = "$r_out" ] && [ "$g_err" = "$r_err" ]; then
    pass=$((pass+1))
  else
    fail=$((fail+1))
    failed_cases+=("$desc (exit g=$g_code r=$r_code)")
    echo "FAIL: $desc"
    diff <(printf '%s\n---stderr---\n%s\n' "$g_out" "$g_err") <(printf '%s\n---stderr---\n%s\n' "$r_out" "$r_err") | head -8
  fi
}

# Record a scenario where the local reference is known NOT to be GNU. The
# reference binary lives in /usr/bin and reports "WinuxCmd 1.2.1"; native GNU
# binaries cannot start in this environment. We still RUN both sides and
# record their bytes/exit codes, but we never let a WinuxCmd-only difference
# fail the scan or drive a product change. Each invocation is counted in the
# `known` tally and printed as an explicit GNU-unverified scenario.
known_diff() {
  local desc="$1"; shift
  local gnu_cmd="$1"; shift   # name of reference binary
  local rux="$1"; shift       # path of RuxCmd binary
  local g_out r_out g_code r_code
  if [ -n "$STDIN_FILE" ]; then
    g_out=$("$gnu_cmd" "$@" < "$STDIN_FILE" 2>/tmp/g.err; echo "XEXIT=$?")
    r_out=$("$rux" "$@" < "$STDIN_FILE" 2>/tmp/r.err; echo "XEXIT=$?")
  else
    g_out=$("$gnu_cmd" "$@" 2>/tmp/g.err; echo "XEXIT=$?")
    r_out=$("$rux" "$@" 2>/tmp/r.err; echo "XEXIT=$?")
  fi
  g_code="${g_out##*XEXIT=}"
  r_code="${r_out##*XEXIT=}"
  known=$((known+1))
  echo "KNOWN (GNU unverified): $desc (exit g=$g_code r=$r_code)"
  echo "  reference stdout: $(printf '%s' "$g_out" | tr '\n' '|')"
  echo "  ruxcmd    stdout: $(printf '%s' "$r_out" | tr '\n' '|')"
  echo "  reference stderr: $(cat /tmp/g.err | tr '\n' '|')"
  echo "  ruxcmd    stderr: $(cat /tmp/r.err | tr '\n' '|')"
}

# Compare a scenario whose ONLY trustworthy arbiter is a real GNU (Round 47).
# REF_KIND=gnu  -> identical to cmp_case: equality passes, a difference fails.
# REF_KIND=winux -> the reference is known not to be GNU, so its output is
#   not evidence either way. Both sides still run (a crash or a wrong exit
#   stays visible); the scenario is counted in `lagging` and printed as one
#   line so the log stays auditable without the byte dumps known_diff emits.
cmp_gnu_only() {
  if [ "$REF_KIND" = gnu ]; then
    cmp_case "$@"
    return
  fi
  local desc="$1"; shift
  local gnu_cmd="$1"; shift
  local rux="$1"; shift
  local g_out r_out g_code r_code
  if [ -n "$STDIN_FILE" ]; then
    g_out=$("$gnu_cmd" "$@" < "$STDIN_FILE" 2>/tmp/g.err; echo "XEXIT=$?")
    r_out=$("$rux" "$@" < "$STDIN_FILE" 2>/tmp/r.err; echo "XEXIT=$?")
  else
    g_out=$("$gnu_cmd" "$@" 2>/tmp/g.err; echo "XEXIT=$?")
    r_out=$("$rux" "$@" 2>/tmp/r.err; echo "XEXIT=$?")
  fi
  g_code="${g_out##*XEXIT=}"
  r_code="${r_out##*XEXIT=}"
  lagging=$((lagging+1))
  echo "LAGGING (reference is not GNU): $desc (exit g=$g_code r=$r_code)"
}

# Run two independent shell scripts (one per implementation) and compare.
cmp_sh() {
  local desc="$1" g_script="$2" r_script="$3"
  local g_out r_out
  g_out=$(bash -c "$g_script" 2>&1; echo "XEXIT=$?")
  r_out=$(bash -c "$r_script" 2>&1; echo "XEXIT=$?")
  g_out=$(printf '%s' "$g_out" | sed "s|$D|T|g; s|/tmp/[^/]*/|T/|g")
  r_out=$(printf '%s' "$r_out" | sed "s|$D|T|g; s|C:/[^ ]*Temp/.*tmp[^/]*/|T/|g")
  if [ "$g_out" = "$r_out" ]; then
    pass=$((pass+1))
  else
    fail=$((fail+1))
    failed_cases+=("$desc")
    echo "FAIL: $desc"
    diff <(printf '%s\n' "$g_out") <(printf '%s\n' "$r_out") | head -8
  fi
}

# Byte-safe comparison for NUL-terminated output. Runs each side to a
# separate file, normalizes temp-dir paths in-place, then compares raw bytes
# with cmp(1). Needed because Bash command substitution drops NUL bytes.
cmp_case_bytes() {
  local desc="$1"; shift
  local gnu_cmd="$1"; shift
  local rux="$1"; shift
  local g_file="$D/g.bytes" r_file="$D/r.bytes" g_code r_code
  if [ -n "$STDIN_FILE" ]; then
    "$gnu_cmd" "$@" < "$STDIN_FILE" > "$g_file" 2> "$D/g.err"; g_code=$?
    "$rux" "$@" < "$STDIN_FILE" > "$r_file" 2> "$D/r.err"; r_code=$?
  else
    "$gnu_cmd" "$@" > "$g_file" 2> "$D/g.err"; g_code=$?
    "$rux" "$@" > "$r_file" 2> "$D/r.err"; r_code=$?
  fi
  # Normalize path bytes with Python (grep/sed drop NUL); compare raw bytes.
  python - "$D" "$g_file" "$r_file" "$D/g.err" "$D/r.err" <<'PY'
import sys
d = sys.argv[1].encode()
for path in sys.argv[2:]:
    p = bytes(path, 'utf-8')
    b = open(p, 'rb').read()
    b = b.replace(d, b'T')
    b = re.sub(rb'/tmp/[^/]*/', b'T/', b)
    # Rux side may show native C:/.../Temp path
    import re
    b = re.sub(rb'C:/[^ ]*Temp/.*tmp[^/]*/', b'T/', b)
    open(p, 'wb').write(b)
PY
  if [ "$g_code" = "$r_code" ] && cmp -s "$g_file" "$r_file" && cmp -s "$D/g.err" "$D/r.err"; then
    pass=$((pass+1))
  else
    fail=$((fail+1))
    failed_cases+=("$desc (exit g=$g_code r=$r_code)")
    echo "FAIL: $desc"
    echo "--- stdout (hex) ---"
    od -An -tx1 "$g_file" | head -4
    od -An -tx1 "$r_file" | head -4
    echo "--- stderr ---"
    cat "$D/g.err" "$D/r.err" | head -8
  fi
}

# Determinism check: the same implementation twice with identical arguments
# must produce identical output (shuf --random-source permutations are not
# guaranteed to match across implementations).
cmp_self() {
  local desc="$1"; shift
  local a b
  a=$("$@" 2>&1; echo "XEXIT=$?")
  b=$("$@" 2>&1; echo "XEXIT=$?")
  if [ "$a" = "$b" ]; then
    pass=$((pass+1))
  else
    fail=$((fail+1))
    failed_cases+=("$desc")
    echo "FAIL: $desc (nondeterministic)"
  fi
}

if [ "${1:-}" = "--self-test" ] && [ "${2:-}" = "refkind" ]; then
  # Exercise the production probe with three fake reference binaries.
  fake="$D/fake-ref"; mkdir -p "$fake"
  printf '#!/usr/bin/env bash\necho "sort (WinuxCmd 1.2.1) 1.2.1"\n' > "$fake/winux-sort"
  printf '#!/usr/bin/env bash\necho "sort (GNU coreutils) 8.32"\n' > "$fake/gnu-sort"
  printf '#!/usr/bin/env bash\nexit 3\n' > "$fake/dead-sort"
  chmod +x "$fake"/*
  got=$(probe_ref_kind "$fake/winux-sort")
  if [ "$got" = winux ]; then pass=$((pass+1)); else fail=$((fail+1)); failed_cases+=("refkind: WinuxCmd banner -> winux (got '$got')"); fi
  got=$(probe_ref_kind "$fake/gnu-sort")
  if [ "$got" = gnu ]; then pass=$((pass+1)); else fail=$((fail+1)); failed_cases+=("refkind: GNU banner -> gnu (got '$got')"); fi
  if probe_ref_kind "$fake/dead-sort" >/dev/null 2>&1; then
    fail=$((fail+1)); failed_cases+=("refkind: unrunnable reference must fail the probe")
  else
    pass=$((pass+1))
  fi
  finish
fi

if [ "${1:-}" = "--self-test" ] && [ "${2:-}" = "skip" ]; then
  # A missing reference tool must be a visible skip, not a failure.
  pass=0; fail=0; known=0; lagging=0; skipped=0; failed_cases=()
  cmp_case "self-test skip" "no-such-reference-tool-xyz" "$R/true.exe"
  if [ "$skipped" = 1 ] && [ "$fail" = 0 ] && [ "$pass" = 0 ]; then pass=1; skipped=0; else fail=1; failed_cases+=("skip: want skipped=1 fail=0, got skipped=$skipped fail=$fail"); fi
  finish
fi

if [ "${1:-}" = "--self-test" ] && [ "${2:-}" = "gnuonly" ]; then
  # cmp_gnu_only must compare against a real GNU exactly like cmp_case, but
  # against a non-GNU reference it must only record (LAGGING), never pass
  # or fail. Both branches are exercised with fake binaries.
  fake="$D/fake-gnu"; mkdir -p "$fake/ref" "$fake/rux"
  printf '#!/usr/bin/env bash\necho ref-out\n' > "$fake/ref/same"
  printf '#!/usr/bin/env bash\necho ref-out\n' > "$fake/rux/same"
  printf '#!/usr/bin/env bash\necho ref-out\n' > "$fake/ref/diff"
  printf '#!/usr/bin/env bash\necho OTHER\n' > "$fake/rux/diff"
  chmod +x "$fake"/*/*
  REF_KIND=winux; lagging=0; pass=0; fail=0
  cmp_gnu_only "selftest winux same" "$fake/ref/same" "$fake/rux/same"
  cmp_gnu_only "selftest winux diff" "$fake/ref/diff" "$fake/rux/diff"
  if [ "$lagging" = 2 ] && [ "$pass" = 0 ] && [ "$fail" = 0 ]; then pass=1; fail=0; else fail=1; pass=0; failed_cases+=("gnuonly/winux: want lagging=2 pass=0 fail=0, got lagging=$lagging pass=$pass fail=$fail"); fi
  REF_KIND=gnu; lagging=0; pass=0; fail=0
  cmp_gnu_only "selftest gnu same" "$fake/ref/same" "$fake/rux/same"
  cmp_gnu_only "selftest gnu diff" "$fake/ref/diff" "$fake/rux/diff"
  if [ "$lagging" = 0 ] && [ "$pass" = 1 ] && [ "$fail" = 1 ]; then pass=$((pass+1)); fail=0; else fail=1; failed_cases+=("gnuonly/gnu: want lagging=0 pass=1 fail=1, got lagging=$lagging pass=$pass fail=$fail"); fi
  finish
fi

BIN=$R

# ---- Reference provenance (Round 46 acceptance) ----------------------------
# Every scenario runs the reference actually present at $GNU_BIN. Record its
# path/version and the active locale so results are reproducible. A missing or
# unstartable reference is an explicit error, never equality evidence.
for ref_tool in grep numfmt sort join sed; do
  if [ ! -x "$GNU_BIN/$ref_tool" ]; then
    echo "ERROR: reference tool missing or not executable: $GNU_BIN/$ref_tool" >&2
    exit 2
  fi
done
echo "REFERENCE: dir=$GNU_BIN grep=$("$GNU_BIN/grep" --version 2>&1 | head -1)"
echo "REFERENCE: numfmt=$("$GNU_BIN/numfmt" --version 2>&1 | head -1)"
# Reference kind (Round 47): the same scan runs against a real GNU on CI and
# against WinuxCmd locally. Every scenario below switches on REF_KIND so the
# comparison mode follows the reference actually present, never a human's
# memory of which machine it is.
if ! REF_KIND=$(probe_ref_kind "$GNU_BIN/sort"); then
  echo "ERROR: cannot probe reference kind: $GNU_BIN/sort --version failed" >&2
  exit 2
fi
echo "REFERENCE: kind=$REF_KIND"
echo "LOCALE: LANG=${LANG:-<unset>} LC_ALL=${LC_ALL:-<unset>} LC_NUMERIC=${LC_NUMERIC:-<unset>}"
NATIVE_GNU="/c/Program Files/Git/usr/bin/grep.exe"
if [ -x "$NATIVE_GNU" ]; then
  native_probe=$("$NATIVE_GNU" --version 2>&1 | head -1)
  case "$native_probe" in
    *"signal pipe"*|*"fatal error"*)
      echo "GNU UNVERIFIED: native GNU cannot start at $NATIVE_GNU ($native_probe); WinuxCmd 1.2.1 at $GNU_BIN is the local regression baseline only, not GNU authority."
      ;;
    *)
      echo "REFERENCE: native GNU available at $NATIVE_GNU ($native_probe)"
      ;;
  esac
else
  echo "GNU UNVERIFIED: no native GNU at $NATIVE_GNU; WinuxCmd baseline only."
fi

# sort
cmp_case "sort plain"        sort "$BIN/sort.exe" "$D/w.txt"
cmp_case "sort -u"           sort "$BIN/sort.exe" -u "$D/w.txt"
cmp_case "sort -f"           sort "$BIN/sort.exe" -f "$D/w.txt"
cmp_case "sort -n"           sort "$BIN/sort.exe" -n "$D/n.txt"
cmp_case "sort -rn"          sort "$BIN/sort.exe" -rn "$D/n.txt"
cmp_case "sort -t, -k2"      sort "$BIN/sort.exe" -t, -k2 "$D/c.csv"
cmp_case "sort -t, -k2n"     sort "$BIN/sort.exe" -t, -k2n "$D/c.csv"
cmp_case "sort -c sorted"    sort "$BIN/sort.exe" -c "$D/w.txt"
# Round 47: the global -b whole-line gap (see the sort -b block below for the
# full note) also covers this base fixture; only a real GNU can arbitrate it.
cmp_gnu_only "sort -b"           sort "$BIN/sort.exe" -b "$D/s.txt"
cmp_case "sort -h"           sort "$BIN/sort.exe" -h "$D/n.txt"
cmp_case "sort -g"           sort "$BIN/sort.exe" -g "$D/n.txt"
cmp_case "sort -s"           sort "$BIN/sort.exe" -s -n "$D/n.txt"

# uniq
cmp_case "uniq -c"           uniq "$BIN/uniq.exe" -c "$D/w.txt"
cmp_case "uniq -d"           uniq "$BIN/uniq.exe" -d "$D/w.txt"
cmp_case "uniq -u"           uniq "$BIN/uniq.exe" -u "$D/w.txt"
cmp_case "uniq -i"           uniq "$BIN/uniq.exe" -i "$D/w.txt"
cmp_case "uniq -f1"          uniq "$BIN/uniq.exe" -f1 "$D/kv.txt"
cmp_case "uniq -s1"          uniq "$BIN/uniq.exe" -s1 "$D/w.txt"
cmp_case "uniq -D"           uniq "$BIN/uniq.exe" -D "$D/w.txt"
cmp_case "uniq --group"      uniq "$BIN/uniq.exe" --group "$D/w.txt"

# cut
cmp_case "cut -d, -f1"       cut "$BIN/cut.exe" -d, -f1 "$D/c.csv"
cmp_case "cut -d, -f1,3"     cut "$BIN/cut.exe" -d, -f1,3 "$D/c.csv"
cmp_case "cut -d, -f2-"      cut "$BIN/cut.exe" -d, -f2- "$D/c.csv"
cmp_case "cut -c1-3"         cut "$BIN/cut.exe" -c1-3 "$D/w.txt"
cmp_case "cut -d, -f1 --complement" cut "$BIN/cut.exe" -d, -f1 --complement "$D/c.csv"

# tr
STDIN_FILE="$D/w.txt"; cmp_case "tr a-z A-Z" tr "$BIN/tr.exe" a-z A-Z; STDIN_FILE=""
STDIN_FILE="$D/w.txt"; cmp_case "tr -d a" tr "$BIN/tr.exe" -d a; STDIN_FILE=""
STDIN_FILE="$D/s.txt"; cmp_case "tr -s \n" tr "$BIN/tr.exe" -s "\n"; STDIN_FILE=""

# head/tail
cmp_case "head -n2"          head "$BIN/head.exe" -n2 "$D/m.txt"
cmp_case "head -c4"          head "$BIN/head.exe" -c4 "$D/m.txt"
cmp_case "head -v"           head "$BIN/head.exe" -v "$D/m.txt"
cmp_case "tail -n2"          tail "$BIN/tail.exe" -n2 "$D/m.txt"
cmp_case "tail -c5"          tail "$BIN/tail.exe" -c5 "$D/m.txt"
cmp_case "tail -n +2"        tail "$BIN/tail.exe" -n +2 "$D/m.txt"

# wc
cmp_case "wc"                wc "$BIN/wc.exe" "$D/m.txt"
cmp_case "wc -l"             wc "$BIN/wc.exe" -l "$D/m.txt"
cmp_case "wc -lw"            wc "$BIN/wc.exe" -lw "$D/m.txt"

# misc line tools
cmp_case "tac"               tac "$BIN/tac.exe" "$D/m.txt"
cmp_case "rev"               rev "$BIN/rev.exe" "$D/m.txt"
cmp_case "nl"                nl "$BIN/nl.exe" "$D/m.txt"
cmp_case "fold -w10"         fold "$BIN/fold.exe" -w10 "$D/m.txt"
STDIN_FILE="$D/m.txt"; cmp_case "paste - -" paste "$BIN/paste.exe" - -; STDIN_FILE=""
cmp_case "seq 1 5"           seq "$BIN/seq.exe" 1 5
cmp_case "seq -f %g 3"       seq "$BIN/seq.exe" -f "%g" 3

# sed
cmp_case "sed s/a/A/"        sed "$BIN/sed.exe" "s/a/A/" "$D/m.txt"
cmp_case "sed s/e/E/g"       sed "$BIN/sed.exe" "s/e/E/g" "$D/m.txt"
cmp_case "sed -n 2p"         sed "$BIN/sed.exe" -n "2p" "$D/m.txt"
cmp_case "sed 1d"            sed "$BIN/sed.exe" "1d" "$D/m.txt"
cmp_case "sed 2,4d"          sed "$BIN/sed.exe" "2,4d" "$D/m.txt"
cmp_case "sed y/abc/xyz/"    sed "$BIN/sed.exe" "y/abc/xyz/" "$D/m.txt"

# grep
cmp_case "grep t"            grep "$BIN/grep.exe" "t" "$D/m.txt"
cmp_case "grep -c"           grep "$BIN/grep.exe" -c "e" "$D/m.txt"
cmp_case "grep -v"           grep "$BIN/grep.exe" -v "e" "$D/m.txt"
cmp_case "grep -in"          grep "$BIN/grep.exe" -in "ONE" "$D/m.txt"
cmp_case "grep -n"           grep "$BIN/grep.exe" -n "o" "$D/m.txt"

# ---- Round 46: grep / numfmt coverage --------------------------------------
# Reference is /usr/bin (WinuxCmd 1.2.1 in this environment), not GNU. Native
# GNU reference binaries cannot start here ("couldn't create signal pipe,
# Win32 error 5"); these cases are local regression evidence only and are NOT
# claims of GNU equivalence.
printf 'alpha\nalpha beta\nbeta alpha\nxalpha\n' > "$D/r46-x.txt"
printf 'cat\ndog\n' > "$D/r46-alt.txt"
printf 'cat\ncattle\nscatter\n' > "$D/r46-word.txt"
printf 'one\nalpha\ntwo\nthree\nfour\nalpha\nfive\n' > "$D/r46-ctx.txt"
printf 'aXaXa\n' > "$D/r46-multi.txt"
mkdir -p "$D/r46-tree/inc" "$D/r46-tree/exc"
printf 'hit\n' > "$D/r46-tree/inc/a.txt"
printf 'hit\n' > "$D/r46-tree/exc/b.txt"
printf 'h1,h2,h3\n1,,1024\n2,,2048\n' > "$D/r46-csv.csv"
printf 'h1,h2\n1,1024\n3,2048\n' > "$D/r46-csv-clean.csv"
printf '1025\n-1025\n1024.5\n-1024.5\n' > "$D/r46-round.txt"

cmp_case "grep46 -x whole line"       grep "$BIN/grep.exe" -x alpha "$D/r46-x.txt"
cmp_case "grep46 -o multiple matches" grep "$BIN/grep.exe" -o a "$D/r46-multi.txt"
# -q hit/miss: stdout must be empty; exit code asserted by cmp_case (0 vs 1).
cmp_case "grep46 -q hit"              grep "$BIN/grep.exe" -q alpha "$D/r46-x.txt"
cmp_case "grep46 -q miss"             grep "$BIN/grep.exe" -q zzz "$D/r46-x.txt"
cmp_case "grep46 -E alternation"      grep "$BIN/grep.exe" -E 'cat|dog' "$D/r46-alt.txt"
cmp_case "grep46 -w whole word"       grep "$BIN/grep.exe" -w cat "$D/r46-word.txt"
cmp_case "grep46 -H single file"      grep "$BIN/grep.exe" -H alpha "$D/r46-x.txt"
cmp_case "grep46 -A context"          grep "$BIN/grep.exe" -A1 alpha "$D/r46-ctx.txt"
cmp_case "grep46 -B context"          grep "$BIN/grep.exe" -B1 alpha "$D/r46-ctx.txt"
cmp_case "grep46 -n -C contexts"      grep "$BIN/grep.exe" -n -C1 alpha "$D/r46-ctx.txt"
NORMALIZE_PATH_SEP=1 cmp_case "grep46 -r --exclude-dir" grep "$BIN/grep.exe" -r --exclude-dir=exc hit "$D/r46-tree"

# numfmt: feed from stdin (file-input behaviour differs in WinuxCmd 1.2.1 and
# is outside this round's CSV scope). Bytes, including padding spaces, are
# compared verbatim by cmp_case; exit codes are compared too. Reference is
# WinuxCmd 1.2.1 here, NOT GNU: these are deliberately recorded as EXPECTED
# differences where WinuxCmd and RuxCmd disagree. Do not change RuxCmd to
# match WinuxCmd without a GNU measurement plus a failing Rust test.
STDIN_FILE="$D/r46-csv.csv"; known_diff "numfmt46 csv header/trailing delims (WinuxCmd known diff)" numfmt "$BIN/numfmt.exe" -d, --field=2 --header=1 --from=auto --to=si; STDIN_FILE=""
STDIN_FILE="$D/r46-csv-clean.csv"; cmp_case "numfmt46 csv clean" numfmt "$BIN/numfmt.exe" -d, --field=2 --header=1 --from=auto --to=si; STDIN_FILE=""
STDIN_FILE="$D/n.txt"; cmp_case "numfmt46 units+suffix" numfmt "$BIN/numfmt.exe" --from-unit=1024 --to-unit=512 --suffix=B; STDIN_FILE=""
# Known WinuxCmd differences: WinuxCmd keeps one fractional digit on decimal
# conversion and its padding is the reverse of RuxCmd's GNU-8.32 behaviour.
# RuxCmd's numbers/padding match GNU 8.32 semantics; WinuxCmd is wrong here.
STDIN_FILE="$D/r46-round.txt"; known_diff "numfmt46 round up (WinuxCmd known diff)" numfmt "$BIN/numfmt.exe" --round=up --to-unit=1000 --suffix=B; STDIN_FILE=""
STDIN_FILE="$D/r46-round.txt"; known_diff "numfmt46 round down (WinuxCmd known diff)" numfmt "$BIN/numfmt.exe" --round=down --to-unit=1000 --suffix=B; STDIN_FILE=""
STDIN_FILE="$D/n.txt"; known_diff "numfmt46 padding + (WinuxCmd known diff)" numfmt "$BIN/numfmt.exe" --padding=8; STDIN_FILE=""
STDIN_FILE="$D/n.txt"; known_diff "numfmt46 padding - (WinuxCmd known diff)" numfmt "$BIN/numfmt.exe" --padding=-8; STDIN_FILE=""
# Locale diagnostic only: record LC_ALL/version; do NOT treat WinuxCmd output
# as a GNU conclusion. The case still compares local regression behaviour.
STDIN_FILE="$D/n.txt"; LC_ALL=C cmp_case "numfmt46 grouping LC_ALL=C" numfmt "$BIN/numfmt.exe" --grouping; STDIN_FILE=""

# ---- extended coverage (round 44) ------------------------------------------

printf 'a 1\nb 2\na 3\nc 4\n' > "$D/j1.txt"
printf 'a X\nb Y\ne Z\n' > "$D/j2.txt"
printf 'k1,a\nk2,b\nk1,c\n' > "$D/c1.csv"
printf 'l 1\nl 2\nl 3\nl 4\n' > "$D/rep.txt"
printf 'hello world\nfoo bar\n' > "$D/txt.txt"
printf 'a\nb\nc\nd\ne\nf\n' > "$D/six.txt"
printf 'alpha beta gamma\ndelta epsilon\n' > "$D/two.txt"
printf '  one\n    two\n  three\n' > "$D/ind.txt"

# join
cmp_case "join basic"        join "$BIN/join.exe" "$D/j1.txt" "$D/j2.txt"
cmp_case "join -1 1 -2 1"    join "$BIN/join.exe" -1 1 -2 1 "$D/j1.txt" "$D/j2.txt"
cmp_case "join -a 1"         join "$BIN/join.exe" -a1 "$D/j1.txt" "$D/j2.txt"
cmp_case "join -o"           join "$BIN/join.exe" -o 1.1,2.2 "$D/j1.txt" "$D/j2.txt"

# od
cmp_case "od -c"             od "$BIN/od.exe" -c "$D/six.txt"
cmp_case "od -An -tx1"       od "$BIN/od.exe" -An -tx1 "$D/six.txt"
cmp_case "od -b"             od "$BIN/od.exe" -b "$D/six.txt"

# fmt
cmp_case "fmt -w 20"         fmt "$BIN/fmt.exe" -w 20 "$D/two.txt"
cmp_case "fmt -s -w 15"      fmt "$BIN/fmt.exe" -s -w 15 "$D/two.txt"

# expand / unexpand
cmp_case "expand -t 4"       expand "$BIN/expand.exe" -t 4 "$D/ind.txt"
cmp_case "unexpand -t 4"     unexpand "$BIN/unexpand.exe" -t 4 "$D/ind.txt"

# basename / dirname
cmp_case "basename"          basename "$BIN/basename.exe" "a/b/c.txt"
cmp_case "basename -s .txt"  basename "$BIN/basename.exe" -s .txt "a/b/c.txt"
cmp_case "dirname"           dirname "$BIN/dirname.exe" "a/b/c.txt"

# expr
cmp_case "expr index"        expr "$BIN/expr.exe" index "hello" "lo"
cmp_case "expr substr"       expr "$BIN/expr.exe" substr "hello" 2 3
cmp_case "expr arithmetic"   expr "$BIN/expr.exe" 3 "*" 4

# factor / numfmt
cmp_case "factor"            factor "$BIN/factor.exe" 60
cmp_case "numfmt"            numfmt "$BIN/numfmt.exe" 1234567
cmp_case "numfmt --to=iec"   numfmt "$BIN/numfmt.exe" --to=iec 1234567

# shuf with deterministic source
cmp_self "shuf -n 2 deterministic" "$BIN/shuf.exe" -n 2 --random-source="$D/six.txt" "$D/six.txt"

# split (outputs verified via combined content)
cmp_sh "split -l 2" 'cd "$TDIR" && rm -f gsp_* && "$GNU_BIN/split" -l 2 "$TDIR/six.txt" gsp_ && cat gsp_* && rm -f gsp_*' 'cd "$TDIR" && rm -f rsp_* && "$R/split.exe" -l 2 -o "$TDIR/rsp_" "$TDIR/six.txt" && cat rsp_* && rm -f rsp_*'
cmp_sh "split -n 3" 'cd "$TDIR" && rm -f gsn_* && "$GNU_BIN/split" -n 3 "$TDIR/six.txt" gsn_ && cat gsn_* && rm -f gsn_*' 'cd "$TDIR" && rm -f rsn_* && "$R/split.exe" -n 3 -o "$TDIR/rsn_" "$TDIR/six.txt" && cat rsn_* && rm -f rsn_*'

# base64
cmp_case "base64"            base64 "$BIN/base64.exe" "$D/six.txt"
cmp_sh "base64 -d" '"$GNU_BIN/base64" "$TDIR/six.txt" | "$GNU_BIN/base64" -d' '"$R/base64.exe" "$TDIR/six.txt" | "$R/base64.exe" -d'

# md5sum
cmp_case "md5sum -t"          md5sum "$BIN/md5sum.exe" -t "$D/six.txt"

# comm
cmp_case "comm two files"    comm "$BIN/comm.exe" "$D/six.txt" "$D/rep.txt" 2>/dev/null || true

# strings
cmp_case "strings"           strings "$BIN/strings.exe" "$D/txt.txt"

# tsort
cmp_sh "tsort" 'printf "a b\nb c\n" | "$GNU_BIN/tsort"' 'printf "a b\nb c\n" | "$R/tsort.exe"'

# pr (subset): compare pagination content without page-banner layout.
printf 'L01\nL02\nL03\nL04\nL05\nL06\nL07\nL08\nL09\nL10\nL11\nL12\nL13\nL14\nL15\nL16\nL17\nL18\nL19\n' > "$D/pr.txt"
NORMALIZE_PR=1
cmp_case "pr -h H"           pr "$BIN/pr.exe" -h HEADER "$D/pr.txt"
NORMALIZE_PR=0


# extra sort depth (post round-43 features)
cmp_case "sort -k2.3"        sort "$BIN/sort.exe" -t, -k2.3 "$D/c1.csv"
STDIN_FILE=""
printf 'Jan\nMar\nFeb\n' > "$D/months.txt"
cmp_case "sort -M"           sort "$BIN/sort.exe" -M "$D/months.txt"

# extra uniq / sed / cut depth
cmp_case "uniq -w2"          uniq "$BIN/uniq.exe" -w2 "$D/rep.txt"
cmp_case "sed a-appends"     sed "$BIN/sed.exe" "2a appended" "$D/six.txt"
cmp_case "sed i-inserts"     sed "$BIN/sed.exe" "2i inserted" "$D/six.txt"
cmp_case "sed c-changes"     sed "$BIN/sed.exe" "2c changed" "$D/six.txt"
cmp_case "sed addr step"     sed "$BIN/sed.exe" "1~2d" "$D/six.txt"
cmp_case "sed addr +N"       sed "$BIN/sed.exe" "2,+1d" "$D/six.txt"
cmp_case "sed neg addr!"     sed "$BIN/sed.exe" "2!d" "$D/six.txt"
cmp_case "cut multiple r"    cut "$BIN/cut.exe" -d, -f2-3 "$D/c1.csv"

# Round 45: declared-but-untested option cases (route A).
printf 'a\0a\0b\0c\0' > "$D/nulrec"
printf 'short\nmedium line\nx\n' > "$D/wide.txt"
printf 'apple\nBanana\ncherry\n' > "$D/mixed.txt"
printf 'a\tb\tc\nx\ty\tz\n' > "$D/tabbed.txt"
printf 'a,b,c\nx,y,z\n' > "$D/commas.csv"
printf 'x,y\0x,z\0\0q,r\0' > "$D/nulcsv"
printf 'aa\naa\nbb\ncc\n' > "$D/dups.txt"
printf 'x,y\nx,y\nq\n' > "$D/dup.csv"
printf 'a\nb\nc\n' > "$D/f1.txt"
printf 'b\nc\nd\n' > "$D/f2.txt"
python -c "import sys; sys.stdout.buffer.write(bytes(range(0,24)))" > "$D/bytes.bin"

# sort (6)
printf 'a\nb\nc\n' > "$D/sorted.txt"
printf 'b\na\nc\n' > "$D/unsorted.txt"
cmp_case "r45 sort -C sorted"  sort "$BIN/sort.exe" -C "$D/sorted.txt"
cmp_case "r45 sort -C unsorted" sort "$BIN/sort.exe" -C "$D/unsorted.txt"
cmp_case_bytes "r45 sort -C -z"  sort "$BIN/sort.exe" -C -z "$D/nulrec"
cmp_case_bytes "r45 sort -z"     sort "$BIN/sort.exe" -z "$D/nulrec"
cmp_case_bytes "r45 sort -z -u"  sort "$BIN/sort.exe" -z -u "$D/nulrec"
cmp_case "r45 sort -u"         sort "$BIN/sort.exe" -u "$D/dups.txt"

# cut (6)
cmp_case "r45 cut -b2-3"       cut "$BIN/cut.exe" -b2-3 "$D/wide.txt"
cmp_case "r45 cut -f2 -d,"     cut "$BIN/cut.exe" -f2 -d, "$D/commas.csv"
cmp_case "r45 cut out-delim"   cut "$BIN/cut.exe" -f1,3 -d, --output-delimiter=: "$D/commas.csv"
cmp_case_bytes "r45 cut -z -b2-3" cut "$BIN/cut.exe" -z -b2-3 "$D/nulrec"
cmp_case "r45 cut -s -f1"      cut "$BIN/cut.exe" -s -f1 "$D/wide.txt"
cmp_case_bytes "r45 cut -z out-delim" cut "$BIN/cut.exe" -z -f1,3 -d, --output-delimiter=: "$D/nulcsv"

# head / tail (6)
cmp_case "r45 head -q -n2"     head "$BIN/head.exe" -q -n2 "$D/f1.txt" "$D/f2.txt"
cmp_case_bytes "r45 head -z -n2" head "$BIN/head.exe" -z -n2 "$D/nulrec"
cmp_case "r45 head -q -c5"     head "$BIN/head.exe" -q -c5 "$D/f1.txt" "$D/f2.txt"
cmp_case "r45 tail -q -n2"     tail "$BIN/tail.exe" -q -n2 "$D/f1.txt" "$D/f2.txt"
cmp_case_bytes "r45 tail -z -n2" tail "$BIN/tail.exe" -z -n2 "$D/nulrec"
cmp_case "r45 tail -q -c5"     tail "$BIN/tail.exe" -q -c5 "$D/f1.txt" "$D/f2.txt"

# wc / uniq (5)
cmp_case "r45 wc -c"           wc "$BIN/wc.exe" -c "$D/w.txt"
cmp_case "r45 wc -m"           wc "$BIN/wc.exe" -m "$D/mixed.txt"
cmp_case "r45 wc -L"           wc "$BIN/wc.exe" -L "$D/wide.txt"
cmp_case_bytes "r45 uniq -z"    uniq "$BIN/uniq.exe" -z "$D/nulrec"
cmp_case_bytes "r45 uniq -z -c" uniq "$BIN/uniq.exe" -z -c "$D/nulrec"

# od (6)
cmp_case "r45 od -j -N"        od "$BIN/od.exe" -An -j4 -N8 -tx1 "$D/bytes.bin"
cmp_case "r45 od -w4"          od "$BIN/od.exe" -An -w4 -tx1 "$D/bytes.bin"
cmp_case "r45 od -td1"         od "$BIN/od.exe" -An -td1 "$D/bytes.bin"
cmp_case "r45 od -to2"         od "$BIN/od.exe" -An -to2 "$D/bytes.bin"
cmp_case "r45 od -tx2"         od "$BIN/od.exe" -An -tx2 "$D/bytes.bin"
cmp_case "r45 od -c -w8"       od "$BIN/od.exe" -An -c -w8 "$D/wide.txt"

# comm (4)
cmp_case "r45 comm -1 -2"      comm "$BIN/comm.exe" -1 -2 "$D/f1.txt" "$D/f2.txt"
cmp_case "r45 comm -3"         comm "$BIN/comm.exe" -3 "$D/f1.txt" "$D/f2.txt"
cmp_case "r45 comm --total"    comm "$BIN/comm.exe" --total "$D/f1.txt" "$D/f2.txt"
cmp_case_bytes "r45 comm -z"    comm "$BIN/comm.exe" -z "$D/nulrec" "$D/dups.txt"

# join non-gap (4); --nocheck-order is Task 2
printf 'a,b\nb,c\n' > "$D/jt1.txt"
printf 'b,x\nc,y\n' > "$D/jt2.txt"
cmp_case "r45 join -t,"        join "$BIN/join.exe" -t, "$D/jt1.txt" "$D/jt2.txt"
cmp_case "r45 join -v1"        join "$BIN/join.exe" -v1 "$D/f1.txt" "$D/f2.txt"
cmp_case "r45 join -a1"        join "$BIN/join.exe" -a1 "$D/f1.txt" "$D/f2.txt"
cmp_case "r45 join -a2"        join "$BIN/join.exe" -a2 "$D/f1.txt" "$D/f2.txt"
cmp_case "r45 join --nocheck-order" join "$BIN/join.exe" --nocheck-order "$D/f1.txt" "$D/f2.txt"

# sort -b (re-verified against GNU coreutils 8.32 after v0.5.24 had dropped the
# whole-line behavior): a global -b skips leading blanks on the default
# whole-line key as well as on explicit keys, and never reaches the
# last-resort whole-line comparison.
# Round 47: WinuxCmd 1.2.1 does NOT apply -b to the whole-line key (it keeps
# '  lead' ahead of 'end', reports '  b','a' as ordered, and does not
# dedupe '  a'/'a'). RuxCmd follows GNU 8.32 here. The local reference
# therefore cannot arbitrate these; only a real GNU can (cmp_gnu_only).
printf '  b\na\n' > "$D/b1.txt"
printf '  a\na\n' > "$D/b2.txt"
printf 'a a\n  a z\n' > "$D/btie.txt"
printf '\ta\n  b\n\t\tc\n' > "$D/btab.txt"
printf '  B\na\n' > "$D/bfold.txt"
cmp_gnu_only "sort -b tabs"                sort "$BIN/sort.exe" -b "$D/btab.txt"
cmp_gnu_only "sort -br"                    sort "$BIN/sort.exe" -b -r "$D/s.txt"
cmp_gnu_only "sort -bf"                    sort "$BIN/sort.exe" -b -f "$D/bfold.txt"
cmp_gnu_only "sort -k1,1 -b raw tie-break" sort "$BIN/sort.exe" -k1,1 -b "$D/btie.txt"
cmp_gnu_only "sort -c -b disorder"         sort "$BIN/sort.exe" -c -b "$D/b1.txt"
cmp_gnu_only "sort -u -b"                  sort "$BIN/sort.exe" -u -b "$D/b2.txt"

# GNU re-verification (2026-12-05): sed 4.9 script parsing, join 8.32 option
# handling and input order check, sort -g/-M. The expected output of every
# case below was taken from the genuine GNU binaries first.
cat > "$D/sed-block.sed" <<'EOF'
2a\
appended
# comment
s/o/0/g
EOF
cat > "$D/sed-quiet.sed" <<'EOF'
#n
2,3p
EOF
cat > "$D/sed-bad.sed" <<'EOF'
# fine
k
EOF
cmp_case "sed -f text block and comment" sed "$BIN/sed.exe" -f "$D/sed-block.sed" "$D/m.txt"
cmp_case "sed -n -f text block"          sed "$BIN/sed.exe" -n -f "$D/sed-block.sed" "$D/m.txt"
cmp_case "sed -f #n quiets"              sed "$BIN/sed.exe" -f "$D/sed-quiet.sed" "$D/m.txt"
cmp_case "sed -e -e order"               sed "$BIN/sed.exe" -e 's/o/0/' -e 's/0/o/' "$D/m.txt"
cmp_case "sed 0,/re/"                    sed "$BIN/sed.exe" '0,/tw/s/e/E/' "$D/m.txt"
# C class (Round 47): semantic disagreement. RuxCmd treats 1~0 as 1 (a
# deliberate change, crates/sed/tests/gnu_scripts.rs:722); WinuxCmd rejects
# it as "invalid step address". Only GNU can arbitrate, so this stays a
# real cmp_case and stays RED until a GNU reference runs it.
cmp_case "sed 1~0"                       sed "$BIN/sed.exe" '1~0p' "$D/m.txt"
cmp_case "sed \$d over two files"        sed "$BIN/sed.exe" '$d' "$D/f1.txt" "$D/f2.txt"
cmp_case "sed -s \$d per file"           sed "$BIN/sed.exe" -s '$d' "$D/f1.txt" "$D/f2.txt"
# B class (Round 47): GNU 4.9 diagnostic wording ("sed: -e expression #1,
# char N: ..."). WinuxCmd prints a different wording; a wording difference
# against a non-GNU reference is not evidence, so these need a real GNU.
cmp_gnu_only "sed junk after command"        sed "$BIN/sed.exe" 'pd' "$D/m.txt"
cmp_gnu_only "sed text command without text" sed "$BIN/sed.exe" 'a' "$D/m.txt"
cmp_gnu_only "sed comment with address"      sed "$BIN/sed.exe" '1#x' "$D/m.txt"
cmp_gnu_only "sed s flag repeated"           sed "$BIN/sed.exe" 's/o/0/pp' "$D/m.txt"
cmp_gnu_only "sed s number 0"                sed "$BIN/sed.exe" 's/o/0/0' "$D/m.txt"
cmp_gnu_only "sed -f error names the file"   sed "$BIN/sed.exe" -f "$D/sed-bad.sed" "$D/m.txt"
cmp_case "sed v"                         sed "$BIN/sed.exe" 'v' "$D/m.txt"
cmp_gnu_only "sed v newer"                   sed "$BIN/sed.exe" 'v 5.0' "$D/m.txt"
cmp_case "sed unreadable input"          sed "$BIN/sed.exe" 'p' "$D/nope.txt" "$D/m.txt"

printf 'b 1\nc 2\na 3\n' > "$D/u1.txt"
printf 'a x\nb y\n' > "$D/u2.txt"
cmp_case "join -v 1"                     join "$BIN/join.exe" -v 1 "$D/j1.txt" "$D/j2.txt"
cmp_case "join -a1 -a2"                  join "$BIN/join.exe" -a1 -a2 "$D/j1.txt" "$D/j2.txt"
cmp_case "join -o auto"                  join "$BIN/join.exe" -o auto "$D/j1.txt" "$D/j2.txt"
cmp_case "join -a1 -a2 -o -e"            join "$BIN/join.exe" -a1 -a2 -o 0,1.2,2.2 -e X "$D/j1.txt" "$D/j2.txt"
cmp_case "join -t, -j 2"                 join "$BIN/join.exe" -t, -j 2 "$D/jt1.txt" "$D/jt2.txt"
cmp_case "join unsorted -a1"             join "$BIN/join.exe" -a1 "$D/u1.txt" "$D/u2.txt"
cmp_case "join unsorted --check-order"   join "$BIN/join.exe" --check-order "$D/u1.txt" "$D/u2.txt"
cmp_case "join unsorted --nocheck-order" join "$BIN/join.exe" --nocheck-order -a1 "$D/u1.txt" "$D/u2.txt"
# B class (Round 47): GNU 8.32 quotes the offending argument ('3' in a C
# locale, curly quotes in UTF-8) and WinuxCmd does not. RuxCmd emits curly
# quotes on both sides in every locale (known B-class gap, not fixed in
# Round 47). Wording/quote differences need a real GNU to arbitrate.
cmp_gnu_only "join -a 3"                     join "$BIN/join.exe" -a 3 "$D/j1.txt" "$D/j2.txt"
cmp_gnu_only "join -o 3.1"                   join "$BIN/join.exe" -o 3.1 "$D/j1.txt" "$D/j2.txt"
cmp_gnu_only "join -t ,,"                    join "$BIN/join.exe" -t ,, "$D/j1.txt" "$D/j2.txt"
cmp_gnu_only "join one operand"              join "$BIN/join.exe" "$D/j1.txt"
cmp_gnu_only "join missing file"             join "$BIN/join.exe" "$D/j1.txt" "$D/nope.txt"

printf '5\nabc\n-3\n' > "$D/gnan.txt"
printf '1abc\n0.9\n 2\n1e\n' > "$D/gprefix.txt"
cmp_case "sort -g non-numbers first"     sort "$BIN/sort.exe" -g "$D/gnan.txt"
cmp_case "sort -g numeric prefix"        sort "$BIN/sort.exe" -g "$D/gprefix.txt"
# C class (Round 47): semantic disagreement. RuxCmd rejects -M with -n/-g
# ("options '-Mn' are incompatible", exit 2); WinuxCmd accepts the pair.
# crates/sort/tests/month_and_char_keys.rs:78-83 pins RuxCmd's behavior.
# Only GNU can arbitrate; stays a real cmp_case and stays RED.
cmp_case "sort -M -n"                    sort "$BIN/sort.exe" -M -n "$D/n.txt"
cmp_case "sort -g -M"                    sort "$BIN/sort.exe" -g -M "$D/n.txt"

finish
