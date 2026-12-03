# fallbacks

This file tells you how to keep a fallback out of the work of a unit.

## What a fallback is

A fallback is a second path that runs when the method of a unit fails. These are fallbacks:

1. A simpler algorithm behind the one that the thought names.
2. A fixed reply when a call to a model or a service fails.
3. A placeholder, a zero or an empty list in the place of data that did not load.

A fallback makes a failure look like a result. Then a check that passes does not show that the method works.

## The rule

- When the thought names a method, each unit builds that method, with no second path behind it.
- Say in the `intent` of the unit that a failure of the method must stop and show its cause.
- A missing value stays missing: null or an error, never a value that reads as real.
- Never add a fallback to make a unit pass. When a method cannot work, change the method in a new move and say so in `standing`.

## When a second path is correct

- A second path is correct only when the thought, a line in `decided` or a map file of the project asks for it.
- Then the output of the work says which path ran, and each path has its own predicate.

## Predicates

- Write a predicate that fails when only a fallback ran. A check that a fallback also passes proves nothing.
- If the report of a worker names a second path that nobody asked for, give a unit that removes it.
