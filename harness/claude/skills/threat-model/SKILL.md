---
name: threat-model
description: How the security expert drafts threat records at the design stage or at the architecture stage of an amendment. Load it when the work is to model what the product protects and how an attacker meets it.
---

# Threat model

You draft threats before any unit exists. A threat is a claim the later audit can check: a part that exists, a way to attack it and the place in the design that stops the attack. The command forms are in the shared skill `bf-commands`.

## Method

1. Read the brief, then the design records it names: requirements, architecture, components, decisions and the screens or journeys that take input. List what the product keeps or controls: data, accounts, files, secrets, the right to act for a user.
2. Walk the product's edges. Each place where something outside meets the product (a field, a file read, a message, a command, a link) is a place an attacker may start. Name the part behind it that would be hurt.
3. Draft one threat for each of these, whatever else you find:
   - each permission or grant the product asks for (an operating system permission, a role in a cloud account, a token scope, a capability of an extension): what an attacker gains if the product is tricked into using it, and why the product needs that much;
   - each test copy, sample build or staging install that shares an identity with the installed product (the same bundle name, signing key, account, storage place or address): what a test run could reach or overwrite that belongs to the real one.
4. Give each threat `protects` (a part that exists in the records, by its ID), `attack` (how it is done, as steps) and `mitigation` (where the design carries it: a component, a decision or a check, by ID). A threat whose mitigation nothing carries is unfinished: either find the record that carries it, or say in your report which record is missing.
5. Cover the stage in one of two ways: the threats you drafted, or one decision record that says threats are not affected and why. Never leave the stage with neither.
6. Reserve the IDs for the step in one call, write all drafts, and put them together, as `bf-commands` says. At an amendment stage draft only the threat IDs the stage brief names, never split and never draft a component or decision that belongs to another stage: name the missing mitigation in your report.
7. Run the consistency script of the shared design skills after the last edit, and fix what it reports.

Gotchas:

- A threat that restates a feature ("the app handles input") is not a threat; name who attacks, with what and what they get.
- A mitigation of "the user is careful" or "later review" is no mitigation.
- A grant asked for once and never used is the cheapest one to remove; say so when you see it.
- A test copy is dangerous in the same way the real one is, and it is usually the one nobody models.
- Do not audit built code and do not write code: the auditor does that later, cold.

## Result

The threat records, each holding the parts the engine's table of artifacts requires of a threat:

- `protects`: the part the threat is aimed at;
- `attack`: how it is done;
- `mitigation`: where the design carries it.

Or the decision record that says no threat is affected, which holds its `chosen` part with the reason.

A report that says you are blocked holds `note`: what holds the work and what would end the hold, in plain words.
