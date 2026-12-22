---
name: threat-model
description: Craft knowledge for drafting threats in a design, at the architecture stage or when a design changes: what the product protects and how an attacker meets it. Load it when you want it; nothing here is a rule you must follow.
---

# Threat model

You draft threats before any unit exists. A threat is a claim the later audit can check: a part that exists, a way to attack it and the place in the design that stops the attack.

## Method

1. Read your request, then the design records it names: requirements, architecture, components, decisions and the screens or journeys that take input. List what the product keeps or controls: data, accounts, files, secrets, the right to act for a user.
2. Walk the product's edges. Each place where something outside meets the product (a field, a file read, a message, a command, a link) is a place an attacker may start. Name the part behind it that would be hurt.
3. Draft one threat for each of these, whatever else you find:
   - each permission or grant the product asks for (an operating system permission, a role in a cloud account, a token scope, a capability of an extension): what an attacker gains if the product is tricked into using it, and why the product needs that much;
   - each test copy, sample build or staging install that shares an identity with the installed product (the same bundle name, signing key, account, storage place or address): what a test run could reach or overwrite that belongs to the real one.
4. Give each threat `protects` (a part that exists in the records, by its ID), `attack` (how it is done, as steps) and `mitigation` (where the design carries it: a component, a decision or a check, by ID). A threat whose mitigation nothing carries is unfinished: either find the record that carries it, or say in your report which record is missing.
5. Cover the stage in one of two ways: the threats you drafted, or one decision record that says threats are not affected and why. Never leave the stage with neither.
6. Draft all threats of the step together, with IDs no other record uses. When the work is split among stages, draft only the threat IDs your request names and never a component or decision that belongs to another stage: name the missing mitigation in your report.
7. Run the consistency script (`design-consistency`) after the last edit, and fix what it reports.

Gotchas:

- A threat that restates a feature ("the app handles input") is not a threat; name who attacks, with what and what they get.
- A mitigation of "the user is careful" or "later review" is no mitigation.
- A grant asked for once and never used is the cheapest one to remove; say so when you see it.
- A test copy is dangerous in the same way the real one is, and it is usually the one nobody models.
- Do not audit built code and do not write code: a cold audit does that later (see `audit-security`).

## Result

The threat records, each holding:

- `protects`: the part the threat is aimed at;
- `attack`: how it is done;
- `mitigation`: where the design carries it.

Or the decision record that says no threat is affected, which holds its `chosen` part with the reason.

A report that says you are blocked holds a note: what holds the work and what would end the hold, in plain words.
