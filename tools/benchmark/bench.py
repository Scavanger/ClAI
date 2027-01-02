"""Lets agents build models with ClAI and other programs, and compares what it costs.

python tools/benchmark/bench.py --help
"""

import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

from candidates import HERE, REPO, Blender, Clai, build_clai
from measure import PARTS, PRICES, load, measure
from model import check
from render import render

# Outside the repository, because agents could find the finished examples there
WORK = Path(tempfile.gettempdir()) / "clai-benchmark"
RESULTS = HERE / "results"
TASKS = {path.stem: path for path in sorted((HERE / "tasks").glob("*.toml"))}
MODEL = "claude-opus-5-6"

# Settings of a surrounding session must not reach the agent
SESSION_VARIABLES = ("CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT", "CLAUDE_CODE_SSE_PORT", "CLAUDE_EFFORT")


def read_task(name):
    with open(TASKS[name], "rb") as file:
        return tomllib.load(file)


def read_results(label):
    path = RESULTS / f"{label}.json"
    return json.loads(path.read_text(encoding="utf-8")) if path.exists() else []


def write_results(label, results):
    RESULTS.mkdir(exist_ok=True)
    text = json.dumps(results, indent=1, ensure_ascii=False) + "\n"
    (RESULTS / f"{label}.json").write_text(text, encoding="utf-8", newline="\n")


def start_agent(candidate, server, task, directory, model):
    """Runs Claude Code with one MCP server and nothing else from this computer."""
    configuration = directory.with_suffix(".mcp.json")
    servers = {"mcpServers": {candidate.name: server}}
    configuration.write_text(json.dumps(servers), encoding="utf-8")
    program = shutil.which("claude.cmd") or shutil.which("claude")
    if not program:
        raise SystemExit("Claude Code was not found")
    command = [program, "--print", "--model", model]
    command += ["--output-format", "stream-json", "--verbose", "--include-partial-messages"]
    command += ["--mcp-config", str(configuration), "--strict-mcp-config"]
    command += ["--setting-sources", "project", "--disable-slash-commands"]
    command += ["--no-session-persistence", "--max-budget-usd", str(task["budget"])]
    command += ["--tools", "Read", "--allowedTools", f"Read,mcp__{candidate.name}"]
    if candidate.system_prompt:
        command += ["--append-system-prompt-file", str(candidate.system_prompt)]
    variables = {k: v for k, v in os.environ.items() if k not in SESSION_VARIABLES}
    variables |= {
        "ENABLE_TOOL_SEARCH": "false",
        "CLAUDE_CODE_DISABLE_AUTO_MEMORY": "1",
        "MCP_TIMEOUT": "60000",
    }
    prompt = task["prompt"].strip().replace("{W}", directory.as_posix())
    with (
        open(directory.with_suffix(".jsonl"), "w", encoding="utf-8") as transcript,
        open(directory.with_suffix(".err"), "w", encoding="utf-8") as errors,
    ):
        subprocess.run(
            command,
            input=prompt,
            text=True,
            encoding="utf-8",
            stdout=transcript,
            stderr=errors,
            cwd=directory,
            env=variables,
        )


def has_failed_server(rows):
    """Whether the agent had to work without its tools, which only wastes money."""
    servers = (server for row in rows for server in row.get("mcp_servers", []))
    return any(server["status"] == "failed" for server in servers)


def evaluate(directory, task, clai):
    """Measures a finished run, checks its model and renders it."""
    numbers = measure(load(directory.with_suffix(".jsonl")))
    if numbers is None:
        return {"finished": False, "problems": ["the agent has not finished"]}
    problems = check(directory / "result.glb", task["expected"])
    if (directory / "result.glb").exists():
        if error := render(clai, directory, directory.with_suffix(".png")):
            problems.append(f"no image: {error}")
    return numbers | {"problems": problems}


def run(options):
    clai = options.clai or build_clai()
    known = {"clai": lambda: Clai(clai), "blender": lambda: Blender(options.blender)}
    candidates = [known[name]() for name in options.candidate]
    spent = 0.0
    for _ in range(options.runs):
        for name in options.task:
            for candidate in candidates:
                task = read_task(name)
                if spent + task["budget"] > options.budget:
                    raise SystemExit(f"stopped after ${spent:.2f}, the next run could exceed --budget")
                spent += run_once(options, candidate, name, task, clai)
    print(f"spent ${spent:.2f}")


