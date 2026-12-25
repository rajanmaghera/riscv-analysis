# Pull requests

These rules are for people and agents. A reviewer should be able to read a pull
request once and agree or disagree with it.

## Description

At most 80 words, in this form:

``` markdown
**Claim:** what is different now, in one sentence.
**Proof:** the smallest example, and what it gives before and after.
**You might object to:** the choices a reviewer could reject.
**Not checked:** what could still be wrong.

Fixes #123
```

- Write for someone who knows RISC-V but has not read this code.
- Under "Proof", only write what you ran. Name any existing expected output that
  changed.
- Under "You might object to", include changes to public types, new syntax, new
  warnings and guesses about what an issue meant. Write "Nothing" if there are
  none.
- Leave out lists of changed files, how the work was done, and "tests pass",
  which CI already shows. Longer reasoning goes in the commit message.
- The title says what changes for the user, not which code changed. For a
  refactor, it says what is simpler.

## Size

- One claim for each pull request. If the claim needs an "and", split it.
- At most 200 added lines of code, not counting tests. Tables and generated
  code can be longer.
- Moving or renaming code goes in its own pull request, before the change that
  needs it.

## Stacks

- Stack pull requests only when one needs the code of another. Otherwise base
  it on `main`.
- One topic for each stack, with at most five pull requests. A topic that needs
  another one starts from the top of that stack.
- Order them so that each is easy to understand from the ones below it: fixes
  and preparation first, then the change that uses them.
- Put anything the owner has to decide on last, so it can be dropped without
  holding up the rest.

## Before opening

- Every new test fails without the change.
- Someone who did not write the change, or another agent, has tried to break
  it. If not, say so under "Not checked".
- A new warning has a test where it must stay quiet.
