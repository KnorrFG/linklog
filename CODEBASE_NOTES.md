# Linklog codebase notes

`linklog` is a small Rust CLI/library for saving links in a local SQLite database. The binary is named `llg`.

## Main flow

- `src/main.rs` defines the Clap CLI and subcommands:
  - `llg add <link> [-t title] [-d description] [-g tag ...]`
  - `llg ls`
  - `llg lstags`
  - `llg rm <id>`
- On startup it looks for `$XDG_CONFIG_HOME/linklog.toml` via `dirs::config_dir()`.
- If the config file is missing, it writes the default config and exits.
- If the config exists, it loads it, constructs `LinkLog`, parses CLI args, and dispatches to the matching method.

## Configuration

`src/config.rs` defines:

- `Config { db_path: PathBuf, editor_command: String }`
- `load(path)`, which reads TOML, deserializes kebab-case fields, and expands a leading `~/` in `db_path`.
- `get_default()`, currently:
  - `db-path = "~/Sync/unsorted/linklog.db"`
  - `editor-command = "hx {}"`

`editor_command` must contain `{}` where the temporary edit file path should be substituted.

## LinkLog library API

`src/lib.rs` contains the public `LinkLog` type and the internal `Entry` shape.

- `LinkLog::add_link` either:
  - directly stores the link when title, description, and at least one tag are all supplied, or
  - fetches a title if needed, writes an editable template to a temp file, opens the configured editor, reads the edited file, and parses it.
- Edited entry format is:
  1. title
  2. link
  3. whitespace-separated tags
  4. remaining lines as description
- Links and titles may not contain newlines; at least one tag is required when parsing edited text.
- `list` prints entries in a `comfy-table` table sized to the terminal when possible.
- `rm` removes one entry by SQLite rowid.
- `list_tags` prints all tag names, one per line.

## Database layer

`src/db.rs` owns SQLite access through `Db { connection }`.

- `open(db_path)` creates parent directories and initializes tables if the database file does not already exist.
- Schema is three tables with implicit SQLite rowids:
  - `entries(link, title, description)`
  - `tags(name)`
  - `tag_assignments(tag_id, entry_id)`
- `add_entry` rejects duplicate links, inserts the entry, creates missing tags, and inserts tag assignments in one transaction.
- `get_entries` loads entries and then loads tags per entry.
- `rm_entry_with_id` deletes the entry and assignments, then removes tags that are no longer used.
- `get_tags` returns all tag names.
- The module has an in-memory unit test for add/list/remove/tag cleanup behavior.

## Things to remember before answering

- This repository currently has no README; this file is the quick orientation map.
- The project is intentionally small and direct. Prefer local, readable changes over abstractions.
- There are user working-copy changes in core files; avoid overwriting them unless explicitly asked.
