"""Runs inside Blender: empties the scene and starts the server of the MCP add-on.

blender --python start_blender.py -- <directory with the add-on> <port>
"""

import sys

import bpy

folder, port = sys.argv[sys.argv.index("--") + 1 :]
sys.path.insert(0, folder)

from blender_mcp_addon import execute_interactive, mcp_to_blender_server as server  # noqa: E402

bpy.context.preferences.view.show_splash = False
for item in list(bpy.data.objects):
    if item.type == "MESH":
        bpy.data.objects.remove(item, do_unlink=True)
bpy.data.orphans_purge()

# The values the add-on has as defaults
server.timer_internal_vars_calc(active=0.25, idle=1.0, idle_delay=5.0)
server.start("127.0.0.1", int(port))
bpy.app.timers.register(execute_interactive.run, first_interval=0.25, persistent=True)
