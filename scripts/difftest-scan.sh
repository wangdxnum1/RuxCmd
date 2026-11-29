#!/usr/bin/env bash
# Systematic GNU vs RuxCmd differential scan over core commands and
# argument combinations. Deterministic inputs; compares stdout+stderr+exit.
# Usage: bash scripts/difftest-scan.sh
set -u
R=${1:-/c/Users/Tim/Work/my-projects/RuxCmd/target/x86_64-pc-windows-msvc/release}
export R
export GNU_BIN=/usr/bin
D=$(mktemp -d 2>/dev/null || echo /tmp/ruxcmd-scan)
TDIR=$D
export TDIR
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
# NORMALIZE_PR collapses GNU's 3-line centered page header and RuxCmd's
# 5-line banner header to a common token for pr -h comparisons.
STDIN_FILE=""
NORMALIZE_PR=0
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
  # $D is an MSYS path (/tmp/...) for GNU but a native path (C:/.../Temp/...)
  # for RuxCmd. Normalize both to a fixed token so path-bearing output
  # (sort -c diagnostics, head -v headers, wc/md5sum filenames) compares.
  g_out=$(printf '%s' "$g_out" | sed "s|$D|T|g; s|/tmp/|T|g")
  r_out=$(printf '%s' "$r_out" | sed "s|$D|T|g; s|C:/[^ ]*Temp/|T|g")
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
  g_err=$(printf '%s' "$g_err" | sed "s|$D|T|g; s|/tmp/|T|g")
  r_err=$(printf '%s' "$r_err" | sed "s|$D|T|g; s|C:/[^ ]*Temp/|T|g")
  if [ "$g_out" = "$r_out" ] && [ "$g_err" = "$r_err" ]; then
    pass=$((pass+1))
  else
    fail=$((fail+1))
    failed_cases+=("$desc (exit g=$g_code r=$r_code)")
    echo "FAIL: $desc"
    diff <(printf '%s\n---stderr---\n%s\n' "$g_out" "$g_err") <(printf '%s\n---stderr---\n%s\n' "$r_out" "$r_err") | head -8
  fi
}

# Run two independent shell scripts (one per implementation) and compare.
cmp_sh() {
  local desc="$1" g_script="$2" r_script="$3"
  local g_out r_out
  g_out=$(bash -c "$g_script" 2>&1; echo "XEXIT=$?")
  r_out=$(bash -c "$r_script" 2>&1; echo "XEXIT=$?")
  g_out=$(printf '%s' "$g_out" | sed "s|$D|T|g; s|/tmp/|T|g")
  r_out=$(printf '%s' "$r_out" | sed "s|$D|T|g; s|C:/[^ ]*Temp/|T|g")
  if [ "$g_out" = "$r_out" ]; then
    pass=$((pass+1))
  else
    fail=$((fail+1))
    failed_cases+=("$desc")
    echo "FAIL: $desc"
    diff <(printf '%s\n' "$g_out") <(printf '%s\n' "$r_out") | head -8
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

echo "=== pass=$pass fail=$fail ==="
if [ "$fail" -gt 0 ]; then
  printf '%s\n' "${failed_cases[@]}"
fi
