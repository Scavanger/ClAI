//! Colours that depend on the background. The model itself looks the same on all of them.

pub struct Theme {
    /// As a value of the image and not of the light.
    pub background: [u8; 3],
    pub axes: [(&'static str, [u8; 3]); 3],
    /// Lines on the ground, with opacity.
    pub grid: [u8; 4],
    /// Faces of wireframes.
    pub paper: [u8; 3],
    /// Sharp edges of wireframes.
    pub sharp_wire: [u8; 4],
    /// The other edges of wireframes.
    pub wire: [u8; 4],
}

/// For images.
pub static LIGHT: Theme = Theme {
    background: [240, 242, 245],
    axes: [
        ("x", [204, 52, 52]),
        ("y", [44, 140, 60]),
        ("z", [44, 92, 214]),
    ],
    grid: [120, 128, 138, 110],
    paper: [226, 229, 233],
    sharp_wire: [20, 38, 74, 255],
    wire: [44, 78, 140, 215],
};

/// For the preview window.
pub static DARK: Theme = Theme {
    background: [41, 44, 50],
    axes: [
        ("x", [240, 92, 92]),
        ("y", [104, 200, 116]),
        ("z", [98, 148, 255]),
    ],
    grid: [150, 160, 175, 75],
    paper: [58, 63, 72],
    sharp_wire: [222, 232, 248, 255],
    wire: [122, 156, 214, 215],
};
