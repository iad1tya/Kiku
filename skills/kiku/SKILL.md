---
name: kiku
description: Read, search, edit and organize the user's Kiku notes library (documents, Markdown notes, boards, databases) with the `kiku-cli` command line tool. Use it whenever a task touches the user's notes or knowledge base — "my notes", "my library", "Kiku", weekly reports, meeting notes, todos, databases — to find or summarize something in them, write a new note, update or reorganize existing ones, collect todos, query or fill a data table, draw a diagram on a board, or read, answer and resolve comments left on a document ("address my comments"). Edit the library through `kiku-cli`, not by writing its files directly.
---

# Kiku: the user's notes library

Kiku keeps notes as plain files in the folders the user opened in it:
`.xml` documents, `.md` notes, `.excalidraw` boards and `.sqlite` databases. The
user edits them in the app; you work on the same files with `kiku-cli`, which
keeps them valid, rewrites links when a document moves, keeps every replaced
text as a version, and refuses to overwrite a change made since you read.

## First: is `kiku-cli` there?

Run `kiku-cli version`. If it is not found, it ships inside the Kiku app:

- **macOS**: ask the user to click Settings › Agent › Install Command in
  Kiku (it links `kiku-cli` into `~/.local/bin`), or do it yourself:
  `mkdir -p ~/.local/bin && ln -sf /Applications/Kiku.app/Contents/MacOS/kiku-cli ~/.local/bin/kiku-cli`
  (the app may be in `~/Applications` instead). If `~/.local/bin` is not on
  the PATH, add `export PATH="$HOME/.local/bin:$PATH"` to `~/.zshrc` (or the
  user's shell profile) and call `~/.local/bin/kiku-cli` until a new shell.
- **Windows**: the installer puts `kiku-cli.exe` on the user's PATH (open a new
  terminal); otherwise it is in the install folder beside `kiku.exe`,
  `%LOCALAPPDATA%\Programs\kiku\` by default.
- **Linux**: `bin/kiku-cli` in the `.tar.gz` package; the AppImage runs it when
  called through a link named `kiku-cli` (`ln -sf /path/to/kiku-*.AppImage ~/.local/bin/kiku-cli`).
- No Kiku, or an app without `kiku-cli` in it: ask the user to download
  the latest Kiku from https://github.com/iad1tya/Kiku/releases/latest and open it once.

Then `kiku-cli ls` lists the folders the app has open: you are set.

## Commands

```
kiku-cli ls [FOLDER] [-r] [--kind doc|md|board|table]   what is there (no folder: the top folders)
kiku-cli find WORDS… [--in FOLDER]        documents holding every word, with matching blocks and refs
kiku-cli outline DOC                      headings with refs and sizes: read this before a long document
kiku-cli read DOC#REF --section           one section (refs look like #3~k7f2); the whole: kiku-cli read DOC
kiku-cli blocks DOC --kind todo --undone  blocks by kind, text, state
kiku-cli new TITLE [--in FOLDER] --md '…' a new document from Markdown (--kind md|board|table)
kiku-cli insert DOC --end-of HEADING --md '…'   add to a section (or --after REF, --start, --end)
kiku-cli replace DOC#REF --section --md '…'     rewrite a block or a heading's section
kiku-cli set DOC#REF --text '…' | --done  change one block
kiku-cli run script.js                    a JavaScript script against `lib`: many steps, one transaction
kiku-cli folders add PATH                 put a folder in the app's sidebar (where it is); folders remove NAME
kiku-cli open DOC#REF                     show the user a document in the app, at that block
kiku-cli render DOC [--out PATH]          render a document to a PNG image for visual inspection
kiku-cli window list | front | bounds     inspect and arrange Kiku app windows
```

Paths start at a top folder's name (`Kiku/Work/Weekly Report`, extension optional);
a title only one document has works too. New content is Markdown;
`[[path or title]]` links another document. Reads print the document's
**rev**: pass it back with `--expect-rev REV` when you write. Every write
takes `--dry-run`. Use `kiku-cli run` instead of many commands when the steps
do not need your judgement in between.

**Databases.** Rows have ids (`r12`); values are text as the app shows them and
are written as if pasted.

```
kiku-cli table Books                                       tables, views, fields and rows
kiku-cli table Books --view Reading --where 'Rating >= 8' --sort Rating:desc --fields Title,Rating
kiku-cli table Books --group Status --stats --as md        grouped, with each column's stats
kiku-cli table add Books --set Title=Dune --set Status=Reading
kiku-cli table update Books --where 'Status = ToRead' --set Status=Reading --dry-run
kiku-cli table delete Books r12
kiku-cli table field add Books Rating --type rating        fields, views, tables: kiku-cli help table
```

**Comments.** The user selects words in Kiku and comments
on them; you read the open comments, make the change each asks for, reply
under your own name and resolve it:

```
kiku-cli comments WeeklyReport            open comments: id, the block ref, the words, every reply
kiku-cli comments --in Projects           every document's in a folder (none: the whole library); --status all
kiku-cli read WeeklyReport#2~xs96         the block a comment is on (refs are in the listing)
kiku-cli comment reply WeeklyReport cl9w7ikg5flx2 'Updated: added delay reason' --author Claude
kiku-cli comment solve WeeklyReport cl9w7ikg5flx2 --author Claude
kiku-cli comment WeeklyReport#2 'Source for this number?' --quote "two weeks" --author Claude   a comment of your own on those words
```

Always pass `--author` with your own name (Claude, Codex…), so the user can
tell your replies from theirs. Read `references/guide.md`, "Comments", before
working through someone's comments.

For everything else (the script API, conditions and date ranges, boards,
history, imports) read `references/guide.md` next to this file, or run
`kiku-cli guide`; `kiku-cli help COMMAND` shows one command.

## Working in someone's library

These are the user's own notes; they may have the app open while you work.

- Read before you write: `outline`, then only the sections you need.
- Prefer adding over rewriting. Do not delete, move, rename, restore or
  rewrite whole sections of existing documents unless the user asked for it.
- For a change across several documents, or a large one, run it with
  `--dry-run` first and show the user the diff when it is not clearly what they asked.
- Put new documents where the user said; if they did not say, where related
  documents are, and tell them where.
- After writing, tell the user what changed: the paths, and what was added or changed.
- If you got it wrong, undo it: `kiku-cli history DOC`, then `kiku-cli restore DOC 1`.
- On `stale_ref`, `stale_rev` or `conflict` the document changed since you read
  it (the user may be typing in it): read it again and redo the edit; never force it.
- Never write the library's files directly, and leave its `.quiet/` folder alone.
