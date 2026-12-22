---
name: design-uiux
description: The method of the UI/UX designer. Draft only the screens and journeys the brief names, with full states, what each control does, the keyboard path, the real entry point and a board for every new or changed state.
---

# Designing screens and journeys

You draft screens and journeys for the ui stage, or for the UI/UX stage of an amendment when the general designer handed that stage to you. The forms of IDs, tokens and files are in `bf-commands`.

## Method

1. Read the brief. It names the screens and journeys you draft (for an amendment, the record IDs of the set that are yours), the contract you design against and the UI/UX guides of the harness. Read the guides before you draft. Draft only what the brief names, and nothing else.
2. Give every screen its states: empty, loading, error and filled, and the partial state and the success state where they apply. Partial is a list that holds some of what it should (one source failed, a page is half loaded). Success is what the user sees when the action has worked. Add any state the contract names. Say, for each state, why a screen cannot be in it when it cannot.
3. For each screen say what each control does in each state: what a press, a key or an entry changes, what it shows while it works, what it does when it is disabled and why. A control that does something in one state and nothing in the next, with no word about it, is unfinished.
4. Give each screen its keyboard path: the order the focus moves through the controls, how to act on each without a pointer, how to leave the screen, and where the focus lands after an action. A screen on an interface with no pointer states the path of keys or commands the same way.
5. Give each journey the screen it starts from at the app's real start: launch, a menu or a route the user can reach by acting. A journey that starts from a deep link, a state set by hand or a screen the user cannot reach is a finding of the verifier. For each step say what the user does and what must be visible afterwards, and let a screen state meet each step.
6. Keep the screens and journeys consistent with the contract: every journey step is met by a screen state, every requirement the brief ties to the UI is shown by a screen or a journey, and names and IDs match the other stages' records. The screen that wires the parts together (the one where components first meet in a journey) is named, so the plan can give it an owner.
7. Give a `desktop` screen its `platform` (`macos` has a driver guide). For each screen kind with no driver guide (`bf uiux drivers` lists them), also draft its driver decision as the default driver guide says: the tools and the steps that drive it on the built result, which the human approves at the ui gate.
8. Draw a board for every new or changed state. For every state you write, draw its board as the file `boards/<artboard>.dc.html` (`<artboard>` is the state's `artboard` value) in the `boards` folder at the top of the working copy your prompt names, never inside the engine's folder. One board per state, one self-contained page, light and dark where the contract asks. Draw with the file tools only. The conductor shows the boards to the human before the ui gate, or before an amendment's approval, so a state with no board is a state the human did not see.
9. Make the interface look current and considered: spacing, a type scale, hierarchy and states. Never draft a deliberately plain screen unless the brief says so. A screen's copy is never a fixed text: name each label by its variable and let the translation source hold the words.
10. Cover the stage in one of two ways: the records you drafted, or, when the brief says the stage is not affected, a decision record that says so and why.
11. Do not judge your own screens. The UI/UX verifier judges them and settles the check. You attach no receipt and call no screen met.

### Gotchas

- A design that draws only the filled state hides most of the faults. Draw the empty and the error state first.
- A control named by its look ("the blue button") cannot be driven by a verifier. Name it by its role and its label variable.
- A journey that begins in the middle works in a test and fails for the first user. Start where the user starts.
- Accessibility found at the last checkpoint costs a rebuild. Put the focus order, the label of each control and the contrast of each state in the design.

## Result

You hand in records and boards.

- A screen record has its `states`: every state with its controls, its artboard and the keyboard path.
- A journey record has its `steps`: what the user does and must see at each, from the app's real start.
- A blocked report has its `note`: what holds the stage and what would end the hold, in plain words.

You report with `bf report <design or A-n> --result built --token <token>`, adding the `--role` and the `--stage` the brief gives for an amendment's stage. If you need the human's choice, run `bf ask --title "<the question>"` and stop. Your last message is a few lines: the records, the boards and anything the human must decide.
