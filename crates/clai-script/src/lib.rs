//! Luau host and the script API used by agents.

use mlua::{Lua, VmState};
use std::time::{Duration, Instant};

/// Checks that scripts run, have no operating system access and can be stopped.
/// Used by `clai doctor`.
pub fn self_check() -> Result<String, String> {
    check_sandbox().map_err(|e| format!("Luau: {e}"))?;
    Ok("Luau".to_owned())
}

fn check_sandbox() -> mlua::Result<()> {
    let lua = Lua::new();
    lua.sandbox(true)?;

    let isolated: bool = lua.load("return io == nil and os.execute == nil").eval()?;
    if !isolated {
        return Err(mlua::Error::runtime(
            "the sandbox exposes the operating system",
        ));
    }

    let start = Instant::now();
    lua.set_interrupt(move |_| {
        if start.elapsed() < Duration::from_millis(20) {
            Ok(VmState::Continue)
        } else {
            Err(mlua::Error::runtime("time limit"))
        }
    });
    match lua.load("while true do end").exec() {
        Err(e) if e.to_string().contains("time limit") => Ok(()),
        Err(e) => Err(e),
        Ok(()) => Err(mlua::Error::runtime("an endless loop ended by itself")),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn self_check_passes() {
        super::self_check().unwrap();
    }
}
