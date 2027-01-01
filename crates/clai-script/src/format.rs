//! Short texts for values, objects and changes.

use crate::args::handle;
use crate::call::Selected;
use crate::host::{ElementHandle, ObjectHandle, SelectionHandle};
use clai_mesh::glam::DVec3;
use clai_mesh::{Element, Mesh};
use clai_scene::{Change, Node, NodeId, Scene};
use mlua::{Table, Value as Luau};
use std::collections::HashMap;
use std::hash::Hash;

/// Up to six significant digits, enough for the sizes of real things.
pub fn number(n: f64) -> String {
    if n == 0.0 || !n.is_finite() {
        return if n == 0.0 {
            "0".to_owned()
        } else {
            n.to_string()
        };
    }
    let digits = 5 - n.abs().log10().floor() as i32;
    if digits <= 0 {
        return format!("{n:.0}");
    }
    // More digits than a very small number has would only show rounding errors
    let text = format!("{n:.*}", digits.min(12) as usize);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

pub fn vector(v: DVec3) -> String {
    format!("{{{}, {}, {}}}", number(v.x), number(v.y), number(v.z))
}

pub fn object(id: NodeId, scene: &Scene) -> String {
    match scene.node(id) {
        Err(_) => "deleted object".to_owned(),
        Ok(node) => format!("{} ({})", node.name(), contents(node)),
    }
}

fn contents(node: &Node) -> String {
    match node.mesh() {
        None => "group".to_owned(),
        Some(mesh) => format!("{}v {}f", mesh.vert_count(), mesh.face_count()),
    }
}

pub fn selection(selected: &Selected, scene: &Scene) -> String {
    let element = selected.selection.element();
    let Ok(mesh) = scene.mesh(selected.object) else {
        return "selection of a deleted object".to_owned();
    };
    let Ok(count) = mesh.count(&selected.selection) else {
        return "outdated selection".to_owned();
    };
    let what = match (count, element) {
        (1, element) => element.to_string(),
        (_, Element::Vert) => "vertices".to_owned(),
        (_, element) => element.plural().to_owned(),
    };
    let name = scene.node(selected.object).map(Node::name);
    format!("{count} {what} of {}", name.unwrap_or_default())
}

/// A value the way `print` shows it.
pub fn value(value: &Luau, scene: &Scene) -> String {
    nested(value, scene, 0)
}

const MAX_DEPTH: usize = 4;
const MAX_ENTRIES: usize = 50;

fn nested(value: &Luau, scene: &Scene, depth: usize) -> String {
    if let Some(ObjectHandle(id)) = handle(value) {
        return object(id, scene);
    }
    if let Some(SelectionHandle(selected)) = handle(value) {
        return selection(&selected, scene);
    }
    if let Some(ElementHandle(m)) = handle(value) {
        let (center, normal, size) = (vector(m.center), vector(m.normal), number(m.size));
        return format!("{{center={center}, normal={normal}, size={size}}}");
    }
    match value {
        Luau::Integer(n) => n.to_string(),
        Luau::Number(n) => number(*n),
        Luau::Vector(v) => vector(DVec3::new(v.x().into(), v.y().into(), v.z().into())),
        Luau::String(s) if depth > 0 => format!("\"{}\"", s.to_string_lossy()),
        Luau::String(s) => s.to_string_lossy(),
        Luau::Table(_) if depth >= MAX_DEPTH => "{...}".to_owned(),
        Luau::Table(t) => table(t, scene, depth),
        Luau::Function(_) => "function".to_owned(),
        other => other.to_string().unwrap_or_else(|_| "?".to_owned()),
    }
}

fn table(table: &Table, scene: &Scene, depth: usize) -> String {
    let length = table.raw_len();
    let mut entries: Vec<String> = (1..=length.min(MAX_ENTRIES))
        .map(|i| nested(&table.raw_get(i).unwrap_or(Luau::Nil), scene, depth + 1))
        .collect();
    let mut named: Vec<(String, Luau)> = Vec::new();
    for (key, value) in table.pairs::<Luau, Luau>().flatten() {
        let in_list = matches!(&key, Luau::Integer(i) if (1..=length as i64).contains(i))
            || matches!(&key, Luau::Number(n) if n.fract() == 0.0 && (1.0..=length as f64).contains(n));
        if !in_list {
            let key = match &key {
                Luau::String(s) => s.to_string_lossy(),
                key => format!("[{}]", nested(key, scene, depth + 1)),
            };
            named.push((key, value));
        }
    }
    // Luau does not define an order
    named.sort_by(|a, b| a.0.cmp(&b.0));
    let total = length + named.len();
    let space = MAX_ENTRIES - entries.len();
    for (key, value) in named.iter().take(space) {
        entries.push(format!("{key}={}", nested(value, scene, depth + 1)));
    }
    if total > entries.len() {
        entries.push(format!("... {} more", total - entries.len()));
    }
    format!("{{{}}}", entries.join(", "))
}

/// One object in a list.
pub struct Entry<'a> {
    /// Stands before the name.
    pub prefix: &'a str,
    pub name: &'a str,
    /// Stands after the name.
    pub text: String,
}

