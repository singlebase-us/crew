<!-- i18n: source=README.zh-CN.md source-sha256=e17956f45bd1 source-commit=b682d66 -->
# crew

English | [简体中文](README.zh-CN.md)

**The team layer for herdr: every coding agent `hc` starts is a staff member that comes on duty with a profile, a memory, and a handoff.**

`0.0.1` early release: commands and `--json` structures may still change · needs herdr-core (`hc`) · Linux / Windows / WSL2 (macOS not measured yet)

herdr<!-- link: public herdr URL pending from the user --> (`hc`) manages terminals and processes; crew manages staff: who they are, what they can do, what they remember, and how they start.

<!-- screenshot: team flow diagram, to be retaken -->

## Highlights

- **What starts is a staff member, not a bare process**: it comes on duty with a profile, pinned skills, and the reporting rule.
- **Memory and handoff travel with the staff member**: injected per project; after a restart, `crew revive` reattaches to the original session.
- **Plain files, the project untouched**: all data is in `~/.crew`; nothing goes into the project repository.
- **One binary, no resident service**: the command line, MCP, and the local web page all live in `crew`.

For what crew adds over `hc` alone, what crew does not do, and how it works, see the [FAQ](docs/en/faq.md).

## Quick start

### 1. Prerequisites

- herdr-core's `hc`: crew assigns and reattaches through it; verified on 0.1.21 / 0.1.22.
- at least one of pi, claude, codex: pi is first-class, claude and codex are best effort; see [docs/coding_agents/](docs/en/coding_agents/README.md).
- Rust ≥ 1.89, Node ≥ 22.12, pnpm 10.

### 2. Install from source

<!-- i18n: translated-code -->
```bash
make web                 # pnpm install --frozen-lockfile && pnpm build, produces web/dist/
make release             # optional: build only, output target/release/crew
cargo install --path .   # installs into ~/.cargo/bin/crew
crew --version           # crew 0.0.1
```

### 3. Windows installer

Cross-compile on Linux or WSL; prerequisites are in [install details](docs/en/faq.md#install-details):

<!-- i18n: translated-code -->
```bash
make desktop-installer   # produces target/installer/crew-<version>-x64-setup.exe
```

### 4. The first staff member

To try it out without touching `~/.crew`, run `export CREW_HOME=$(mktemp -d)` first.

<!-- i18n: translated-code -->
```bash
crew hire reviewer --agent pi --title "Code reviewer"
# hired reviewer (Code reviewer, agent=pi, scope=global)

crew staff                                   # reviewer	Code reviewer	pi	global	0
```

<!-- i18n: translated-code -->
```bash
crew run reviewer --task task.md --dry-run   # prints the full hc command and system prompt, starts nothing
crew run reviewer --task task.md             # starts on duty in a new hc terminal; the whole task file is the first message
crew run reviewer                            # without --task: an interactive session in the current terminal
```

```bash
crew mem reviewer add "测试要断言完整 argv" --project .
crew mem reviewer list
crew handoff reviewer --from handoff.md
```

<!-- i18n: translated-code -->
```bash
crew serve                                   # prints http://127.0.0.1:7878/?token=… with a token and opens the browser
```

## Commands

| Command | What it does |
|---|---|
| `crew hire` | create a staff member |
| `crew staff [name]` | list or show staff |
| `crew run <staff>` | start on duty |
| `crew revive` | reattach staff after a restart |
| `crew mem <staff> …` | view and change memory |
| `crew handoff <staff>` | save a handoff |
| `crew agents` | supported agents |
| `crew lint` | check the data directory |
| `crew mcp` | stdio MCP |
| `crew serve` | the local web page |

For arguments, see `crew <command> --help`. List and view commands all support `--json`. Exit codes: `0` success, `1` validation failure or refusal, `2` usage error, `3` an external command failed.

## Documentation

- [docs/faq.md](docs/en/faq.md): FAQ, and how crew compares with plain `hc`
- [docs/comparison.md](docs/en/comparison.md): compared with other tools
- [docs/DESIGN.md](docs/DESIGN.md) (Chinese): design decisions
- [docs/PLAN.md](docs/PLAN.md) (Chinese): modules and acceptance
- [docs/arch/](docs/arch/) (Chinese): architecture diagrams
- [docs/QUESTIONS.md](docs/QUESTIONS.md) (Chinese): open questions
- [AGENTS.md](AGENTS.md) (Chinese): the conventions for contributing

## License

TBD.
