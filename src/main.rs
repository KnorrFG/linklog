use std::fs;

use anyhow::{Context, Result, anyhow};
use clap::{Parser, Subcommand};

use linklog::{LinkLog, config};

#[derive(Debug, Parser)]
#[command(version, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    subcommand: Command,
}

#[derive(Debug, Subcommand)]
/// Add a new link
enum Command {
    Add {
        /// The link to add
        link: String,

        #[arg(short, long)]
        /// A description.
        description: Option<String>,

        #[arg(short, long)]
        /// A title.
        title: Option<String>,

        #[arg(short = 'g', long)]
        /// A list of tags to apply
        tags: Vec<String>,
    },

    /// List entries
    Ls {
        #[arg(short = 'F', long)]
        /// Treat the search string as a literal string instead of a regex
        fixed_strings: bool,

        #[arg(short, long)]
        /// Only show entries with this tag. Can be passed multiple times.
        tags: Vec<String>,

        /// Search string matched against links and descriptions
        search: Option<String>,
    },

    /// List all tags
    Lstags {},

    /// Remove an entry
    Rm { id: u64 },
}

fn main() -> Result<()> {
    let conf_path = dirs::config_dir()
        .ok_or(anyhow!("Couldn't find config dir"))?
        .join("linklog.toml");
    let path_str = conf_path.to_string_lossy();

    if !conf_path.exists() {
        println!(
            "It seems you don't have a config yet. I'm creating a default config at: {path_str}.\n\
                  Please edit it as you see fit"
        );
        fs::write(&conf_path, config::get_default())
            .with_context(|| format!("Creating config at: {path_str}"))?;
    } else {
        let conf = config::load(&conf_path)
            .with_context(|| format!("Couldn't load config at: {path_str}"))?;
        let app = LinkLog::new(conf);
        let args = Cli::parse();
        // pager::Pager::with_pager("less -r").setup();

        match args.subcommand {
            Command::Add {
                link,
                description,
                title,
                tags,
            } => app.add_link(link, title, description, tags)?,
            Command::Ls {
                fixed_strings,
                tags,
                search,
            } => app.list(search, fixed_strings, tags)?,
            Command::Rm { id } => app.rm(id)?,
            Command::Lstags {} => app.list_tags()?,
        }
    }

    Ok(())
}
