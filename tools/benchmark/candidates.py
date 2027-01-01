"""The programs that are compared: how to prepare, start and stop them."""

import os
import shutil
import socket
import subprocess
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
# Ignored by git
CACHE = REPO / "target" / "benchmark"

BLENDER_MCP = "https://projects.blender.org/lab/blender_mcp.git"
BLENDER_MCP_COMMIT = "dbbf836ad4b1025f14a2b3b504c43903f39e0b04"


def call(*command, **options):
    return subprocess.run(command, check=True, text=True, **options)


def output(*command):
    return call(*command, stdout=subprocess.PIPE).stdout.strip()


def build_clai():
    """Has its own directory, because a client may be running the program in target/release."""
    call("cargo", "build", "--release", "-p", "clai", "--target-dir", CACHE / "build", cwd=REPO)
    return CACHE / "build" / "release" / ("clai.exe" if os.name == "nt" else "clai")


class Clai:
    name = "clai"
    system_prompt = REPO / "skills" / "clai" / "SKILL.md"

    def __init__(self, program):
        self.program = program
        commit = output("git", "-C", str(REPO), "describe", "--always", "--dirty", "--tags")
        self.version = f"{output(str(program), '--version')} ({commit})"

    def start(self, directory):
        arguments = ["mcp", "--dir", str(directory)]
        return {"command": str(self.program), "args": arguments}

    def stop(self):
        pass


class Blender:
    """Every run gets a Blender of its own with empty settings and a free port, so that a Blender
    the user is working with is not affected."""

    name = "blender"
    system_prompt = None

    def __init__(self, program):
        found = program or os.environ.get("BLENDER_PATH") or shutil.which("blender")
        if not found:
            raise SystemExit("Blender was not found, use --blender or BLENDER_PATH")
        self.program = str(found)
        self.source = CACHE / "blender_mcp"
        if not self.source.exists():
            call("git", "clone", "--quiet", BLENDER_MCP, str(self.source))
        call("git", "-C", str(self.source), "checkout", "--quiet", BLENDER_MCP_COMMIT)
        version = output(self.program, "--version").splitlines()[0]
        self.version = f"{version}, blender_mcp {BLENDER_MCP_COMMIT[:7]}"
        self.process = None

    def start(self, directory):
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            port = probe.getsockname()[1]
        settings = directory.with_name(directory.name + "-blender")
        settings.mkdir()
        variables = {
            "BLENDER_MCP_HOST": "127.0.0.1",
            "BLENDER_MCP_PORT": str(port),
            "BLENDER_PATH": self.program,
            "BLENDER_USER_RESOURCES": str(settings),
        }
        command = [self.program, "--factory-startup", "--no-window-focus"]
        command += ["--python", str(HERE / "start_blender.py")]
        command += ["--", str(self.source / "addon"), str(port)]
        with open(settings / "log.txt", "w", encoding="utf-8") as log:
            self.process = subprocess.Popen(
                command, env=os.environ | variables, stdout=log, stderr=log, cwd=directory
            )
        self.wait(port, settings / "log.txt")
        arguments = ["--from", str(self.source / "mcp"), "blender-mcp"]
        return {"command": "uvx", "args": arguments, "env": variables}

    def wait(self, port, log):
        for _ in range(120):
            if self.process.poll() is not None:
                break
            try:
                socket.create_connection(("127.0.0.1", port), timeout=1).close()
                return
            except OSError:
                time.sleep(0.5)
        self.stop()
        raise SystemExit(f"Blender does not answer, see {log}")

    def stop(self):
        if self.process and self.process.poll() is None:
            self.process.terminate()
            self.process.wait(30)
        self.process = None
