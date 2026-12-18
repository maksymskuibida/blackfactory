# cold-build

`run.sh` measures, in a `git clone --local` under a temporary folder, the clone itself, a cold debug
test build, a cold release test build and a no-op rebuild (`cargo nextest archive`, timed with
`/usr/bin/time -l`). Each step reports the size of the copy and of its build folder (`du`), the free
disk of the volume holding the nearest `.bf/work` folder above the repository (`df`, or `--work-dir`),
and the load average before and after. The archives are written outside the clone, so they do not
count in its size. It prints one table, names the toolchain that ran next to the pinned one, and
removes the clone. It stops with a message, before any build, when no `.bf/work` folder exists.
`--dry-run` prints the steps and paths only.
