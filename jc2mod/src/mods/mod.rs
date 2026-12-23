//! Feature modules. Each one reads its own switch from JC2Mod.ini and installs its hooks.
pub mod bootprof;
pub mod crtguard;
pub mod dialogs;
pub mod errorsweep;
pub mod quitwatch;
pub mod nocuda;
pub mod newsfeed;
pub mod gamestate;
pub mod remastercheck;
pub mod lights;
pub mod sceneprobe;
pub mod texguard;
pub mod aim;
pub mod player;
pub mod police;
pub mod moves;
pub mod ops;
mod skip_logos;
mod filerace;
mod quitflag;

use crate::config::Config;
use crate::map::Map;

/// Safe mode: only what keeps the game from crashing (diagnostics + the file-race fix).
pub fn install_fixes(cfg: &Config, map: &'static Map) {
    *crate::crashdump::EXIT_PROBE.lock().unwrap_or_else(|p| p.into_inner()) = Some((map.game_ptr, map.quit_byte_offset, map.app_state, map.app_flag));
    errorsweep::install(cfg, Some(map));
    filerace::install(cfg, map);
}

pub fn install_all(cfg: &Config, map: &'static Map) {
    install_fixes(cfg, map);
    quitflag::install(cfg, map);
    skip_logos::install(cfg, map);
    gamestate::install(cfg, map);
    lights::install(cfg, map);
    aim::install(cfg);
    police::install(cfg);
    ops::install(cfg);
}
