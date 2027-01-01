//! Names on vertices, edges and faces, and queries for them.

use crate::id::{EdgeId, FaceId, VertId};
use crate::mesh::Mesh;
use crate::select::{Element, Selection, SelectionError};
use std::collections::{HashMap, HashSet};

/// Tag names of a mesh and the combinations in use. Elements only store the index of their
/// combination, so copying all tags of an element is as cheap as copying one number.
#[derive(Clone, Debug)]
pub(crate) struct TagSets {
    names: Vec<String>,
    /// Ascending indices of names. The first set is always empty.
    sets: Vec<Vec<u32>>,
    lookup: HashMap<Vec<u32>, u32>,
}

impl Default for TagSets {
    fn default() -> Self {
        Self {
            names: Vec::new(),
            sets: vec![Vec::new()],
            lookup: HashMap::from([(Vec::new(), 0)]),
        }
    }
}

impl TagSets {
    /// `None` if the lists could not come from a mesh.
    pub(crate) fn from_lists(names: Vec<String>, sets: Vec<Vec<u32>>) -> Option<Self> {
        let is_valid = |set: &Vec<u32>| {
            set.is_sorted_by(|a, b| a < b) && set.iter().all(|&n| (n as usize) < names.len())
        };
        let lookup: HashMap<Vec<u32>, u32> = sets.iter().cloned().zip(0..).collect();
        let distinct_names: HashSet<&String> = names.iter().collect();
        let is_consistent = sets.first().is_some_and(Vec::is_empty)
            && sets.iter().all(is_valid)
            && lookup.len() == sets.len()
            && distinct_names.len() == names.len()
            && names.iter().all(|name| is_tag_name(name));
        is_consistent.then_some(Self {
            names,
            sets,
            lookup,
        })
    }

    pub(crate) fn names(&self) -> &[String] {
        &self.names
    }

    pub(crate) fn sets(&self) -> &[Vec<u32>] {
        &self.sets
    }

    fn name(&mut self, name: &str) -> u32 {
        let index = self.names.iter().position(|n| n == name);
        index.unwrap_or_else(|| {
            self.names.push(name.to_owned());
            self.names.len() - 1
        }) as u32
    }

    fn names_of(&self, set: u32) -> impl Iterator<Item = &str> {
        let set = &self.sets[set as usize];
        set.iter().map(|&n| self.names[n as usize].as_str())
    }

    /// The set with one more name.
    pub(crate) fn with(&mut self, set: u32, name: &str) -> u32 {
        let name = self.name(name);
        self.change(set, name, true)
    }

    /// Adds the sets of another mesh. Returns the index here of each of them.
    pub(crate) fn append(&mut self, other: &Self) -> Vec<u32> {
        let sets = 0..other.sets.len() as u32;
        sets.map(|set| {
            other
                .names_of(set)
                .fold(0, |new, name| self.with(new, name))
        })
        .collect()
    }

    /// The set of all names that both sets contain.
    pub(crate) fn common(&mut self, a: u32, b: u32) -> u32 {
        let other = self.sets[b as usize].clone();
        let mut set = a;
        for name in self.sets[a as usize].clone() {
            if other.binary_search(&name).is_err() {
                set = self.change(set, name, false);
            }
        }
        set
    }

