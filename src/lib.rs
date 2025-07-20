use std::{
    env, fs,
    time::{self, Duration},
};

use anyhow::{Context, Result, anyhow, ensure};

pub mod config;
mod db;

pub struct LinkLog {
    config: config::Config,
}

#[derive(Debug, PartialEq)]
struct Entry {
    link: String,
    title: String,
    description: String,
    tags: Vec<String>,
}

impl LinkLog {
    pub fn new(config: config::Config) -> Self {
        Self { config }
    }

    pub fn add_link(
        &self,
        link: String,
        title: Option<String>,
        description: Option<String>,
        tags: Vec<String>,
    ) -> Result<()> {
        println!("Trying to fetch title ...");
        let entry = if let Some(title) = &title
            && let Some(description) = &description
            && tags.len() > 0
        {
            Entry {
                link,
                title: title.into(),
                description: description.into(),
                tags,
            }
        } else {
            let title = title.unwrap_or_else(|| fetch_title(&link).ok().unwrap_or_default());
            let content = populate_template(&title, &link, &description, &tags);
            let tmp_file_path = env::temp_dir().join(format!(
                "linklog-tmpfile-{}",
                time::SystemTime::now()
                    .duration_since(time::UNIX_EPOCH)
                    .context("Getting time")?
                    .as_secs()
            ));
            fs::write(&tmp_file_path, content)
                .with_context(|| format!("Writing tmpfile to {tmp_file_path:?}"))?;
            self.run_editor_command(&tmp_file_path)?;
            let content = fs::read_to_string(&tmp_file_path).with_context(|| {
                format!("Reading tmp file after it was edited at: {tmp_file_path:?}")
            })?;
            parse_text(&content).context("Parsing edited text")?
        };

        ensure!(
            !entry.link.contains("\n") && !entry.title.contains("\n"),
            "Link and title must not contain newlines"
        );

        let mut db = db::open(&self.config.db_path).context("opening database")?;
        db.add_entry(&entry).context("adding entry to db")?;

        Ok(())
    }

    fn run_editor_command(&self, tmp_file_path: &std::path::PathBuf) -> Result<()> {
        let exit_status = subprocess::Exec::shell(
            self.config
                .editor_command
                .replace("{}", &tmp_file_path.to_string_lossy()),
        )
        .join()
        .context("Running editor command in shell")?;
        ensure!(
            exit_status.success(),
            "Editor didn't exit cleanly, aborting"
        );
        Ok(())
    }
}

fn parse_text(content: &str) -> Result<Entry> {
    let lines = content.lines().collect::<Vec<_>>();
    ensure!(lines.len() >= 3, "File doesn't have enough lines");
    let link = lines[0].trim().into();
    let title = lines[1].trim().into();
    let tags = lines[2]
        .split_whitespace()
        .map(String::from)
        .collect::<Vec<_>>();
    ensure!(tags.len() >= 1, "You must define at least one tag");
    let description = lines[3..].join("\n");
    Ok(Entry {
        link,
        title,
        description,
        tags,
    })
}

fn populate_template(
    title: &str,
    link: &str,
    description: &Option<String>,
    tags: &[String],
) -> String {
    format!(
        "{title}\n{link}\n{}\n\n{}",
        tags.join(" "),
        description.as_deref().unwrap_or("")
    )
}

fn fetch_title(link: &str) -> Result<String> {
    let client = reqwest::blocking::ClientBuilder::new()
        .timeout(Some(Duration::from_secs(5)))
        .build()?;
    let html = client.get(link).send()?.text()?;
    let title_s = "<title>";
    let title_e = "</title>";
    let title = || -> Option<String> {
        let start = html.find(title_s)? + title_s.len();
        let end = html.find(title_e)? + title_e.len();
        if start < end {
            Some(html[start..end].to_string())
        } else {
            None
        }
    }();
    title.ok_or(anyhow!("Can't find title in html"))
}
