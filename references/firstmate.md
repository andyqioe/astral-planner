# fmplan inside firstmate

Firstmate's own `AGENTS.md` and the generated brief outrank this file.
Find your role first, because the roles have different write access.

## You are the first mate

You do not write in projects, so do not write the four documents yourself.
Plan through one scout, using the normal intake, brief, and spawn procedure.
In `## Firstmate spec`, tell the scout to read `~/.claude/skills/fmplan/SKILL.md` by path and follow it, because a worker on another harness does not have the `/fmplan` command.
Use one scout for all four documents: they constrain each other, and separate authors make them disagree.

When the scout reports, relay the open decisions to the captain in plain words.
After the captain approves the plan:

- Land the documents in the project through a normal ship task, so that every later worker can read them.
- Dispatch one build step for each ship task. Point its brief to the step in `strategy.md` and the sections that the step links to, and copy the **Done** line.
- Dispatch steps together only if `strategy.md` marks them as parallel.
- Start a dependent step only after the evidence for the earlier **Done** line exists and that work has landed.
- If a worker finds that the plan is wrong, correct the document before you dispatch the next step.

## You are a scout

Your worktree is scratch and will be discarded.
Write the four documents in the firstmate home, in the directory that holds the report named in your brief: `data/<task-id>/`.
Make `report.md` short: a summary, links to the four files, and the open decisions.
Do not commit, push, or edit the project.
You cannot ask the captain directly; report an open decision in the way that your brief tells you.

## You are a ship worker

Write or land the documents in the project path that your brief names, and follow its delivery rules.

## One firstmate for each folder

Do not start, clone, or initialize another firstmate home in a folder that already has one.
Use the home that your brief or `FM_HOME` names.
