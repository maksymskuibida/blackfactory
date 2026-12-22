#!/bin/sh
# Kept as a stub. An earlier engine wired this script to the Stop hook, and a session started before the engine
# was rebuilt still calls it from its loaded settings. It does nothing and exits 0, so that session sees no hook error.
cat >/dev/null 2>&1
exit 0
