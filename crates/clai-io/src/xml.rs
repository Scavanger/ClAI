//! Reading XML.

use crate::IoError;
use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

/// Deeper files are not made by real programs.
const MAX_DEPTH: usize = 256;

fn damaged(error: &dyn std::fmt::Display) -> IoError {
    IoError(format!("the file is damaged: {error}"))
}

pub enum Step<'a> {
    Start(&'a str, &'a BytesStart<'a>),
    Text(&'a str),
    End(&'a str),
}

/// Goes through all elements of a file. Names have no prefix.
pub fn elements(
    bytes: &[u8],
    mut visit: impl FnMut(Step) -> Result<(), IoError>,
) -> Result<(), IoError> {
    let text = std::str::from_utf8(bytes).map_err(|error| damaged(&error))?;
    let mut reader = Reader::from_str(text);
    loop {
        match reader.read_event().map_err(|error| damaged(&error))? {
            Event::Start(element) => {
                visit(Step::Start(element.local_name().as_ref(), &element))?;
            }
            Event::Empty(element) => {
                let name = element.local_name();
                visit(Step::Start(name.as_ref(), &element))?;
                visit(Step::End(name.as_ref()))?;
            }
            Event::Text(text) => visit(Step::Text(&text))?,
            Event::End(element) => visit(Step::End(element.local_name().as_ref()))?,
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

/// An attribute by its name without prefix.
pub fn attribute(element: &BytesStart, name: &str) -> Result<Option<String>, IoError> {
    for attribute in element.attributes().with_checks(false) {
        let attribute = attribute.map_err(|error| {
            let element = element.local_name();
            damaged(&format!("{}: {error}", element.as_ref()))
        })?;
        if attribute.key.local_name().as_ref() == name {
            let value = attribute.normalized_value(XmlVersion::Implicit1_0);
            return Ok(Some(value.map_err(IoError::new)?.into_owned()));
        }
    }
    Ok(None)
}

/// An element with everything in it, for formats whose parts refer to each other.
#[derive(Default)]
pub struct Element {
    pub name: String,
    attributes: Vec<(String, String)>,
    pub text: String,
    pub children: Vec<Element>,
}

impl Element {
    /// Reads a whole file and returns its outermost element.
    pub fn read(bytes: &[u8]) -> Result<Self, IoError> {
        // The last one is not closed yet
        let mut open = vec![Self::default()];
        elements(bytes, |step| {
            match step {
                Step::Start(name, element) => {
                    if open.len() > MAX_DEPTH {
                        return Err(damaged(&"its elements are nested too deeply"));
                    }
                    let mut new = Self {
                        name: name.to_owned(),
                        ..Self::default()
                    };
                    for attribute in element.attributes().with_checks(false) {
                        let attribute = attribute.map_err(|error| damaged(&error))?;
                        let value = attribute.normalized_value(XmlVersion::Implicit1_0);
                        let value = value.map_err(|error| damaged(&error))?;
                        let key = attribute.key.local_name().as_ref().to_owned();
                        new.attributes.push((key, value.into_owned()));
                    }
                    open.push(new);
                }
                Step::Text(text) => {
                    if let Some(element) = open.last_mut() {
                        element.text.push_str(text);
                    }
                }
                Step::End(_) => {
                    let closed = open.pop();
                    if let Some((closed, above)) = closed.zip(open.last_mut()) {
                        above.children.push(closed);
                    }
                }
            }
            Ok(())
        })?;
        let root = open.pop().and_then(|mut file| file.children.pop());
        match root {
            Some(root) if open.is_empty() => Ok(root),
            _ => Err(damaged(&"it ends too early")),
        }
    }

    pub fn attribute(&self, name: &str) -> Option<&str> {
        let found = self.attributes.iter().find(|(key, _)| key == name);
        found.map(|(_, value)| value.as_str())
    }

    /// The elements with this name directly in this one.
    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> {
        self.children.iter().filter(move |child| child.name == name)
    }

    /// The first element at the end of a path of names.
    pub fn find(&self, path: &[&str]) -> Option<&Element> {
        let mut found = self;
        for name in path {
            found = found.children.iter().find(|child| child.name == *name)?;
        }
        Some(found)
    }
}