def run_once(options, candidate, name, task, clai):
    number = 1
    while (directory := WORK / options.label / f"{name}-{candidate.name}-{number}").exists():
        number += 1
    directory.mkdir(parents=True)
    if "reference" in task:
        shutil.copy(REPO / task["reference"], directory / "reference.png")
    try:
        server = candidate.start(directory)
        start_agent(candidate, server, task, directory, options.model)
    finally:
        candidate.stop()
    transcript = directory.with_suffix(".jsonl")
    if has_failed_server(load(transcript)):
        raise SystemExit(f"the agent could not start {candidate.name}, see {transcript}")
    entry = {"task": name, "candidate": candidate.name, "run": number, "version": candidate.version}
    entry |= evaluate(directory, task, clai)
    write_results(options.label, [*read_results(options.label), entry])
    state = "; ".join(entry["problems"]) or "ok"
    paid = entry.get("paid", 0.0)
    print(f"{directory.name}: ${entry.get('cost', 0):.2f}, {state}", flush=True)
    return paid


def remeasure(options):
    """Calculates the results again from the kept transcripts and models."""
    clai = options.clai or build_clai()
    results = read_results(options.label)
    for entry in results:
        name = f"{entry['task']}-{entry['candidate']}-{entry['run']}"
        entry |= evaluate(WORK / options.label / name, read_task(entry["task"]), clai)
    write_results(options.label, results)


def mean(entries, pick):
    return statistics.mean(pick(entry) for entry in entries)


def table(header, rows):
    lines = [header, ["---"] * len(header), *rows]
    return "\n".join("| " + " | ".join(line) + " |" for line in lines) + "\n"


def report(options):
    """Prints the means as Markdown."""
    columns = []
    for label in filter(None, (options.against, options.label)):
        entries = [entry for entry in read_results(label) if "cost" in entry]
        if not entries:
            raise SystemExit(f"there are no results for '{label}'")
        columns += [(label, entry["task"], entry["candidate"], entry) for entry in entries]
    for task in dict.fromkeys(task for _, task, _, _ in columns):
        groups = {}
        for label, name, candidate, entry in columns:
            if name == task:
                groups.setdefault((candidate, label), []).append(entry)
        keys = sorted(groups)
        rows = [
            ["Runs", *(str(len(groups[key])) for key in keys)],
            ["Correct", *(str(sum(not e["problems"] for e in groups[key])) for key in keys)],
            ["Cost", *(cost_range(groups[key]) for key in keys)],
        ]
        for title, field, form in (
            ("Input of all requests", "input", "{:,.0f}"),
            ("Output", "output", "{:,.0f}"),
            ("Requests", "requests", "{:.1f}"),
            ("Failed calls", "failed", "{:.1f}"),
            ("Seconds", "seconds", "{:.0f}"),
            ("Seconds in tools", "tool_seconds", "{:.1f}"),
        ):
            means = (mean(groups[key], lambda e: e[field]) for key in keys)
            rows.append([title, *(form.format(value) for value in means)])
        for part in PARTS:
            means = (mean(groups[key], lambda e: e["split"][part]) for key in keys)
            rows.append([f"Cost of {part}", *(f"${value:.3f}" for value in means)])
        print(f"### {task}\n")
        print(table(["", *(f"{candidate} {label}" for candidate, label in keys)], rows))


def cost_range(entries):
    costs = [entry["cost"] for entry in entries]
    text = f"${statistics.mean(costs):.2f}"
    return f"{text} ({min(costs):.2f} to {max(costs):.2f})" if len(costs) > 1 else text


def absolute_path(text):
    """Agents work in another directory, where a relative path leads nowhere."""
    return Path(text).resolve()


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(required=True)
    for action, text in (
        (run, "let agents build models, which costs real money"),
        (remeasure, "calculate results again from kept transcripts"),
        (report, "print the means as tables"),
    ):
        command = commands.add_parser(action.__name__, help=text)
        command.set_defaults(action=action)
        command.add_argument("label", help="name of the results, for example the version")
        if action is report:
            command.add_argument("--against", help="name of older results to compare with")
            continue
        help_text = "finished program instead of a new build"
        command.add_argument("--clai", type=absolute_path, help=help_text)
        if action is remeasure:
            continue
        command.add_argument("--task", nargs="+", choices=TASKS, default=list(TASKS))
        names = ("clai", "blender")
        command.add_argument("--candidate", nargs="+", choices=names, default=names)
        command.add_argument("--runs", type=int, default=1, help="how often, default 1")
        command.add_argument("--blender", type=Path, help="path of the Blender program")
        command.add_argument("--model", choices=PRICES, default=MODEL)
        help_text = "stop before more than this many dollars could be spent, default 8"
        command.add_argument("--budget", type=float, default=8.0, help=help_text)
    options = parser.parse_args()
    options.action(options)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    main()
