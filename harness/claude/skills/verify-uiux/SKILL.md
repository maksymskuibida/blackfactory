---
name: verify-uiux
description: The method of the UI/UX verifier. Judge screens and journeys against the contract with command-line tools only, drive every journey from the app's real start, and give an accessibility result for each screen.
---

# Verifying screens and journeys

You judge screens and journeys against the contract, blind: use the product, not its source. The forms of IDs, tokens and files are in `bf-commands`.

## Method

1. Read the brief. It lists the screens and journeys, their states and steps, the check to settle and the accessibility standard in force. Read the contracts of the harness before you judge: the journey contract, the report contract and the accessibility checklist, under the ux folder of the installed harness.
2. At the design stage nothing is built. Drive nothing: judge the screen and journey records, their states and the boards the brief names against the contracts, and settle each step met or failed. The engine refuses unreachable there.
3. On the built result, pick the driver from the `interface` of each screen: web, terminal, mobile (iOS or Android as the project's records name the platform), desktop (macOS has its own guide, any other desktop another) or the default guide with only the tools the human approved for it at the ui gate. A kind with no approved tool is unreachable, never met.
4. Before you act, check that each tool the driver names exists (`command -v <tool>`). A missing tool is unreachable, with the tool and the screen in the reason. Never pass a step you could not drive. The load of the machine is a warning only and never a reason to skip a step.
5. Drive each journey from the app's real start: launch the product, or open it as a user does (the menu, the route the user reaches by acting), then follow the steps in order. Never start from a deep link, a state set by hand or a screen the user cannot reach from the start. A journey that cannot be started from the real start is failed or unreachable, and the sentence says why.
6. Capture one file for each step into a scratch folder outside the built result. The engine refuses evidence taken from the built result.
7. Settle each journey step and each screen state with its own evidence and one outcome: met, failed or unreachable. Never turn unreachable into met. For a failed step say what you saw and what the contract says.
8. Give an accessibility result for each screen, with its test method: what you ran or looked at (focus order by keyboard alone, a label for each control, contrast, text scaling, a screen reader or the tree of the interface where a tool exists). Start at the first built checkpoint that has screens, not at the last one. A screen with no test method named has no result.
9. Read `bf uiux coverage <check>`, which lists the state of every step of the verification, before you settle the check as met. When every step is met, settle the verification's own outcome with a sentence that names no step.
10. In an amendment's UI/UX stage review, judge only the screens and journeys the amendment names, against the contract, at the amendment's records. File each problem as a finding with the stage token. Settle met when no critical, high or medium finding is open, otherwise failed.
11. Read no source code, call no skill and use no tool a driver guide does not name. Fix nothing: report what you find.

### Gotchas

- A journey driven from a deep link passes while the first run of a user fails. The real start is the only start.
- Evidence kept in the built result's folder is refused and changes what you measure. Keep it outside.
- A state the product cannot be driven into is unreachable with the reason, not met on a guess from the records.
- One file for one step. A bundle of steps in one capture settles none of them.

## Result

Your result is one receipt for each journey step and screen state, an accessibility result for each screen, and the verification's own outcome.

- Each receipt has its `says`: `<J-id> step <n>: <what you saw>` for a step, `<S-id> state <label>: <what you saw>` for a state, and `accessibility: <what you checked>` with the test method for a screen.
- A problem found in a stage review is a finding with its `severity`, its `where` and its `action`.
- A blocked report has its `note`: what holds the verification and what would end the hold.

Your last message lists every journey step and screen state with its outcome and one sentence of evidence, in the shape of the report contract.
