# Contributing to `plsdk-rs`

For workflow, checks, and Rust conventions, see [AGENTS.md](./AGENTS.md).

## Pull requests

Keep each change focused. Describe the problem, resulting behavior, design tradeoffs, and validation; include a minimal example when useful. Run the [applicable checks](./AGENTS.md#development-and-checks).

An issue is optional. Maintainers may request revisions or reimplement proposals while preserving credit. Humans review model-assisted work and authorize submissions; agents follow the [Git and remote write rules](./AGENTS.md#mandatory-rules).

## Commit messages

Use `<type>(<scope>): <subject>`:

- **type**: `feat`, `fix`, `refactor`, `perf`, `style`, `docs`, `test`, `build`, `ci`, `chore`, or `revert`; use `chore` when nothing else fits.
- **scope**: optional area, such as `ownership`, `docs`, or `build`.
- **subject**: lowercase imperative, no trailing period; complete first line at most 72 columns.
- **body/footers**: optional. Explain why in the body, wrapped at 72 columns; use footers for issue references and attribution.

Prefer local issue references (`Closes #123`); write external ones as `owner/repo issue 123` to avoid automatic cross-references.

### Attribution

When a commit includes model-produced material, add one trailer per contributing model:

```text
Assisted-by: <model name> [<version if known>]
```

Use the exact identity supplied by the environment; omit unknown versions. Brainstorming, research, or review alone requires no trailer if no model-produced material is incorporated. Reserve `Co-authored-by` for humans.

## Reporting issues

Include expected/actual behavior, a minimal reproduction, OS/target, Rust/Cargo versions, command, features, and relevant configuration.

For security-sensitive reports, avoid publishing exploit details before maintainers respond.
