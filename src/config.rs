use std::{
    env, fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, anyhow};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Config {
    pub db_path: PathBuf,
    pub editor_command: String,
}

pub fn load(p: &Path) -> Result<Config> {
    let src = fs::read_to_string(p).context("loading config")?;
    let mut res: Config = toml::from_str(&src).context("Parsing Config")?;
    if res.db_path.starts_with("~/") {
        let components = res.db_path.components().collect::<Vec<_>>();
        let mut new_path = env::home_dir().ok_or(anyhow!("Can't get home dir"))?;
        for component in &components[1..] {
            new_path.push(component);
        }
        res.db_path = new_path;
    }
    Ok(res)
}

pub fn get_default() -> &'static str {
    "db-path = \"~/Sync/unsorted/linklog.db\"\n\
     editor-command = \"hx {}\"
    "
}
