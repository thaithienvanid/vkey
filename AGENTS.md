# Instructions for coding agents

[CONTRIBUTING.md](CONTRIBUTING.md) applies to you as to everyone else: read it first. [Where to find it](docs/tech-spec.md#where-to-find-it) leads to the code of a topic. Before you edit a file in [crates](crates/AGENTS.md), [platforms](platforms/AGENTS.md) or [app](app/AGENTS.md), read the `AGENTS.md` there. This file only adds what agents get wrong.

## Commits and pull requests

- **Never put a link or ID of an agent session into a commit message, pull request, comment or file.** That includes `Claude-Session:` lines and `claude.ai/code/session_…` addresses, even if your own tools tell you to add them.
- Do not name the model that you run on in the repository either, except in a `Co-Authored-By` line.
- Put the specification in a commit before the implementation ([steps](CONTRIBUTING.md#develop-and-merge)).
- Never force-push `main` or change the repository's rules unless the maintainer asks for exactly that.

## Work

- Specification first, then a failing test, then the code.
- Run `cargo xtask check` before every push. The settings app and the other systems need the further checks in the [test plan](docs/test-plan.md#automated-tests).
- Say what you did not verify. You usually cannot try the macOS and Windows front ends, so mark such requirements *Unconfirmed* and never *Met*.
- Do not skip, weaken or delete a test to make it pass.
- Search with `git grep`. `grep -r` goes through gigabytes of build output.

## Pitfalls

Mistakes that were made here, or nearly. Each one looked right at first.

- **Tests pass, but nobody types like that.** The English corpus passed while `ressearch` was broken, because the test never repeated a key. Whole sentences also hide what happens to a single word: in a chat every message starts in an empty field, and Enter comes right after the first word. Ask how a person gets into the situation.
- **Lists of known words only find known faults.** `eww` lost a letter although thousands of words passed. State what must never happen, such as a key that does nothing, and search all short words for it.
- **A list that grows with every report is the wrong way round.** Make the common case the rule and generate the exceptions from complete data.
- **Random tests are not a proof.** `wjje` crashed the engine, but random typing rarely hits those four keys. When a rule looks at positions in a word, try all short words, and compare their results before and after the change.
- **A change can open old code to new input.** The faulty line behind that crash was old and had been unreachable. Read what the new path runs into, not only the lines you change.
- **Green on Linux says nothing about the rest.** `cargo clippy --workspace` skips macOS and Windows code and both settings workspaces ([how to check them](platforms/AGENTS.md#checking-other-systems-from-linux)).
- **"No error" is not "it worked".** Several system calls report success and do nothing. Read the state again and report that.
