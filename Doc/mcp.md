# Setup for MCP clients

ClAI works with every client that can start a local MCP server over standard input and output.

## 1. Install

Download a [release](https://github.com/Scavanger/ClAI/releases) or [build it](../README.md#building). Put `clai` into a directory of your `PATH`, or write its full path wherever this guide says `clai`. Then check that everything works:

```sh
clai doctor
```

## 2. Register the server

**Claude Code**

```sh
claude mcp add --scope user clai -- clai mcp
```

`--scope user` makes it available in all your projects. Without it, only the current project gets it.

**Codex**

```sh
codex mcp add clai -- clai mcp
```

**Claude Desktop** starts servers outside of your projects, so tell ClAI where it may work. Add this to `claude_desktop_config.json`, which is in `%APPDATA%\Claude` on Windows and in `~/Library/Application Support/Claude` on macOS:

```json
{
  "mcpServers": {
    "clai": {
      "command": "clai",
      "args": ["mcp", "--dir", "C:/Users/me/Models"]
    }
  }
}
```

**Other clients** mostly use the same JSON entry in a file of their own; see their documentation for its name. Some also want `"type": "stdio"`.

Restart the client afterwards.

## 3. Install the skill

The skill teaches an agent how to work with ClAI: in which order to proceed, what to check and how to save tokens. The server works without it, but the results are better with it.

| Client | Command |
|---|---|
| Claude Code | `clai skill --out ~/.claude/skills` (in PowerShell `clai skill --out "$HOME\.claude\skills"`) |
| Others with support for skills | `clai skill --out <their skill directory>` |
| All others | `clai skill` prints the text, for example for the instructions of a project |

Repeat this after each update of ClAI.

## 4. Try it

Ask your agent for something simple:

> Build a wooden stool with ClAI, show it to me and export it as stool.glb.

## Options of `clai mcp`

| Option | Meaning |
|---|---|
| `--dir <DIR>` | Working directory. All paths are relative to it. Default: the directory in which the client starts the server; for Claude Code that is the directory in which you started Claude Code. The agent can ask for it with the `status` action of the `session` tool. |
| `--allow <DIR>` | Another directory the agent may read and write. Can be repeated. |
| `--time-limit <SECONDS>` | Time after which a script is stopped. Default: 30. |
| `--preview` | Opens the preview window at once. Without it, the window opens when you ask the agent for it. |

The agent can read and write models and projects in the working directory and the allowed directories, and nothing else. It can replace files there, so do not choose a directory with files you cannot lose.

## Preview window

The window shows the model while the agent works on it. Ask the agent to open it, for example *Open the preview so I can watch*, or start the server with `--preview`. You can close it at any time and have it opened again; the server and the scene do not depend on it.

| Input | Effect |
|---|---|
| Drag with the left button | Turn |
| Drag with the right or middle button, or with Shift and the left button | Move |
| Mouse wheel, or pinch on a trackpad | Zoom to the pointer |
| Click an object, or its name in the list | Select it and show its size, tags and other details |
| Click the background, or `Esc` | Select nothing |
| Double-click an object | Show it as large as possible |
| Double-click the background | Show everything |
| `F` | Show the selected object, or everything if none is selected |
| `1` to `7` | Clay, wireframe, tags, normals, checker, distortion, UV |

The bar at the top has buttons for the same modes and for the directions to look from. Three modes are for texture coordinates: checker shows squares that should be even, distortion where a texture is stretched or squeezed, and UV the flat layout of each object, where you can also move, zoom and select. The list on the left hides and shows objects. This only affects the window, not the model, the images of the agent or exported files.

While the agent works, the camera keeps the whole model in view until you move or zoom. Showing everything turns that on again.

The same window shows files without an agent: `clai view chair.glb` opens a model in any format that ClAI can import or a project (`.clai`), and loads it again whenever the file changes.

## Problems

- **"started in '/', choose a working directory with --dir":** the client starts servers in the root of the file system. Add `--dir`.
- **The client does not find `clai`:** many clients do not use the `PATH` of your terminal. Write the full path. In JSON, write `/` or `\\` instead of `\` in Windows paths.
- **No images:** run `clai doctor`. On Linux without a graphics card, install a software Vulkan driver (`mesa-vulkan-drivers` on Debian and Ubuntu). Everything except images works without it.
- **No preview window:** it needs a display. On a server without one, or in a container, the agent gets a message and everything else works.
- **The preview window stops for a moment or closes:** after an error of the graphics driver it continues by itself within a few seconds. If that fails ten times in a row, it closes. Ask the agent for the status of the session, which names the error, and to open the window again. The model is not affected.
- **The scene is gone:** it lives in the running server. Ask the agent to save a project before you close the client.
