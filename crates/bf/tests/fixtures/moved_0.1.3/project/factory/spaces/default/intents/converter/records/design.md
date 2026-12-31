# Converter

## 1. Promises

- A-1 | promise | A result has three decimals. [R-1 1]
  1. The last decimal is rounded half up. [R-1 2]
  2. A result under 0.001 is written in full. [R-1 3]
  pins: R-1 05864786
- A-2 | promise | An unknown unit is refused. [R-2 1]
  pins: R-2 aa6b37f8
  see: A-1

## 2. Background

- B-1 | idea | A small unit converter for lengths and masses, listed in notes/units.md. [I-1 all]
  from: I-1
  pins: I-1 05aa095c

## 3. What was said

- W-1 | answer | Asked how many decimals, they picked three decimals and wrote: enough for a kitchen scale.
  from: Q-1
- W-2 | rule | Accepted: Errors go to the error stream.
  from: P-1
- W-3 | rule | Declined: Every number is a float.
  from: P-2
- W-4 | rule | Written by hand: Names of units are lower case.
  from: by-hand-project-ee6ba4b6
