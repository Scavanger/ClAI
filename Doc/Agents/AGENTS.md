# Guide for coding agents

Read this before changing code in this repository. It applies to every coding agent, whatever the tool. Agents that only want to *use* ClAI for modelling do not need it.

Read as needed:

- [../requirements.md](../requirements.md): what ClAI must do
- [../architecture.md](../architecture.md): crates and design decisions. Read it before adding features.
- [native-dependencies.md](native-dependencies.md): C and C++ libraries, version constraints and CI. Read it before touching dependencies or build files.
- [../../tools/benchmark/README.md](../../tools/benchmark/README.md): what it costs agents to build models with ClAI, compared with Blender MCP. Read it at the end of a milestone.

## Working rules

- Code, comments, documentation, commit messages and the agent skill are in English. In chat, use the user's language; the maintainer uses German.
- The maintainer keeps the milestones and tasks in `PLAN.md` in the project root. The file is git-ignored on purpose, so it may be missing in your copy. Never commit it.
- **If `PLAN.md` exists, tick each finished task (`[x]`) before starting the next one.** Tick only when the task is implemented and its tests pass.
- Stop after each milestone, give the user short test instructions and wait for their go-ahead.
- At the end of a milestone, run the agent benchmark and compare the results with those of the milestone before. It costs real money, so ask for the go-ahead first.
- Update `README.md`, `Doc/` and the skill in `skills/clai/` together with the code. Script functions are documented only through the API registry, never by hand.

## Git

- One branch (`m<number>-<name>`) and one pull request per milestone, one commit and push per finished task. The pull request starts as a draft.
- `main` is protected: changes need a pull request in which the lint job and the test jobs of all three platforms are green. Merge only after the user has tested the milestone, then tag `v<version>`.
- A new push cancels the CI run that is still going for the same pull request. Wait for it if you need its result.
- The repository is public. Before pushing, check that commits contain no private data, local paths or secrets, and that the author address is a GitHub noreply address.

## Commands

```sh
cargo build --workspace
cargo run -p clai -- --help
cargo run -p clai -- doctor             # runs every bundled library and the graphics adapter once
cargo run -p clai -- run examples/lighthouse.luau   # writes its files to the working directory
UPDATE_DOCS=1 cargo test -p clai-script # rewrites Doc/api.md after changes to script functions
UPDATE_IMAGES=1 cargo test -p clai-render # rewrites the reference images, look at them afterwards
cargo test --workspace
cargo test -p clai-mesh                 # one crate
cargo test -p clai-mesh name_of_test    # one test, matched by substring
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
```

Before each push, format, clippy and tests must pass locally.

If the tests of `clai-render` hang on Windows, run them with `cargo test -p clai-render -- --test-threads=1`. The Vulkan driver of NVIDIA can block forever when a thread ends while another one opens an adapter, and every test is a thread.
