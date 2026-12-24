# fmplan

**Tired of your agent overengineering everything?**

A Claude Code skill that plans long tasks in four short documents: design, details, tests, and build order.

<p>
<img src="assets/score.svg" width="812" alt="Blind judge score out of 5, fmplan and without. Taste 3.8 and 3.8. Simplicity 4.2 and 3.4. Useful tests 4.4 and 4.0. Right priorities 4.2 and 3.8.">
<img src="assets/code.svg" width="404" alt="Lines of code: fmplan 3,075, without 3,953.">
<img src="assets/wins.svg" width="404" alt="Judge's preferred build: fmplan 5, without 1.">
<img src="assets/bugs.svg" width="404" alt="Planted bugs caught, of 67: fmplan 64, without 61.">
<img src="assets/time.svg" width="404" alt="Minutes to plan: fmplan 5.3, without 2.9.">
</p>

<sub>Six matched pairs of builds on four tasks, one run each, with an AI judge. The skill was tuned on three of the tasks. All builds passed the same hidden checks.</sub>

## Install

```sh
git clone https://github.com/andyqioe/astral-planner ~/.claude/skills/fmplan
```

Then type `/fmplan` and your task.
