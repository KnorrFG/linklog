use std::{fs, path::Path};

use anyhow::{Context, Result, anyhow, bail};
use rusqlite::{Connection, OptionalExtension, Transaction};

use crate::Entry;

pub struct Db {
    connection: Connection,
}

pub(crate) fn open(db_path: &Path) -> Result<Db> {
    if !db_path.exists() {
        let parent_dir = db_path.parent().ok_or(anyhow!("Invalid db path"))?;
        fs::create_dir_all(parent_dir)
            .with_context(|| format!("Creating parent directory for db at: {parent_dir:?}"))?;
        let connection = Connection::open(db_path).context("Opening db file")?;
        let res = Db { connection };
        res.initialize().context("Initializing db")?;
        Ok(res)
    } else {
        let connection = Connection::open(db_path).context("Opening db file")?;
        Ok(Db { connection })
    }
}

impl Db {
    pub fn get_entries(&self) -> Result<Vec<(u64, Entry)>> {
        let mut stmt = self
            .connection
            .prepare("select rowid, title, link, description from entries")
            .context("Preparing fetch all")?;
        let entry_data: Vec<(u64, String, String, String)> = stmt
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })?
            .map(|r| r.map_err(anyhow::Error::from))
            .collect::<Result<_>>()?;

        entry_data
            .into_iter()
            .map(|(id, title, link, description)| {
                let tags = self
                    .get_tags_for_entry_with_id(id)
                    .with_context(|| format!("Querying tags for entry '{id} - {link}'"))?;
                anyhow::Ok((
                    id,
                    Entry {
                        link,
                        title,
                        description,
                        tags,
                    },
                ))
            })
            .collect()
    }

    fn get_tags_for_entry_with_id(&self, id: u64) -> Result<Vec<String>> {
        let mut stmt = self.connection.prepare(
            "
            select name from
            tag_assignments right join tags on tags.rowid = tag_assignments.tag_id
            where entry_id = ?1",
        )?;
        stmt.query_map([id], |row| -> Result<String, _> { row.get(0) })?
            .map(|res| res.map_err(anyhow::Error::from))
            .collect()
    }

    pub(crate) fn add_entry(&mut self, entry: &crate::Entry) -> Result<()> {
        if self
            .link_exists(&entry.link)
            .context("Checking for duplication")?
        {
            bail!("Link is already in db. Bailing.");
        }

        let tx = self.mk_transaction()?;

        tx.execute(
            "insert into entries (link, title, description) values (?1, ?2, ?3)",
            (&entry.link, &entry.title, &entry.description),
        )
        .context("Adding first query")?;

        let entry_id: usize = tx
            .query_one("SELECT last_insert_ROWID()", (), |row| row.get(0))
            .context("querying new entries rowid")?;

        for tag in &entry.tags {
            let opt_tag_id =
                get_tag_id(&tx, tag).with_context(|| format!("Querying id for tag: {tag}"))?;

            let tag_id = if let Some(id) = opt_tag_id {
                id
            } else {
                tx.execute("insert into tags (name) values (?1)", (tag,))
                    .context("Adding tag")?;
                tx.query_one("SELECT last_insert_ROWID()", (), |row| row.get(0))
                    .context("querying new tag rowid")?
            };

            tx.execute(
                "insert into tag_assignments (tag_id, entry_id) values (?1, ?2)",
                (tag_id, entry_id),
            )
            .context("inserting tag assignment")?;
        }

        tx.commit().context("Running transaction")?;
        Ok(())
    }

    fn mk_transaction(&mut self) -> Result<Transaction<'_>, anyhow::Error> {
        self.connection.transaction().context("starting transaction")
    }

    fn link_exists(&mut self, link: &str) -> Result<bool> {
        let res = self.connection.query_one(
            "SELECT exists(SELECT 1 FROM entries WHERE link = ?1) AS row_exists;",
            (link,),
            |row| row.get(0).map(|x: u64| x == 1),
        );
        res.context("query link exists")
    }

    fn initialize(&self) -> Result<()> {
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

    pub(crate) fn rm_entry_with_id(&mut self, id: u64) -> Result<()> {
        let tag_ids = self
            .get_tag_ids_for_entry_with_id(id)
            .context("getting tag_ids")?;
        let tx = self.mk_transaction()?;
        tx.execute("delete from entries where rowid = ?1", (id,))
            .context("deleting entry")?;

        tx.execute("delete from tag_assignments where entry_id = ?1", (id,))
            .context("deleting tag assignments")?;

        for tag_id in tag_ids {
            if tag_is_unused(&tx, tag_id).context("Checking if tag is still in use")? {
                tx.execute("delete from tags where rowid = ?1", (tag_id,))
                    .context("removing tags")?;
            }
        }

        tx.commit().context("commiting transaction")?;
        Ok(())
    }

    fn get_tag_ids_for_entry_with_id(&self, id: u64) -> Result<Vec<u64>> {
        let mut stmt = self
            .connection
            .prepare(" select rowid from tag_assignments  where entry_id = ?1")?;
        stmt.query_map([id], |row| -> Result<u64, _> { row.get(0) })?
            .map(to_anyhow)
            .collect()
    }

    pub fn get_tags(&self) -> Result<Vec<(String, u64)>> {
        let mut stmt = self.connection.prepare(
            "
            select tags.name, count(tag_assignments.entry_id) as usage_count
            from tags
            join tag_assignments on tags.rowid = tag_assignments.tag_id
            group by tags.rowid, tags.name
            order by usage_count desc, tags.name asc
            ",
        )?;
        stmt.query_map([], |row| -> Result<(String, u64), _> {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .map(to_anyhow)
        .collect()
    }
}

fn to_anyhow<T, E>(res: Result<T, E>) -> Result<T>
where
    anyhow::Error: From<E>,
{
    res.map_err(anyhow::Error::from)
}

fn tag_is_unused(tx: &Transaction<'_>, tag_id: u64) -> Result<bool> {
    let res = tx.query_one(
        "SELECT exists(SELECT 1 FROM tag_assignments WHERE tag_id = ?1) AS row_exists;",
        (tag_id,),
        |row| row.get(0).map(|x: u64| x == 1),
    );
    Ok(!res.context("query tag usage exists")?)
}

fn get_tag_id(tx: &Transaction, tag: &str) -> Result<Option<u64>> {
    let opt_id = tx
        .query_one("select rowid from tags where name = ?1", (tag,), |row| row.get(0))
        .optional();
    opt_id.context("Querying tag id")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic() -> Result<()> {
        let connection = Connection::open_in_memory().context("Open in memory")?;
        let mut db = Db { connection };
        db.initialize().context("Initialize")?;

        let entry1 = Entry {
            link: "a link".into(),
            title: "a title".into(),
            description: "a descrpition".into(),
            tags: vec!["1".into(), "2".into()],
        };

        let entry2 = Entry {
            link: "b link".into(),
            title: "b title".into(),
            description: "b descrpition".into(),
            tags: vec!["2".into(), "3".into()],
        };

        db.add_entry(&entry1).context("Adding 1")?;
        db.add_entry(&entry2).context("Adding 2")?;

        let entries = db.get_entries().context("get all entries")?;
        assert_eq!(vec![(1, entry1), (2, entry2)], entries);
        assert_eq!(
            db.get_tags().context("Get tags before removal")?,
            vec![("2".into(), 2), ("1".into(), 1), ("3".into(), 1)]
        );

        db.rm_entry_with_id(2).context("rm entry2")?;
        assert_eq!(
            db.get_tags().context("Get tags")?,
            vec![("1".into(), 1), ("2".into(), 1)]
        );

        db.rm_entry_with_id(1).context("rm entry1")?;
        assert!(db.get_tags().context("Get tags 2")?.is_empty());

        Ok(())
    }
}
