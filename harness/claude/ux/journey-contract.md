# Journey contract

What a journey record promises and how it is proved. Written new for this harness; see `NOTICE.md`.

## A journey

A journey `J` is a list of steps. Each step says what the user does and what must be visible afterwards. A step is met by a screen state of a screen `S`, or by what the person can otherwise see: the output of a command, the answer of an API, a mail, a changed file. A step that nobody can capture, such as fetching a key from the office, is marked `by hand` in the journey. It is told so that the way is whole, and it is no step to verify.

- The user's action is a thing a person can do on that interface: click, tap, type, press a key, run a command.
- The expected result is observable in the capture: a page text, a screen element, an exit code, a line of output.
- A step names no copy of the product as a fixed text to compare. It names the label by its variable; the verifier reads the label from the project's localisation source. What the person types is fixed text. A sample of an output or a mail may stand in the step for the reader, marked as a sample: the verifier checks what it says and not its wording.

## What the verifier does for each step

A step marked `by hand` gets no outcome, unless a capture could show it: then the mark does not count, and the step is settled like any other. The verifier starts the next step from the state it leaves, and names it in the report as not proved.

1. Start from the state the step needs (the previous step's result, or the start of the journey).
2. Act as the step says, with the driver of the screen's interface.
3. Capture one file that shows the result (a screenshot, a text dump, a transcript).
4. Settle the step with one outcome and one sentence: `<J-id> step <n>: <what was seen>`.

## Outcomes

- `met`: the expected result is in the capture, and nothing on the screen contradicts the contract.
- `failed`: the action ran and the result is missing or wrong. Say what was seen and what the contract says.
- `unreachable`: the step could not be run (tool missing, product would not start, state not reachable). It is never a pass.

## Screen states

Every screen is also checked in each state the contract names: empty, loading, filled, error. Settle each as `<S-id> state <label>: <what was seen>`. A state the product cannot be driven into is unreachable, and the sentence says why.

## Rules

- One file and one outcome for one step. Do not bundle steps.
- Evidence comes from outside the built product: capture into a scratch folder, never into the checked-out result.
- A journey is done only when every step is `met`, with its file, at the current content, but for the steps marked `by hand`. A journey with nothing but such steps is `unreachable`, in one line for the whole journey.
- `by hand` is only for what no capture can show. A step that is hard to drive is `unreachable`, and a mark that the approved journey did not have is a finding.
