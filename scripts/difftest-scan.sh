#!/usr/bin/env bash
# Systematic GNU vs RuxCmd differential scan over core commands and
# argument combinations. Deterministic inputs; compares stdout+stderr+exit.
# Usage: bash scripts/difftest-scan.sh
set -u
R=/c/Users/Tim/Work/my-projects/RuxCmd/target/x86_64-pc-windows-msvc/release
D=$(mktemp -d 2>/dev/null || echo /tmp/ruxcmd-scan)
mkdir -p "$D"
fail=0
pass=0
failed_cases=()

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
STDIN_FILE=""
cmp_case() {
  local desc="$1"; shift
  local gnu_cmd="$1"; shift   # name of GNU binary
  local rux="$1"; shift       # path of RuxCmd binary
  local g_out r_out g_err r_err g_code r_code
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
  g_out=$(printf '%s' "$g_out" | sed 's|/tmp/|T|g')
  r_out=$(printf '%s' "$r_out" | sed 's|C:/[^ ]*Temp/|T|g')
  g_err=$(printf '%s' "$g_err" | sed 's|/tmp/|T|g')
  r_err=$(printf '%s' "$r_err" | sed 's|C:/[^ ]*Temp/|T|g')
  if [ "$g_out" = "$r_out" ] && [ "$g_err" = "$r_err" ]; then
    pass=$((pass+1))
  else
    fail=$((fail+1))
    failed_cases+=("$desc (exit g=$g_code r=$r_code)")
    echo "FAIL: $desc"
    diff <(printf '%s\n---stderr---\n%s\n' "$g_out" "$g_err") <(printf '%s\n---stderr---\n%s\n' "$r_out" "$r_err") | head -8
  fi
}

BIN=$R

# sort
cmp_case "sort plain"        sort "$BIN/sort.exe" "$D/w.txt"
cmp_case "sort -u"           sort "$BIN/sort.exe" -u "$D/w.txt"
cmp_case "sort -f"           sort "$BIN/sort.exe" -f "$D/w.txt"
cmp_case "sort -n"           sort "$BIN/sort.exe" -n "$D/n.txt"
cmp_case "sort -rn"          sort "$BIN/sort.exe" -rn "$D/n.txt"
cmp_case "sort -t, -k2"      sort "$BIN/sort.exe" -t, -k2 "$D/c.csv"
cmp_case "sort -t, -k2n"     sort "$BIN/sort.exe" -t, -k2n "$D/c.csv"
cmp_case "sort -c sorted"    sort "$BIN/sort.exe" -c "$D/w.txt"
cmp_case "sort -b"           sort "$BIN/sort.exe" -b "$D/s.txt"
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

echo "=== pass=$pass fail=$fail ==="
if [ "$fail" -gt 0 ]; then
  printf '%s\n' "${failed_cases[@]}"
fi
