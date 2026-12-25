# Watch examples

These are recommendations. Nothing registers them, and no project has to use any of them. Take one when its slow place would cost you, change its limit, or write your own.

Each script prints one line past its limit and nothing otherwise. Each takes the limit as its first argument and runs on macOS and Linux. Run one by hand first, from the project's folder, and set a limit that stays silent on a good day. Then register it: `bf watch` runs a registered command from the project's folder at each look, and each line it prints is a slow place. `bf hooks list` shows what is registered and `bf hooks remove` takes it off. For what numbers cannot show, register a text with `bf hooks add watch --reminder ".."`.

## A trunk that stands still

Try it: `sh .claude/skills/ways-to-build/scripts/trunk-still.sh 30 main`

Register it: `bf hooks add watch --command "sh .claude/skills/ways-to-build/scripts/trunk-still.sh 30 main"`

- Helps when many workers land on one branch and a stop there means that something broke or everybody waits.
- Costs a false alarm in a quiet hour or a long last check.

## A check queued behind another

Try it: `sh .claude/skills/ways-to-build/scripts/check-queued.sh 1 "cargo test"`

Register it: `bf hooks add watch --command 'sh .claude/skills/ways-to-build/scripts/check-queued.sh 1 "cargo test"'`

- Helps when two heavy runs on one machine slow each other or one waits for the other's lock. Name the command of your own check.
- Costs a false alarm for a tool that starts several processes under one name, so raise the limit for it.

## A worker with no commit for an hour

Try it: `sh .claude/skills/ways-to-build/scripts/quiet-worker.sh 60`

Register it: `bf hooks add watch --command "sh .claude/skills/ways-to-build/scripts/quiet-worker.sh 60"`

- Helps when workers have working copies of their own and one of them is stuck and says nothing.
- Costs a look at a worker who is reading or waiting for a long run. It sees no worker on another machine.

## A processor loaded several times over

Try it: `sh .claude/skills/ways-to-build/scripts/load-high.sh 3`

Register it: `bf hooks add watch --command "sh .claude/skills/ways-to-build/scripts/load-high.sh 3"`

- Helps when agents start more builds than the machine carries, and everything gets slow at once.
- Costs a false alarm in a short burst.

## A disk that shrinks fast

Try it: `sh .claude/skills/ways-to-build/scripts/disk-shrinks.sh 2000`

Register it: `bf hooks add watch --command "sh .claude/skills/ways-to-build/scripts/disk-shrinks.sh 2000"`

- Helps when each worker makes build folders of its own and a full disk would stop them all.
- Costs one small file in the temporary folder. The limit is for the time between two looks, so it depends on how often you look.

This list is open. A project may add the slow places it has seen.
