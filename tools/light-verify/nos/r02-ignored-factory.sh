#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# R-10 (not a no): a project whose git ignores the factory's folder, as when the factory is kept private. The
# verification and the final gate work there as anywhere, from a clean checkout that holds no factory.
begin r02-ignored-factory

IGNORE_FACTORY=1
new_scratch_project
reach_design_approved

step "a verification by someone else, in a clean checkout that holds no factory"
do_verification
expect_ok "R-10: the verification is recorded"
bf_gate_open final-1 final
expect_ok "R-10: the final gate opens"

summary
