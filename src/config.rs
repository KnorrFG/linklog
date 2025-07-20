use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub db_path: PathBuf,
    pub editor_command: String,
}

pub fn load(p: &Path) -> Result<Config> {
    let src = fs::read_to_string(p).context("loading config")?;
    toml::from_str(&src).context("Parsing Config")
}

pub fn get_default() -> &'static str {
    "db-path = \"~/Sync/unsorted/linklog.db\"\n\
     editor-command = \"hx {}\"
    "
}