    /// The set that also contains the name, or no longer contains it.
    fn change(&mut self, set: u32, name: u32, add: bool) -> u32 {
        let mut names = self.sets[set as usize].clone();
        match (names.binary_search(&name), add) {
            (Err(at), true) => names.insert(at, name),
            (Ok(at), false) => {
                names.remove(at);
            }
            _ => return set,
        }
        *self.lookup.entry(names).or_insert_with_key(|names| {
            self.sets.push(names.clone());
            self.sets.len() as u32 - 1
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TagError {
    #[error("'{0}' is not a valid tag name: use letters, digits, '_', '-' and '.'")]
    InvalidName(String),
    #[error(transparent)]
    Selection(#[from] SelectionError),
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.')
}

fn is_tag_name(text: &str) -> bool {
    !text.is_empty() && text.chars().all(is_name_char)
}

/// Turns any text into a valid tag name, for names that come from files.
pub fn to_tag_name(text: &str) -> Option<String> {
    let name: String = text
        .trim()
        .chars()
        .map(|c| if is_name_char(c) { c } else { '_' })
        .collect();
    (!name.is_empty()).then_some(name)
}

impl Mesh {
    pub fn add_tag(&mut self, selection: &Selection, tag: &str) -> Result<(), TagError> {
        self.change_tag(selection, tag, true)
    }

    pub fn remove_tag(&mut self, selection: &Selection, tag: &str) -> Result<(), TagError> {
        self.change_tag(selection, tag, false)
    }

    fn change_tag(&mut self, selection: &Selection, tag: &str, add: bool) -> Result<(), TagError> {
        if !is_tag_name(tag) {
            return Err(TagError::InvalidName(tag.to_owned()));
        }
        selection.check_mesh(self)?;
        if !add && !self.tag_sets.names.iter().any(|n| n == tag) {
            return Ok(());
        }
        let ids: Vec<usize> = self.existing(selection).collect();
        let name = self.tag_sets.name(tag);
        // Many elements share few sets
        let mut changed = vec![None; self.tag_sets.sets.len()];
        for id in ids {
            let set = self.tag_list(selection.element())[id];
            let new = match changed[set as usize] {
                Some(new) => new,
                None => {
                    let new = self.tag_sets.change(set, name, add);
                    changed[set as usize] = Some(new);
                    new
                }
            };
            self.tag_list_mut(selection.element())[id] = new;
        }
        Ok(())
    }

    pub fn face_tags(&self, f: FaceId) -> impl Iterator<Item = &str> {
        self.tag_sets.names_of(self.face_tags[f.index()])
    }

    pub fn edge_tags(&self, e: EdgeId) -> impl Iterator<Item = &str> {
        self.tag_sets.names_of(self.edge_tags[e.index()])
    }

    pub fn vert_tags(&self, v: VertId) -> impl Iterator<Item = &str> {
        self.tag_sets.names_of(self.vert_tags[v.index()])
    }

    /// The tags in use and how many elements have them, in the order they were first used.
    pub fn tag_counts(&self, element: Element) -> Vec<(&str, usize)> {
        let list = self.tag_list(element);
        let mut per_set = vec![0; self.tag_sets.sets.len()];
        for id in self.all(element) {
            per_set[list[id] as usize] += 1;
        }
        let mut per_name = vec![0; self.tag_sets.names.len()];
        for (set, count) in self.tag_sets.sets.iter().zip(per_set) {
            for &name in set {
                per_name[name as usize] += count;
            }
        }
        let names = self.tag_sets.names.iter().map(String::as_str);
        names.zip(per_name).filter(|&(_, n)| n > 0).collect()
    }

    /// The elements whose tags match.
    pub fn select(&self, element: Element, query: &TagQuery) -> Selection {
        let matches: Vec<bool> = (0..self.tag_sets.sets.len() as u32)
            .map(|set| {
                let names: Vec<&str> = self.tag_sets.names_of(set).collect();
                query.0.matches(&names)
            })
            .collect();
        let list = self.tag_list(element);
        let ids = self.all(element).filter(|&id| matches[list[id] as usize]);
        Selection::new(self, element, ids)
    }

    fn tag_list(&self, element: Element) -> &[u32] {
        match element {
            Element::Vert => &self.vert_tags,
            Element::Edge => &self.edge_tags,
            Element::Face => &self.face_tags,
        }
    }

    fn tag_list_mut(&mut self, element: Element) -> &mut [u32] {
        match element {
            Element::Vert => &mut self.vert_tags,
            Element::Edge => &mut self.edge_tags,
            Element::Face => &mut self.face_tags,
        }
    }
}

/// A condition on tags such as `side & !panel`.
///
/// `|` or `,` means or, `&` means and, `!` means not. `*` stands for any characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagQuery(Node);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Node {
    Pattern(String),
    Not(Box<Node>),
    And(Box<Node>, Box<Node>),
    Or(Box<Node>, Box<Node>),
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("cannot read the tag query '{query}': {problem}")]
pub struct QueryError {
    query: String,
    problem: String,
}

impl std::str::FromStr for TagQuery {
    type Err = QueryError;

    fn from_str(text: &str) -> Result<Self, QueryError> {
        let mut parser = Parser { rest: text };
        let fail = |problem| QueryError {
            query: text.to_owned(),
            problem,
        };
        let node = parser.any_of(0).map_err(fail)?;
        match parser.peek() {
            None => Ok(TagQuery(node)),
            Some(c) => Err(fail(format!("unexpected '{c}'"))),
        }
    }
}

impl TagQuery {
    /// The names in the query, without those that contain `*`.
    pub fn names(&self) -> Vec<&str> {
        let mut names = Vec::new();
        self.0.collect_names(&mut names);
        names
    }
}

impl Node {
    fn matches(&self, tags: &[&str]) -> bool {
        match self {
            Node::Pattern(pattern) => tags.iter().any(|tag| matches_pattern(pattern, tag)),
            Node::Not(a) => !a.matches(tags),
            Node::And(a, b) => a.matches(tags) && b.matches(tags),
            Node::Or(a, b) => a.matches(tags) || b.matches(tags),
        }
    }

    fn collect_names<'a>(&'a self, names: &mut Vec<&'a str>) {
        match self {
            Node::Pattern(pattern) if pattern.contains('*') => {}
            Node::Pattern(name) => names.push(name),
            Node::Not(a) => a.collect_names(names),
            Node::And(a, b) | Node::Or(a, b) => {
                a.collect_names(names);
                b.collect_names(names);
            }
        }
    }
}

/// Compares text with a pattern in which `*` stands for any characters.
pub fn matches_pattern(pattern: &str, text: &str) -> bool {
    let Some((start, rest)) = pattern.split_once('*') else {
        return pattern == text;
    };
    let Some(mut text) = text.strip_prefix(start) else {
        return false;
    };
    let mut parts: Vec<&str> = rest.split('*').collect();
    let end = parts.pop().unwrap_or_default();
    for part in parts {
        match text.find(part) {
            Some(at) => text = &text[at + part.len()..],
            None => return false,
        }
    }
    text.ends_with(end)
}

struct Parser<'a> {
    rest: &'a str,
}

impl Parser<'_> {
    /// Keeps malicious input from exhausting the stack.
    const MAX_DEPTH: usize = 50;

    fn peek(&mut self) -> Option<char> {
        self.rest = self.rest.trim_start();
        self.rest.chars().next()
    }

    fn take(&mut self, wanted: &[char]) -> bool {
        match self.peek() {
            Some(c) if wanted.contains(&c) => {
                self.rest = &self.rest[c.len_utf8()..];
                true
            }
            _ => false,
        }
    }

    fn any_of(&mut self, depth: usize) -> Result<Node, String> {
        let mut node = self.all_of(depth)?;
        while self.take(&['|', ',']) {
            node = Node::Or(Box::new(node), Box::new(self.all_of(depth)?));
        }
        Ok(node)
    }

    fn all_of(&mut self, depth: usize) -> Result<Node, String> {
        let mut node = self.single(depth)?;
        while self.take(&['&']) {
            node = Node::And(Box::new(node), Box::new(self.single(depth)?));
        }
        Ok(node)
    }

    fn single(&mut self, depth: usize) -> Result<Node, String> {
        if depth > Self::MAX_DEPTH {
            return Err("it is nested too deeply".to_owned());
        }
        if self.take(&['!']) {
            return Ok(Node::Not(Box::new(self.single(depth + 1)?)));
        }
        if self.take(&['(']) {
            let node = self.any_of(depth + 1)?;
            return if self.take(&[')']) {
                Ok(node)
            } else {
                Err("a ')' is missing".to_owned())
            };
        }
        let found = self.peek();
        let end = self
            .rest
            .find(|c| !is_name_char(c) && c != '*')
            .unwrap_or(self.rest.len());
        if end == 0 {
            return Err(match found {
                Some(c) => format!("unexpected '{c}'"),
                None => "a tag name is missing".to_owned(),
            });
        }
        let (name, rest) = self.rest.split_at(end);
        self.rest = rest;
        Ok(Node::Pattern(name.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(query: &str, tags: &[&str]) -> bool {
        query.parse::<TagQuery>().unwrap().0.matches(tags)
    }

    #[test]
    fn queries_combine_tags() {
        assert!(matches("top", &["top", "panel"]));
        assert!(!matches("top", &["topmost"]));
        assert!(matches("top | front", &["front"]));
        assert!(matches("top,front", &["front"]));
        assert!(matches("side & !panel", &["side"]));
        assert!(!matches("side & !panel", &["side", "panel"]));
        // And binds more tightly than or
        assert!(matches("a | b & c", &["a"]));
        assert!(!matches("(a | b) & c", &["a"]));
        assert!(matches("!*", &[]) && !matches("!*", &["a"]));
    }

    #[test]
    fn patterns_match_any_characters() {
        for (pattern, text, expected) in [
            ("side*", "side12", true),
            ("side*", "side", true),
            ("side*", "inside", false),
            ("*side", "inside", true),
            ("*", "anything", true),
            ("a*b*c", "a-b-b-c", true),
            ("a*b*c", "acb", false),
            ("a*a", "a", false),
        ] {
            assert_eq!(matches_pattern(pattern, text), expected, "{pattern} {text}");
        }
    }

    #[test]
    fn query_errors_name_the_problem() {
        let problem = |query: &str| query.parse::<TagQuery>().unwrap_err().problem;
        assert_eq!(problem(""), "a tag name is missing");
        assert_eq!(problem("top |"), "a tag name is missing");
        assert_eq!(problem("(top"), "a ')' is missing");
        assert_eq!(problem("top front"), "unexpected 'f'");
        assert_eq!(problem("top + front"), "unexpected '+'");
        assert_eq!(problem(&"!".repeat(100_000)), "it is nested too deeply");
    }

    #[test]
    fn names_from_files_become_valid() {
        assert_eq!(to_tag_name(" Holz (hell) ").unwrap(), "Holz__hell_");
        assert_eq!(to_tag_name("  "), None);
    }
}
