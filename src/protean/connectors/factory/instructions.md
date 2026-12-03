# factory

This file tells you when to give a task to the software factory, how to write its charter, how to answer its questions, and what to do with its report.

## When the factory fits

Use the factory only when all three are true:

1. The work splits into parts that can run side by side, for example one part for each module.
2. The task has a test for "done".
3. One worker would probably not do it well alone, because of its size or its breadth.

A small change stays in the session as a `task` or an `explore`. If the task fails this test, say why in `standing`. Then do the work in the session, or ask the operator how to cut the task. The factory refuses an order that fits a session. Set `force` only when the operator asks for the factory for a small task.

## How to write the charter

- `goal`: the task, its scope, and what is out of scope. Use the words of the thought.
- `done_test`: how you will know that the report is complete. For example: "each finding names a file, a line and a proof, and every module under src/ is covered".
- `decide_alone`: what the factory decides without a question, for example names, or the order of the findings.
- `notes`: facts that the factory cannot find in the workspace.
- `returns`: `report` for findings, or `fix` for changes. A fix order is one unit: it also holds `unit` (a new unit id) and `predicates`, as a unit of a `task` does, with `protected` on each retained `command`. It names no `needs`, no `parents` and no other `check_command`: its first `command` predicate is the factory's check.
- Never name a ceiling. The config sets the ceilings of each order.

The order uses the accepted work of the session, or the commit of the workspace when nothing is accepted. Work that is not committed is not part of it. Say the charter in a few plain words in `standing`.

## How to answer a question

The factory asks you, not the operator. Answer each question with one `reply`, from the thought and the charter, and give the reason in one sentence (`why`). Ask the operator first only in these three cases:

1. A hard limit: an action that destroys data, a message that leaves the machine, or an action that spends money.
2. A changed goal: the answer would change what the operator asked for.
3. A fact that only the operator has.

## The report

When the order ends, its report reaches you as `unverified_report`. Nobody checked it. Tell the operator the top findings (five at most, the most severe first), and say that the full report is a document on its own branch. Name each answer that you gave alone. A finding is a claim, not a proof: to fix or check one, give a `task` with a predicate.

A fix order's branch is its unit's one attempt. The grader judges it, and `units` shows the verdict. Only a pass moves the accepted work. After a fail, the branch stays for a look: give the rest of the work as a new `task` or a new order.
