//! The container of binary FBX files: records with values and other records in them.

use crate::IoError;
use flate2::Compression;
use flate2::write::ZlibEncoder;
use std::io::Write;

const VERSION: u32 = 7400;
/// Belongs to the time below. Some programs check whether both fit together.
pub const FILE_ID: [u8; 16] = [
    0x28, 0xb3, 0x2a, 0xeb, 0xb6, 0x24, 0xcc, 0xc2, 0xbf, 0xc8, 0xb0, 0x2a, 0xa9, 0x2b, 0xfc, 0xf1,
];
pub const TIME: &str = "1970-01-01 10:00:00:000";
const FOOTER_ID: [u8; 16] = [
    0xfa, 0xbc, 0xab, 0x09, 0xd0, 0xc8, 0xd4, 0x66, 0xb1, 0x76, 0xfb, 0x83, 0x1c, 0xf7, 0x26, 0x7e,
];
const END: [u8; 16] = [
    0xf8, 0x5a, 0x8c, 0x6a, 0xde, 0xf5, 0xd9, 0x7e, 0xec, 0xe9, 0x0c, 0xe3, 0x75, 0x8f, 0x29, 0x0b,
];
/// The header of a record without content, which marks the end of a list of records.
const LAST: [u8; 13] = [0; 13];
/// Shorter lists would not become smaller.
const MIN_COMPRESSED: usize = 128;

pub enum Value {
    Bool(bool),
    Int(i32),
    Long(i64),
    Float(f64),
    Text(String),
    Bytes(Vec<u8>),
    Ints(Vec<i32>),
    Floats(Vec<f64>),
}

impl From<i32> for Value {
    fn from(value: i32) -> Self {
        Self::Int(value)
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Self::Long(value)
    }
}

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<Vec<i32>> for Value {
    fn from(value: Vec<i32>) -> Self {
        Self::Ints(value)
    }
}

impl From<Vec<f64>> for Value {
    fn from(value: Vec<f64>) -> Self {
        Self::Floats(value)
    }
}

pub struct Record {
    name: &'static str,
    values: Vec<Value>,
    records: Vec<Record>,
}

impl Record {
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            values: Vec::new(),
            records: Vec::new(),
        }
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Adds a value.
    pub fn with(mut self, value: impl Into<Value>) -> Self {
        self.values.push(value.into());
        self
    }

    /// Adds a record with one value.
    pub fn field(self, name: &'static str, value: impl Into<Value>) -> Self {
        self.record(Record::new(name).with(value))
    }

    pub fn record(mut self, record: Record) -> Self {
        self.records.push(record);
        self
    }

    pub fn records(mut self, records: impl IntoIterator<Item = Record>) -> Self {
        self.records.extend(records);
        self
    }

    /// Writes the record, whose place in the file is the length of the bytes.
    fn write(&self, bytes: &mut Vec<u8>) -> Result<(), IoError> {
        let start = bytes.len();
        bytes.extend([0; 12]);
        bytes.push(self.name.len() as u8);
        bytes.extend(self.name.as_bytes());
        let values = bytes.len();
        for value in &self.values {
            value.write(bytes)?;
        }
        let size = bytes.len() - values;
        for record in &self.records {
            record.write(bytes)?;
        }
        if !self.records.is_empty() || self.values.is_empty() {
            bytes.extend(LAST);
        }
        let header = [bytes.len(), self.values.len(), size];
        for (place, number) in (start..).step_by(4).zip(header) {
            let number = u32::try_from(number).map_err(|_| {
                IoError::new("the file would be larger than 4 GB, which FBX does not allow")
            })?;
            bytes[place..place + 4].copy_from_slice(&number.to_le_bytes());
        }
        Ok(())
    }
}

impl Value {
    fn write(&self, bytes: &mut Vec<u8>) -> Result<(), IoError> {
        match self {
            Self::Bool(value) => bytes.extend([b'C', u8::from(*value)]),
            Self::Int(value) => {
                bytes.push(b'I');
                bytes.extend(value.to_le_bytes());
            }
            Self::Long(value) => {
                bytes.push(b'L');
                bytes.extend(value.to_le_bytes());
            }
            Self::Float(value) => {
                bytes.push(b'D');
                bytes.extend(value.to_le_bytes());
            }
            Self::Text(text) => block(bytes, b'S', text.as_bytes())?,
            Self::Bytes(content) => block(bytes, b'R', content)?,
            Self::Ints(list) => {
                let content = list.iter().flat_map(|n| n.to_le_bytes()).collect();
                array(bytes, b'i', list.len(), content)?;
            }
            Self::Floats(list) => {
                let content = list.iter().flat_map(|n| n.to_le_bytes()).collect();
                array(bytes, b'd', list.len(), content)?;
            }
        }
        Ok(())
    }
}

fn length(length: usize) -> Result<[u8; 4], IoError> {
    let length = u32::try_from(length);
    let length = length.map_err(|_| IoError::new("a mesh is too large for this format"))?;
    Ok(length.to_le_bytes())
}

fn block(bytes: &mut Vec<u8>, kind: u8, content: &[u8]) -> Result<(), IoError> {
    bytes.push(kind);
    bytes.extend(length(content.len())?);
    bytes.extend(content);
    Ok(())
}

fn array(bytes: &mut Vec<u8>, kind: u8, count: usize, content: Vec<u8>) -> Result<(), IoError> {
    let is_compressed = content.len() >= MIN_COMPRESSED;
    let content = match is_compressed {
        true => {
            let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
            encoder.write_all(&content).map_err(IoError::new)?;
            encoder.finish().map_err(IoError::new)?
        }
        false => content,
    };
    bytes.push(kind);
    bytes.extend(length(count)?);
    bytes.extend(u32::from(is_compressed).to_le_bytes());
    bytes.extend(length(content.len())?);
    bytes.extend(content);
    Ok(())
}

/// The whole file.
pub fn file(records: &[Record]) -> Result<Vec<u8>, IoError> {
    let mut bytes = b"Kaydara FBX Binary  \0\x1a\0".to_vec();
    bytes.extend(VERSION.to_le_bytes());
    for record in records {
        record.write(&mut bytes)?;
    }
    bytes.extend(LAST);
    bytes.extend(FOOTER_ID);
    bytes.extend([0; 4]);
    // Filled up to a multiple of 16, with at least one byte
    bytes.resize((bytes.len() + 1).next_multiple_of(16), 0);
    bytes.extend(VERSION.to_le_bytes());
    bytes.extend([0; 120]);
    bytes.extend(END);
    Ok(bytes)
}
