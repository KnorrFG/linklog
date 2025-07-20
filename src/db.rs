use std::{fs, path::Path};

use anyhow::{Context, Result, anyhow, bail, ensure};
use rusqlite::Connection;

struct Db {
    connection: Connection,
}

pub(crate) fn open(db_path: &Path) -> Result<Db> {
    if !db_path.exists() {
        let parent_dir = db_path.parent().ok_or(anyhow!("Invalid db path"))?;
        fs::create_dir_all(parent_dir)
            .with_context(|| format!("Creating parent directory for db at: {parent_dir:?}"))?;
        let connection = Connection::open(db_path).context("Opening db file")?;
        let mut res = Db { connection };
        res.initialize_db().context("Initializing db")?;
        Ok(res)
    } else {
        let connection = Connection::open(db_path).context("Opening db file")?;
        Ok(Db { connection })
    }
}

impl Db {
    pub(crate) fn add_entry(&mut self, entry: &crate::Entry) -> Result<()> {
        if self
            .link_exists(&entry.link)
            .context("Checking for duplication")?
        {
            bail!("Link is already in db. Bailing.");
        }

        let tx = self
            .connection
            .transaction()
            .context("starting transaction")?;

        tx.execute(
            "
                insert into entries (link, title, description) values (?1, ?2, ?3)
            ",
            (&entry.link, &entry.title, &entry.description),
        )
        .context("Adding first query")?;

        let entry_id: usize = tx
            .query_one("SELECT last_insert_ROWID()", (), |row| Ok(row.get(0)?))
            .context("querying new entries rowid")?;

        for tag in &entry.tags {
            let id = self
                .get_tag_id(tag)
                .with_context(|| format!("Querying id for tag: {tag}"))?;
        }

        tx.commit().context("Running transaction")?;
        Ok(())
    }

    fn link_exists(&mut self, link: &str) -> Result<bool> {
        self.connection.query_one(
            "SELECT exists(SELECT 1 FROM users WHERE username = ?1) AS row_exists;",
            (link,),
            |row| Ok(row.get(0)? == 1),
        )??
    }

    fn initialize_db(&mut self) -> Result<()> {
        let Db { connection } = self;
        connection
            .execute(
                "CREATE TABLE entries ( link, title, description )",
                (), // empty list of parameters.
            )
            .context("Creating entries table")?;
        connection
            .execute(
                "CREATE TABLE tags ( name )",
                (), // empty list of parameters.
            )
            .context("Creating tags table")?;
        connection
            .execute(
                "CREATE TABLE tag_assignments ( tag_id, entry_id )",
                (), // empty list of parameters.
            )
            .context("Creating tag_assignments table")?;
        Ok(())
    }
}
