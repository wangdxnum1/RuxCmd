# Behavior-difference reports → difftest cases

A behavior difference is only actionable when it can be reproduced as a `cmp_case` in `scripts/difftest-scan.sh`. The **Behavior difference** issue template collects exactly the fields needed to write that case:

- **Environment** — pins the reference tool (`--version`) so "GNU" is unambiguous. The scan classifies the reference into `REF_KIND=gnu|winux`: a `winux` reference cannot arbitrate the cases that need real GNU.
- **Command + exact invocation and input** — becomes the case's command line and fixture.
- **RuxCmd result / GNU result (stdout, stderr, exit code, file effects)** — becomes the expected/actual assertion, including `cmp_gnu_only` when only a real GNU reference can arbitrate.
- **Category** — hints whether this is output formatting, option parsing, filesystem effect, or locale/quoting, which decides where the case lands in the scan.

## Triage flow

1. Reproduce the report locally with the pinned reference. If the reference is WinuxCmd and the case needs real GNU, mark the candidate `needs-gnu-reference`.
2. Reduce the input to the smallest case that still differs.
3. Add a `cmp_case` (or `cmp_gnu_only`) to `scripts/difftest-scan.sh` with a case ID derived from the issue number.
4. Run the scan; confirm it fails on the reported version and passes once fixed. A difference that does not reproduce on the pinned reference is not a regression case.
5. Close the loop by linking the issue in the case comment and the case ID in the issue.

This keeps feedback from drifting into vague "compatibility" claims: every accepted report has a machine-checkable case, and `difftest` in CI prevents it from coming back.
