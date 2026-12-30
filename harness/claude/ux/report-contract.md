# Report contract

The shape of the last message of a UI/UX verification. Written new for this harness; see `NOTICE.md`.

## Shape

One line per journey step and per screen state, then the accessibility line, then the verification line. Each line has the ID, the outcome and one sentence of evidence.

```
J-1 step 1: met - the sign-in page shows the form with both fields
J-1 step 2: failed - after submit the page shows no error text; the contract expects one
S-2 state empty: unreachable - the simulator tool `xcrun` is not installed
accessibility: met - every control has a name and a visible focus (WCAG 2.2 level AA)
verification: failed - 1 step failed, 1 state unreachable
not proved: J-1 step 3 is done by hand, the clerk fetches the key
```

## Rules

- Outcomes are exactly `met`, `failed` or `unreachable`.
- The sentence says what was looked at, not what was hoped.
- The verification line is `met` only when every line above it is `met`.
- `not proved` is no outcome. It stands below the verification line and lists the steps that the journey marks `by hand`, and is left out when there are none.
- A journey whose every step is done by hand has one line, `J-2: unreachable - every step is done by hand`, so the verification line is not `met`.
- A failed or unreachable line names the cause so the human can act: the tool missing, the state not reached, the text that differs.
- No line quotes user-facing copy as a fixed text; it names the label by its variable.
- The report claims nothing the evidence does not show.