/// Fewer entries are written one by one.
const MIN_SHARED: usize = 3;

/// Puts entries with the same key together, in the order of the first ones. Returns their
/// indices.
pub fn share<K: Hash + Eq>(keys: impl IntoIterator<Item = K>) -> Vec<Vec<usize>> {
    let mut shared: HashMap<K, Vec<usize>> = HashMap::new();
    for (i, key) in keys.into_iter().enumerate() {
        shared.entry(key).or_default().push(i);
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for members in shared.into_values() {
        if members.len() < MIN_SHARED {
            groups.extend(members.into_iter().map(|i| vec![i]));
        } else {
            groups.push(members);
        }
    }
    groups.sort_unstable();
    groups
}

/// The names of objects that share a line, for example `bolt1 .. bolt40 (40x)`.
pub fn names(first: &str, last: &str, count: usize) -> String {
    match count {
        1 => first.to_owned(),
        _ => format!("{first} .. {last} ({count}x)"),
    }
}

/// Writes one line for each entry. Entries that differ only in the numbers of their names
/// share a line, for example `+ bolt1 .. bolt40 (40x) 32v 18f, closed`.
pub fn list(entries: &[Entry], max_lines: usize) -> Vec<String> {
    let keys = entries.iter();
    let groups = share(keys.map(|e| (e.prefix, without_numbers(e.name), &*e.text)));
    let lines = groups.iter().take(max_lines).map(|members| {
        let first = &entries[members[0]];
        let last = &entries[members[members.len() - 1]];
        let names = names(first.name, last.name, members.len());
        let line = format!("{}{names} {}", first.prefix, first.text);
        line.trim_end().to_owned()
    });
    let mut lines: Vec<String> = lines.collect();
    let rest: usize = groups.iter().skip(max_lines).map(Vec::len).sum();
    if rest > 0 {
        lines.push(more(rest));
    }
    lines
}

/// Ends a list that is too long.
pub fn more(objects: usize) -> String {
    format!("... and {objects} more objects")
}

/// A name in which every number is replaced by the same character.
pub fn without_numbers(name: &str) -> String {
    let mut result = String::new();
    for c in name.chars() {
        match c {
            '0'..='9' if result.ends_with('#') => {}
            '0'..='9' => result.push('#'),
            c => result.push(c),
        }
    }
    result
}

const MAX_CHANGES: usize = 20;

/// Describes the objects that are different, for example `+ crate 8v 6f, closed`.
pub fn changes(after: &Scene, before: &Scene) -> Vec<String> {
    let changes = after.changes_since(before);
    let entries: Vec<Entry> = changes.iter().map(change).collect();
    list(&entries, MAX_CHANGES)
}

/// What an object consists of, for example `8v 6f, closed`.
pub fn summary(node: &Node) -> String {
    let closed = match node.mesh() {
        Some(mesh) if mesh.is_closed() => ", closed",
        Some(_) => ", open",
        None => "",
    };
    let linked = match node.link() {
        Some(_) => ", linked",
        None => "",
    };
    contents(node) + closed + linked
}

fn change<'a>(change: &Change<'a>) -> Entry<'a> {
    let (sign, name, text) = match change {
        Change::Removed(node) => ("- ", node.name(), String::new()),
        Change::Added(node) => ("+ ", node.name(), summary(node)),
        Change::Edited { before, after } => {
            let mut parts = Vec::new();
            if before.name() != after.name() {
                parts.push(format!("was {}", before.name()));
            }
            if let (Some(old), Some(new)) = (before.mesh(), after.mesh())
                && !std::sync::Arc::ptr_eq(old, new)
            {
                parts.push(mesh_change(old, new));
            }
            if before.transform() != after.transform() {
                parts.push("moved".to_owned());
            }
            if before.parent() != after.parent() {
                parts.push("other parent".to_owned());
            }
            ("~ ", after.name(), parts.join(", "))
        }
    };
    Entry {
        prefix: sign,
        name,
        text,
    }
}

fn mesh_change(old: &Mesh, new: &Mesh) -> String {
    let verts = new.vert_count() as i64 - old.vert_count() as i64;
    let faces = new.face_count() as i64 - old.face_count() as i64;
    if (verts, faces) == (0, 0) {
        "mesh edited".to_owned()
    } else {
        format!("{verts:+}v {faces:+}f")
    }
}

#[cfg(test)]
mod tests {
    use super::number;

    #[test]
    fn numbers_are_short() {
        for (n, expected) in [
            (0.1 + 0.2, "0.3"),
            (-0.6, "-0.6"),
            (1234567.8, "1234568"),
            (12.0, "12"),
            (100.0, "100"),
            (0.000123456789, "0.000123457"),
            (1e-15, "0"),
            (-1e-15, "0"),
            (0.0, "0"),
            (f64::INFINITY, "inf"),
        ] {
            assert_eq!(number(n), expected);
        }
    }
}
