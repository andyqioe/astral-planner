# fmplan

**Tired of your agent overengineering everything?**

A Claude Code skill that plans long tasks in four short documents: design, details, tests, and build order.

<p>
<picture>
<source media="(max-width: 600px)" srcset="assets/score-narrow.png">
<img src="assets/score.png" width="812" alt="Blind judge score, 5 is best, fmplan then without. Taste, could you mistake what a function does: 3.8 and 3.8. Simplicity, is there anything nobody asked for: 4.2 and 3.4. Useful tests, can each test catch a real bug: 4.4 and 4.0. Test relevancy, do tests protect what hurts most: 4.2 and 3.8.">
</picture>
<img src="assets/code.png" width="404" alt="Lines of code: fmplan 3,075, without 3,953.">
<img src="assets/wins.png" width="404" alt="Judge's preferred build: fmplan 5, without 1.">
<img src="assets/bugs.png" width="404" alt="Planted bugs caught, of 67: fmplan 64, without 61.">
<img src="assets/time.png" width="404" alt="Minutes to plan: fmplan 5.3, without 2.9.">
</p>

<sub>Six matched pairs of builds on four tasks, one run each, with an AI judge. The skill was tuned on three of the tasks. All builds passed the same hidden checks. Cards made with <a href="https://github.com/0kzh/glisse">Glisse</a>.</sub>

## Install

```sh
git clone https://github.com/andyqioe/astral-planner ~/.claude/skills/fmplan
```

Then type `/fmplan` and your task.

## License

[MIT](LICENSE)
