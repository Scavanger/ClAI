//! FBX. There is no public description of the format. What is written here is the smallest
//! file that common programs accept, in the binary version 7.4.

mod binary;
mod export;
mod import;

pub use export::export;
pub use import::import;

/// The number of an axis and its sign, as the settings of a file have them.
const AXES: [&str; 3] = ["CoordAxis", "UpAxis", "FrontAxis"];
