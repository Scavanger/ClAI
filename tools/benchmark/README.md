# Agent benchmark

Lets AI agents build the same models with ClAI and with Blender through its MCP server, and compares what it costs. Each run is a new Claude Code agent with an empty scene that knows nothing but the task, one MCP server and, for ClAI, the skill.

**Every run costs real money.** It is started by hand and never in CI, which only tests the parts that need no agent. Run it at the end of each milestone, after the maintainer has agreed, and compare the results with those of the milestone before.

## Running it

Needs Python 3.11, Claude Code with a login, and for the comparison Blender 5.1 or newer, `uv` and `git`.

```sh
# All tasks once with both programs, about $2.60. The label names the results.
python tools/benchmark/bench.py run 0.5.0 --blender /path/to/blender
# The large task three times, about $4
python tools/benchmark/bench.py run 0.5.0 --task scifi_box --runs 3 --blender /path/to/blender
# Tables that compare two labels
python tools/benchmark/bench.py report 0.5.0 --against m5.1
# Calculates the results again after changes to the checks or numbers. Costs nothing.
python tools/benchmark/bench.py remeasure 0.5.0
```

- `--candidate clai` leaves Blender out. `--budget` is the limit for one command, and no run starts that could exceed it.
- The results are added to `results/<label>.json` and belong into the repository. Transcripts, models and rendered images are kept in `clai-benchmark` in the directory for temporary files, outside the repository, because agents could find the finished examples in it.
- Every run starts a Blender of its own with empty settings and a free port. A Blender that is already open is not affected. The agent can execute any Python code in it, as always with Blender MCP.

## Tasks

Each file in `tasks/` has the text for the agent and what is expected.

| Task | Model | Check |
|---|---|---|
| `scifi_box` | The box of `examples/scifi_box.luau`, from its image and a list of its parts | Only the size. Look at the images and compare them with `Doc/images/scifi-box.png`. |
| `stairs`, `cup`, `flange`, `table` | Small models with exact dimensions | Size and place, closed surface, volume, and points that have to be inside or outside |

## Numbers

- **Cost** is calculated as if the cache had been empty at the start. What agents really pay also depends on the runs of the last hour.
- **Cost of ...** divides it up. A token is paid when it is written, again when it enters the cache, and a little with every later request. `setup` is everything before the first answer: system prompt, tool definitions, skill and task. `failed` are calls that ended with an error, `images` all pictures the agent has looked at, `export` scripts that do nothing else, and `thinking` also contains the texts of the agent. The sum is exact, the division is an estimate.
- **Seconds** mostly depends on the load of the API. **Seconds in tools** is the time the agent has waited for ClAI or Blender.

## Results

Means for each run with `claude-opus-5-6`, lowest and highest cost in brackets:

| `scifi_box` | ClAI 0.4.0 | ClAI 0.4.1 | ClAI m5.1 | ClAI 0.7.0 | Blender MCP, with 0.4.1 | Blender MCP, with m5.1 |
|---|---|---|---|---|---|---|
| Runs | 3 | 3 | 3 | 3 | 6 | 3 |
| Cost | $1.00 (0.94 to 1.12) | $0.71 (0.58 to 0.87) | $0.66 (0.57 to 0.74) | $0.64 (0.56 to 0.69) | $0.83 (0.72 to 1.09) | $0.68 (0.60 to 0.73) |
| Requests | 13.0 | 8.3 | 7.3 | 6.0 | 7.2 | 6.0 |
| Failed calls | 3.7 | 1.0 | 0.7 | 0.0 | 0.3 | 0.0 |
| Seconds in tools | 1.7 | 1.2 | 1.0 | 1.2 | 11.6 | 7.2 |

| Cost, one run each | stairs | cup | flange | table |
|---|---|---|---|---|
| ClAI m5.1 | $0.17 | $0.13 | $0.20 | $0.14 |
| ClAI 0.7.0 | $0.18 | $0.16 | $0.18 | $0.17 |
| Blender MCP, with m5.1 | $0.15 | $0.15 | $0.17 | $0.15 |

`m5.1` is the state after task 5.1, with special topics in the reference and before booleans. All models were correct, and all boxes equally good.

Single runs differ by up to 50 %. Blender MCP became cheaper between the two series although nothing about it had changed, apart from the empty settings. So with three runs, only large differences mean something: ClAI and Blender MCP cost about the same in m5.1, and its lead over 0.4.1 is not proven.

Version 0.7.0 ran without Blender. It costs the same as m5.1, and no call failed in any of the seven runs. Agents need fewer requests and write less, but the start has become more expensive: the skill grew from 6 to 14 KB, which adds about 3,600 tokens, or $0.03, to every run. For small models this is more than they save. After these runs, the examples for special topics moved from the skill to `docs`, which leaves about 9 KB. The effect is not measured yet.
