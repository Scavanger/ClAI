# File formats

Scripts read and write files with `import` and `export`, see the [script functions](api.md#files).
ClAI itself works in metres with Y up and the front of a model towards +Z.

## What is stored

| | glTF, GLB | OBJ | FBX | USD | DAE | STL | PLY | 3MF |
|---|---|---|---|---|---|---|---|---|
| Separate objects with names | yes | yes | yes | yes | yes | no | no | yes |
| Hierarchy | yes | no | yes | yes | yes | no | no | parts of an object stay together |
| Objects that share a mesh | yes | no | yes | yes | yes | no | no | yes |
| Faces with more than three corners | no | yes | yes | yes | yes | no | yes | no |
| Materials | yes | yes | yes | yes | yes | no | no | yes |
| Texture coordinates | yes | yes | yes | yes | yes | no | yes | no |
| Custom normals | yes | yes | yes | yes | yes | no | yes | no |
| Vertex colours | yes | no | yes | yes | yes | no | yes | no |
| Tags | no | as groups, unless it is for a program | no | no | no | no | no | no |

`export` warns if objects have something that the format cannot store, apart from tags and faces
with more corners, which almost every object has. Only a project (`.clai`) keeps a scene without loss.

Materials are the tags that start with `mat.`, such as `mat.wood`. Files contain their names and a
neutral colour, because materials have no colours in ClAI yet. Importers turn the names into tags and
tell what else they have left out, such as textures, lights or animations. An OBJ file gets a second
file with the extension `.mtl`, and a `.gltf` file one with `.bin`. Keep them together.

## Axes and units

Every format gets the axes and the unit that most programs expect:

| Format | Up | Front | Unit |
|---|---|---|---|
| glTF, GLB | Y | +Z | metre, defined by the format |
| OBJ | Y | +Z | metre |
| FBX, DAE | Y | +Z | centimetre |
| USD | Y | +Z | metre |
| PLY | Z | -Y | metre |
| STL | Z | -Y | millimetre |
| 3MF | Z | -Y | millimetre, for all programs |

FBX, DAE, USD and 3MF files name their axes and their unit, so programs can convert them. Some write
the difference into the rotation and the scale of each object, which is in the way later. The option
`app` avoids that:

```lua
export("crate.fbx", crate, {app = "unreal"})
```

| `app` | Up | Front | Unit |
|---|---|---|---|
| `"blender"` | Z | -Y | metre, OBJ with Y up as its importer expects |
| `"maya"` | Y | +Z | centimetre |
| `"unity"`, `"godot"` | Y | +Z | metre |
| `"unreal"` | Z | +X | centimetre |

- glTF and 3MF files are the same for every program. Unreal turns the front of a glTF model towards
  +Y, so FBX or USD fits better there.
- Many programs make an object of each group of an OBJ file. With `app` the groups are the objects,
  otherwise they are the tags of the faces.
- `up` and `unit` change only one of these settings, `unit` is the length of one unit in metres.
- `export_game` uses its option `engine` in the same way.

## Import

FBX, DAE, USD and 3MF files tell their axes and their unit. For OBJ, PLY and STL the table of the
formats above counts, unless `app` names the program that wrote the file. No format tells where the
front of a model is. Models from Unreal look along X, so they need `app = "unreal"` with every format
except glTF and 3MF. If a file is still wrong, `up` and `unit` overrule what it says.
