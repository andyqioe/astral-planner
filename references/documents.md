# The four documents

Outlines and examples for `hld.md`, `lld.md`, `test-plan.md`, and `strategy.md`.
Take the parts that the task needs and delete the rest.

- [hld.md](#hldmd)
- [lld.md](#lldmd)
- [test-plan.md](#test-planmd)
- [strategy.md](#strategymd)

The examples use one task: add refunds to a small payment service.

## hld.md

1. **Outcome.** Two or three sentences: who can do what when this is done.
2. **Out of scope.** What a reasonable builder might add, and must not.
3. **Shape.** The parts, who owns which state, and how one real request moves through them. Use a small diagram only if there are three or more parts.
4. **Contracts.** A short numbered list (`C1`, `C2`) of what must always be true. The LLD, tests, and steps cite these numbers.
5. **Decisions.** Only the choices a reviewer could dispute. For each one: the choice, the simpler option you rejected, and the requirement that ruled it out. If no requirement ruled it out, take the simpler option.

A contract states an observable result, not an intention:

> **C1.** The refunds for a payment never add up to more than the payment, including when two requests arrive together.

"Refunds are handled safely" gives a builder nothing to check.

## lld.md

1. **Data model.** Fields, types, units, and which constraint enforces each contract. Prefer a rule that the database or type system enforces over one that callers must remember. Give a value its real type: a `date`, not a day number or a text that callers must parse.
2. **Functions.** For each new or changed function: file, signature, one sentence of behavior, and what the caller sees on failure. Name the existing code it reuses.
3. **Main path.** The order of operations where order matters, especially around writes, commits, and external calls.
4. **Failures.** What happens on a crash, a repeat, a race, or bad input at each point where state changes.

Specify the public functions and any internal one with a subtle rule.
Leave plain internals to the builder; a plan that dictates every line is harder to correct than code.

Show the call site as well as the signature, because confusion appears where a function is used:

```python
# refunds.py
def issue_refund(db, payment_id: str, amount_cents: int, request_key: str) -> Refund:
    """Record a refund. A repeated request_key returns the first refund unchanged.
    Raises RefundTooLarge when the amount is more than the unrefunded balance."""

refund = issue_refund(db, payment.id, 500, request_key=header_key)
```

Follow each value along the main path.
If the caller has already loaded what a function needs, put it in the signature; otherwise the builder has to query the same row again inside the function.

Compare `process_refund(payment, amount, flag=True) -> bool`.
The reader cannot tell whether it moves money, which unit it uses, what the flag does, or what `False` means.

## test-plan.md

1. **What must not break.** The risks in order of harm, each tied to a contract.
2. **Tests.** For each one: the setup and action, the expected result as a literal value, and the bug it catches. Test through the interface that users or callers use, with the real database and file system where practical.
3. **Not tested.** What you leave out on purpose, and why that is acceptable.
4. **How to run.** The exact commands.

| Test | Expect | Catches |
| --- | --- | --- |
| Two processes each refund 600 of a 1000 payment at the same time | One succeeds, one gets `RefundTooLarge`, total refunded is 600 | Balance read outside the write transaction (C1) |
| Send the same `request_key` twice | One row, both replies have the same refund id | A client retry pays twice (C2) |

The gaps that plans leave most often are cases where the happy path hides the rule:

- a crash between two writes that belong together, even when one transaction makes it look impossible
- input that arrives late, twice, or out of order
- each different kind of failure (refused, timed out, malformed reply), with the recorded state checked and not only the absence of a crash
- data that the old version stored and the new version would reject

Check that each important test can fail.
Picture the faulty code running under the test setup: if a fake server refuses the wrong request anyway, or a kill lands outside the short window that matters, the test passes with the bug in place.
Write the setup so that the fault would show.

Expected values come from the requirement or a hand-worked example, never from running the new code.
Prefer a few end-to-end tests that each protect a contract.
Add a unit test only for logic with many cases, such as parsing or rounding, where end-to-end cases would be slow or unclear.
Leave out a test like "`Refund` stores its amount": it cannot fail unless the language does.

For behavior that a test cannot settle, such as speed or model quality, state the measurement, the baseline, the threshold, and the decision each result leads to.

## strategy.md

This is the entry point, so start with the goal in one sentence and links to the other three files.

1. **Build order.** Steps that each leave the project working and fit in one reviewable commit (about 300 changed lines at most, or the project's own limit).
2. **Parallel work.** Which steps can run at the same time. Say so only when they do not edit the same files or wait for each other's interface.
3. **Open decisions.** The question, the default you took, and what changes if the answer is different.

Put the riskiest assumption first, not the easiest scaffolding, so that a wrong design fails while it is still cheap.
Put a test in the same step as the behavior it protects.

> ### 2. Reject refunds above the balance
> **Do.** Add `issue_refund` ([LLD](lld.md#functions)) and its transaction.
> **Done.** The concurrent refund test passes ([test plan](test-plan.md#tests)): `python3 -m unittest tests.test_refunds`.
> **Not yet.** No HTTP route and no email.

**Done** is something that a builder can run or observe on their own machine.
Do not make a step contact an outside service unless the request needs it.
**Not yet** stops a builder from pulling later work forward; leave it out when there is nothing tempting to exclude.
