#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# N-3: the final gate needs a design gate that was approved before. Repair: open and approve one.
begin n03-final-needs-design-gate

new_scratch_project
write_records
git_commit_all "records and code"
do_verification
expect_ok "set-up: a passing verification exists, and no design gate was approved"

step "N-3: open the final gate with no approved design gate"
bf_gate_open final-1 final
expect_refusal "N-3"
expect_out 'design' "N-3 the refusal names the missing design gate"
# A look gate is not a design gate.
approve_gate look-1 look "Yes, this working piece looks right."
bf_gate_open final-1 final
expect_refusal "N-3 after a look gate only"

step "repair: open and approve a design gate"
approve_gate design-1 design "Yes, the design is right, approved."
bf_gate_open final-1 final
expect_ok "N-3 repaired: the final gate opens (the verification is still current)"

summary
