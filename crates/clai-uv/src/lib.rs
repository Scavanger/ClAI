//! UV unwrapping, packing and UV analysis.

/// Runs the bundled atlas library on a small mesh. Used by `clai doctor`.
pub fn self_check() -> Result<String, String> {
    let positions = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let result =
        clai_xatlas::unwrap_triangles(&positions, &[0, 1, 2]).map_err(|e| e.to_string())?;
    match result.chart_count {
        1 => Ok("xatlas".to_owned()),
        n => Err(format!("xatlas made {n} charts from one triangle")),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn self_check_passes() {
        super::self_check().unwrap();
    }
}
