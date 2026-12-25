// What `frames/run.sh` writes in its scratch copy: the output of each read command the panel may run,
// captured from the built engine, one entry for each state. This file stays empty in the panel's own
// folder: the frames test then draws its states from the fixtures.
export type Capture = {
  status: unknown
  progress: unknown
  waiting: unknown
  ledger: unknown
  cleanup: unknown
}

export const captures: Record<string, Capture> = {}
