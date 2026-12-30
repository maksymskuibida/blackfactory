---
name: design-uiux
description: Craft knowledge for designing screens and journeys: full states, what each control does, the keyboard path, the real entry point and a board for every new or changed state. Load it when you want it, when you draft screens or journeys; nothing here is a rule you must follow.
---

# Designing screens and journeys

You draft screens for the ui stage of a design, or for the UI/UX part of a change to an approved design. The journeys come from the requirements stage: you take over those that pass through a screen and give their steps the states that meet them. A journey without a screen is not yours, and skipping this stage never skips it. What to ask the human about the look is under "Look and feel" in round two of `design-questions`.

## Method

1. Read your request. It names the screens you draft and the journeys you take over (when the work is split, the record IDs that are yours), the contract you design against and the UI/UX guides of the harness, under the `ux` folder of the installed harness. Read the guides before you draft. Draft only what the request names, and nothing else.
2. Give every screen its states: empty, loading, error and filled, and the partial state and the success state where they apply. Partial is a list that holds some of what it should (one source failed, a page is half loaded). Success is what the user sees when the action has worked. Add any state the contract names. Say, for each state, why a screen cannot be in it when it cannot.
3. For each screen say what each control does in each state: what a press, a key or an entry changes, what it shows while it works, what it does when it is disabled and why. A control that does something in one state and nothing in the next, with no word about it, is unfinished.
4. Give each screen its keyboard path: the order the focus moves through the controls, how to act on each without a pointer, how to leave the screen, and where the focus lands after an action. A screen on an interface with no pointer states the path of keys or commands the same way.
5. Give each journey you take over the screen it starts from at the app's real start: launch, a menu or a route the user can reach by acting. A journey that starts from a deep link, a state set by hand or a screen the user cannot reach is a finding of the verifier. For each step on a screen say what the user does and what must be visible afterwards, and let a screen state meet it.
6. Keep the screens and journeys consistent with the contract: every journey step on a screen is met by a screen state, every requirement your request ties to the UI is shown by a screen or a journey, and names and IDs match the other stages' records. The screen that wires the parts together (the one where components first meet in a journey) is named, so the plan can give it an owner.
7. Give a `desktop` screen its `platform` (`macos` has a driver guide). For each screen kind with no driver guide of its own, also draft its driver decision as the default driver guide says: the tools and the steps that drive it on the built result, which the human approves with the screens.
8. Draw a board for every new or changed state. For every state you write, draw its board as the file `boards/<artboard>.dc.html` (`<artboard>` is the state's `artboard` value) in the `boards` folder at the top of the working copy you were told to use, never inside a folder of approved design. One board per state, one self-contained page, light and dark where the contract asks. Draw with the file tools only. The main session shows the boards to the human before the screens are approved, so a state with no board is a state the human did not see.
9. Make the interface look current and considered: spacing, a type scale, hierarchy and states. Where the project has a design system, build new pages and screens from it and say why wherever you depart from it. Never draft a deliberately plain screen unless your request says so. A screen's copy is never a fixed text: name each label by its variable and let the translation source hold the words.
10. Cover the stage in one of two ways: the records you drafted, or, when your request says the stage is not affected, a decision record that says so and why.
11. Do not judge your own screens. A separate UI/UX verifier judges them (see `verify-uiux`). You call no screen met.

### Gotchas

- A design that draws only the filled state hides most of the faults. Draw the empty and the error state first.
- On a page that compares options, readers mix up the choice with its details. Label the thing to be chosen, the details that belong to a single option and whatever stays the same whichever they take. A tab says if it shows a step, another view or a variant.
- A control named by its look ("the blue button") cannot be driven by a verifier. Name it by its role and its label variable.
- A journey that begins in the middle works in a test and fails for the first user. Start where the user starts.
- Accessibility found at the last milestone costs a rebuild. Put the focus order, the label of each control and the contrast of each state in the design.
- Never draw or edit a board yourself. A board that is missing goes back to whoever draws boards.

## Result

You hand in records and boards.

- A screen record has its `states`: every state with its controls, its artboard and the keyboard path.
- A journey you took over names the screen state that meets each step on a screen, from the app's real start. Its other steps stay as they are.
- A blocked report has a note: what holds the stage and what would end the hold, in plain words.

Report to whoever asked you. If you need the human's choice, say so and stop; the main session asks them. Your last message is a few lines: the records, the boards and anything the human must decide.

What the human is to read or decide shows the thing itself, in the record or finding that reaches them (`.claude/rules/factory.md`, "Show the thing").
