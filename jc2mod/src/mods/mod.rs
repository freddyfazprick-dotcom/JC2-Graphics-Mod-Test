//! Feature modules. Each one reads its own switch from JC2Mod.ini and installs its hooks.
pub mod bootprof;
pub mod crtguard;
pub mod dialogs;
pub mod quitwatch;
pub mod nocuda;
mod skip_logos;
mod filerace;
mod quitflag;

use crate::config::Config;
use crate::map::Map;

pub fn install_all(cfg: &Config, map: &'static Map) {
    filerace::install(cfg, map);
    quitflag::install(cfg, map);
    skip_logos::install(cfg, map);
}
