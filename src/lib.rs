use std::{
    env, fs,
    io::{self, IsTerminal},
    path::Path,
    time::{self, Duration},
};

use anyhow::{Context, Result, anyhow, ensure};
use comfy_table::{ContentArrangement, Table, modifiers::UTF8_ROUND_CORNERS, presets::UTF8_FULL};
use regex::Regex;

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

impl Entry {
    pub fn tag_string(&self) -> String {
        self.tags.join(" ")
    }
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
            && !tags.is_empty()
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

        let mut db = self.open_db()?;
        db.add_entry(&entry).context("adding entry to db")?;

        Ok(())
    }

    fn open_db(&self) -> Result<db::Db, anyhow::Error> {
        db::open(&self.config.db_path).context("opening database")
    }

    fn run_editor_command(&self, tmp_file_path: &Path) -> Result<()> {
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

    pub fn list(&self, search: Option<String>, fixed_strings: bool, tags: Vec<String>) -> Result<()> {
        let db = self.open_db()?;
        let entries = db.get_entries().context("Getting entries")?;
        let entries = filter_entries(entries, search.as_deref(), fixed_strings, &tags)?;

        if io::stdout().is_terminal() {
            print_entry_table(entries);
        } else {
            for (id, entry) in entries {
                println!("{id}\t{}\t{}\t{}", entry.title, entry.tag_string(), entry.link);
            }
        }

        Ok(())
    }

    pub fn rm(&self, id: u64) -> Result<()> {
        let mut db = self.open_db()?;
        db.rm_entry_with_id(id)?;
        Ok(())
    }

    pub fn list_tags(&self) -> Result<()> {
        let db = self.open_db()?;
        let tags = db.get_tags().context("Querying tags")?;

        if io::stdout().is_terminal() {
            print_tag_table(tags);
        } else {
            for (tag, usage_count) in tags {
                println!("{tag}\t{usage_count}");
            }
        }

        Ok(())
    }
}

fn filter_entries(
    entries: Vec<(u64, Entry)>,
    search: Option<&str>,
    fixed_strings: bool,
    tags: &[String],
) -> Result<Vec<(u64, Entry)>> {
    let entries = entries
        .into_iter()
        .filter(|(_, entry)| tags.iter().all(|tag| entry.tags.contains(tag)))
        .collect::<Vec<_>>();

    if let Some(search) = search.filter(|search| !search.is_empty()) {
        if fixed_strings {
            Ok(entries
                .into_iter()
                .filter(|(_, entry)| {
                    entry.link.contains(search) || entry.description.contains(search)
                })
                .collect())
        } else {
            let search = Regex::new(search).context("Parsing search regex")?;
            Ok(entries
                .into_iter()
                .filter(|(_, entry)| {
                    search.is_match(&entry.link) || search.is_match(&entry.description)
                })
                .collect())
        }
    } else {
        Ok(entries)
    }
}

fn print_entry_table(entries: Vec<(u64, Entry)>) {
    let mut table = Table::new();
    table
        .set_header(vec!["Id", "Title", "Tags", "Link"])
        .load_preset(UTF8_FULL)
        .apply_modifier(UTF8_ROUND_CORNERS)
        .set_content_arrangement(ContentArrangement::Dynamic);

    if let Some((w, _)) = term_size::dimensions() {
        table.set_width(w as u16);
    }

    for (id, entry) in entries {
        let tag_string = entry.tag_string();
        table.add_row(vec![id.to_string(), entry.title, tag_string, entry.link]);
    }

    println!("{table}");
}

fn print_tag_table(tags: Vec<(String, u64)>) {
    let mut table = Table::new();
    table
        .set_header(vec!["Tag", "Count"])
        .load_preset(UTF8_FULL)
        .apply_modifier(UTF8_ROUND_CORNERS)
        .set_content_arrangement(ContentArrangement::Dynamic);

    if let Some((w, _)) = term_size::dimensions() {
        table.set_width(w as u16);
    }

    for (tag, usage_count) in tags {
        table.add_row(vec![tag, usage_count.to_string()]);
    }

    println!("{table}");
}

fn parse_text(content: &str) -> Result<Entry> {
    let lines = content
        .lines()
        .filter(|line| !line.starts_with("# linklog:"))
        .collect::<Vec<_>>();
    ensure!(lines.len() >= 3, "File doesn't have enough lines");
    let title = lines[0].trim().into();
    let link = lines[1].trim().into();
    let tags = lines[2]
        .split_whitespace()
        .map(String::from)
        .collect::<Vec<_>>();
    ensure!(!tags.is_empty(), "You must define at least one tag");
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
        "# linklog: title\n{title}\n# linklog: link\n{link}\n# linklog: tags, separated by spaces\n{}\n# linklog: description, optional; all following non-comment lines are used\n\n{}",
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
        let end = html.find(title_e)?;
        if start < end {
            Some(html[start..end].to_string())
        } else {
            None
        }
    }();
    title.ok_or(anyhow!("Can't find title in html"))
}
