//! The definitions of the MCP tools.
//!
//! Every agent pays for these texts in every conversation, so they are as short as possible.
//! Everything about scripts belongs into the `docs` tool.

use rmcp::model::{JsonObject, Tool, ToolAnnotations};
use serde::Deserialize;
use serde_json::{Value, json};

/// Sent to the client once at the start.
pub const INSTRUCTIONS: &str = "ClAI builds polygon models. Send Luau scripts to `run`; the scene \
     stays between calls. Call `docs` without a query before the first script. Look at the result with \
     `view`. Units are metres and degrees, Y is up, +Z is front.";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunArgs {
    pub script: String,
    #[serde(default)]
    pub view: Option<ViewArgs>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ViewArgs {
    /// The default depends on the other options.
    pub views: Option<Views>,
    pub mode: Mode,
    pub focus: Option<String>,
    pub section: Option<String>,
    pub only: bool,
    pub reference: Option<String>,
    pub before: Option<Before>,
    pub size: u32,
}

impl Default for ViewArgs {
    fn default() -> Self {
        Self {
            views: None,
            mode: Mode::Clay,
            focus: None,
            section: None,
            only: false,
            reference: None,
            before: None,
            size: 800,
        }
    }
}

/// Agents often write a single value without a list.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Views {
    One(String),
    Several(Vec<String>),
}

/// An earlier state of the scene.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Before {
    Steps(usize),
    /// The name of a checkpoint, or a number as text.
    Text(String),
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Clay,
    Wire,
    Tags,
    Normals,
    Checker,
    Distortion,
    Uv,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InspectArgs {
    #[serde(default)]
    pub object: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocsArgs {
    #[serde(default)]
    pub query: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionArgs {
    pub action: Action,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub overwrite: bool,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub steps: Option<usize>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Status,
    New,
    Open,
    Save,
    Undo,
    Redo,
    Checkpoint,
    Restore,
    PreviewOn,
    PreviewOff,
}

fn view_properties() -> Value {
    json!({
        "views": {
            "type": "array",
            "items": {"type": "string"},
            "description": "persp, front, back, left, right, top, bottom or \"yaw,pitch\" in \
                degrees. Default: persp, front, right, top"
        },
        "mode": {
            "enum": ["clay", "wire", "tags", "normals", "checker", "distortion", "uv"],
            "description": "tags: one colour per tag. checker: squares that should be even, \
                one colour per UV island. uv: the flat layout of each object"
        },
        "focus": {
            "type": "string",
            "description": "Fill the image with an object (\"crate\", \"leg*\") or a tagged part \
                (\"crate:top\")"
        },
        "section": {
            "type": "string",
            "description": "Cut the model open to see holes and wall thickness: x, y, z, or a \
                position such as \"x=0.2\". Cut surfaces are blue"
        },
        "only": {"type": "boolean", "description": "Hide everything but the focused objects"},
        "reference": {
            "type": "string",
            "description": "Image file of the real object on a plain background. Shows how well \
                the outline matches in one view"
        },
        "before": {
            "type": "string",
            "description": "Also show an earlier state: a number of steps or a checkpoint"
        },
        "size": {"type": "integer", "description": "Pixels, 64 to 2048, default 800"}
    })
}

/// The tools in the order in which clients show them.
pub fn definitions() -> Vec<Tool> {
    let tool = |name: &'static str, description: &'static str, properties: Value, required| {
        let mut schema = JsonObject::new();
        schema.insert("type".to_owned(), json!("object"));
        schema.insert("properties".to_owned(), properties);
        if let Some(required) = required {
            schema.insert("required".to_owned(), json!([required]));
        }
        Tool::new(name, description, schema)
    };
    let reads = |tool: Tool| tool.with_annotations(ToolAnnotations::new().read_only(true));
    vec![
        tool(
            "run",
            "Run a Luau script that edits the scene. If it fails, nothing changes. Replies with \
             printed text and what changed (+ added, ~ edited, - removed; v vertices, f faces).",
            json!({
                "script": {"type": "string"},
                "view": {
                    "type": "object",
                    "description": "Also return an image. Same options as the view tool, {} for \
                        the defaults"
                }
            }),
            Some("script"),
        ),
        reads(tool(
            "view",
            "Render the scene as one image with labelled views. Red stripes mark back sides of \
             faces.",
            view_properties(),
            None,
        )),
        reads(tool(
            "inspect",
            "List all objects, or describe one: size, position, faces, tags, children.",
            json!({"object": {"type": "string"}}),
            None,
        )),
        reads(tool(
            "docs",
            "Help for scripts. Without a query, a short reference that names every function.",
            json!({
                "query": {
                    "type": "string",
                    "description": "Function names, topics or words to search for, for details"
                }
            }),
            None,
        )),
        tool(
            "session",
            "Manage the project. Everything that changes the scene can be undone. preview_on opens \
             a window in which the user can watch the model.",
            json!({
                "action": {
                    "enum": [
                        "status", "new", "open", "save", "undo", "redo", "checkpoint", "restore",
                        "preview_on", "preview_off"
                    ]
                },
                "path": {"type": "string", "description": "open, save: a .clai file"},
                "overwrite": {
                    "type": "boolean",
                    "description": "save: replace a file of another project"
                },
                "name": {"type": "string", "description": "checkpoint, restore"},
                "steps": {"type": "integer", "description": "undo, redo: default 1"}
            }),
            Some("action"),
        ),
    ]
}
