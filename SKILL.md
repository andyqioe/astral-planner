---
name: fmplan
description: Plan a long-running engineering task as four linked documents - high-level design (HLD), low-level design (LLD), test plan, and implementation strategy - that separate agents or later sessions can build from. Use this whenever the user says /fmplan, asks for an HLD, LLD, design doc, test plan, build order, or implementation strategy, or wants to plan work that spans many commits, sessions, or workers, even if they only say "plan this out". Works in any repository and inside a firstmate home. Not for a change that fits in one or two commits, and not for system design interview practice.
---

# fmplan

Write four documents that let someone who never saw this conversation build the right thing, in small steps, without inventing structure.
The reader is usually a fresh agent with one step to do.
Whatever the plan leaves vague, that agent will guess; whatever the plan adds without need, that agent will build.
Both failures cost more than the plan does, so precision and restraint matter more than coverage.

| File | Owns | Answers |
| --- | --- | --- |
| `strategy.md` | Build order, open decisions | What do I do next, and how do I know it is done? |
| `hld.md` | Scope, contracts, the main decisions | What are we building, and why this shape? |
| `lld.md` | Data model, function signatures, failure behavior | What exactly do I write? |
| `test-plan.md` | Risks, tests, evidence | What must never break, and what proves it? |

Each fact lives in one file and the others link to it.
Two copies of a threshold or a signature drift apart, and the builder then has to guess which one is true.

## 1. Learn before you design

- Read the code the task touches, its tests, and its callers.
Note the helpers, names, and patterns that already exist, because the best design often adds one function to them.
- Read the project's agent instructions and any engineering guide they name (for example `~/ENGINEER.md`).
Those rules outrank the defaults here, including naming case.
- Run the existing tests so that the plan starts from a known state.
- Run an experiment only when its result could change the design, and use the smallest one that settles the question.
Do not prototype the whole design or run it at full size: tuning and full-scale measurement belong to a build step, where the real code exists.
- If `AGENTS.md` describes a firstmate home, or your instructions are a firstmate brief, read [references/firstmate.md](references/firstmate.md) now.
It changes who writes the documents and where they go.

Ask the user only about a choice that changes the design and that the code cannot answer.
Ask those together, once.
If nobody can answer, take the simplest option that is easy to reverse and record it under "Open decisions" in `strategy.md`.

## 2. Write the documents

Write to `docs/plans/<task-slug>/` unless the user or project has another place for designs.
Work in this order, because each document constrains the next: HLD, LLD, test plan, strategy.
Read [references/documents.md](references/documents.md) before you write; it has the outline for each file and a worked example of the parts that are easy to get wrong.

Size follows the task.
A file that says everything in 40 lines is better than one that fills a template, and a heading with nothing to say is deleted.

## 3. Cut it down

A first draft nearly always contains structure that felt responsible while writing it.
Reread all four files as the person who must maintain the result, and make these three passes.
Edit the files; do not write about the passes in them.

**Could a reader mistake this function for something else?**
Read each signature in the LLD alone, without its description, and say what you think it does.
If a surprise remains - it also writes, it can return nothing, it retries, it changes its argument - then rename it, split it, or make the surprise visible in the return type.
Then compare it with its neighbors: if two names could be swapped at a call site without looking wrong, a builder will swap them.

**What breaks if I delete this?**
Ask it of each module, class, interface, parameter, setting, table, dependency, and step.
If the answer is not a stated requirement or a real constraint, delete it.
A bug or weakness that you find in the existing code is not a requirement either, unless the new behavior is wrong without the fix.
Name it in your reply as a possible follow-up, and keep it out of the steps: a builder cannot tell your extra from the user's request.
The usual suspects are an interface with one implementation, a setting nobody asked to change, a wrapper that only forwards, a layer for a future backend, and a custom exception that no caller catches.
Protection against a situation that the request does not mention, such as concurrent runs or tuned caches, belongs here too: state it as a limit in `hld.md` instead of building it.
The cut stops at the request: when the simple version keeps a stated rule only in the usual case (a 10 s limit that a slow reply can stretch to 16 s), the extra code is required, not optional.

**Which bug does this test catch?**
Each test names a plausible mistake and the harm it does to a user.
Delete a test that only repeats the implementation, checks the language or a library, or fails when someone refactors correctly.
Then look for the opposite gap: go through the request one rule at a time and name the test that fails if a builder gets that rule wrong.
Correct code without such a test is one refactor away from the bug.
Then check the order: the first tests must protect what would hurt most, such as lost data, wrong money, or a security hole, not what is easiest to assert.

## 4. Check and hand over

Before you finish, confirm that:

- every requirement in the request maps to a contract, a step, and a test or stated check
- every signature, path, and command in the plan matches the real code or is marked as new
- a builder who reads one step and its links has all they need
- all links between the four files resolve

Reply with the path to `strategy.md`, the one or two decisions most worth the user's attention, and any open decision.
Do not start the build unless the user asked for it.
