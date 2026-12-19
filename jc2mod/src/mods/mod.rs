//! Feature modules. Each one reads its own switch from JC2Mod.ini and installs its hooks.
pub mod bootprof;
pub mod crtguard;
pub mod nocuda;
mod skip_logos;

use crate::config::Config;
use crate::map::Map;

pub fn install_all(cfg: &Config, map: &'static Map) {
    skip_logos::install(cfg, map);
}
