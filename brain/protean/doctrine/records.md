# records

This file tells you how to keep the records of a project correct when a unit changes the project.

## What a record is

A record is a file in the workspace that states a fact about the project. These files are records:

1. The map files: `CLAUDE.md`, `README.md` and the map files that the operator names in their profile.
2. A state document, an architecture document or a guide that a map file names, for example a `STATE.md` file or the section files of a guide folder.

A record states facts such as where files are, which command builds or tests the project, and which rules the project keeps.

## The rule

- If a unit of a `task` move changes a fact that a record states, update the record in that unit.
- Put the update in the `intent` of that same unit. Add a predicate with `"retain": false` that checks the updated record, because a later unit may update the same record again.
- Never give the update of a record to a later unit.
- In `standing`, say which record each unit updates.
- A fact that no record states needs no record. Do not add a record for it.

## What is not a record

- The thought record (`standing`, `open`, `decided`, `moves`) is not a record of the project. The runtime keeps it.
- The brain's memory of earlier sessions (`memory`) is not a record of the project. The runtime writes it.
- The operator's own repositories outside the workspace are not records of the project. The brain never reaches them, so no unit updates them.
