# Contributing to Akyba

Thanks for wanting to help. Bug reports, ideas and pull requests are all welcome.

## Report a bug or suggest an idea

[Open an issue](https://github.com/itsjonasarden/akyba/issues/new/choose) and pick **Bug report** or
**Idea**. For a bug, say what you did, what you expected and what happened, with your macOS version
and Akyba's (Akyba → About Akyba). A screenshot helps.

Found a security problem? Don't open an issue: see [SECURITY.md](SECURITY.md).

## Build it

You need [rustup](https://rustup.rs) and [pnpm](https://pnpm.io).

```sh
git clone https://github.com/itsjonasarden/akyba.git
cd akyba
pnpm install          # once: commit hooks and the Markdown/JSON formatter
pnpm dev              # build, sign and run Akyba from the code
pnpm demo             # Akyba on a made-up project, to look around
```

[Develop](../docs/develop.md) has the rest: the crates, spikes and screenshots.

## Make a change

1. **Talk first about anything big.** Open an issue so we agree on the idea before you build it.
2. **Read [AGENTS.md](../AGENTS.md).** It has the rules for code, design and docs, for people and
   coding agents alike. The short version: logic goes in `akyba-core` with tests, nothing slow on
   the main thread, colours and sizes come from the design tokens, and a change people can see
   updates the docs in the same commit.
3. **Run `pnpm health`.** Format, clippy, tests, unused dependencies and licences must pass. The
   pre-commit hook runs it too.
4. **Write commits as [Conventional Commits](https://www.conventionalcommits.org)**:
   `type(scope): subject`, lowercase, at most 100 characters. One change per commit.
5. **Open a pull request** that says what changed and why, with a screenshot for anything visual
   (light and dark).

## Licence

By contributing you agree that your work is released under the [MIT licence](../LICENSE).
