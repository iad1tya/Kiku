---
name: kiku
description: Read, search, edit and organize the user's Kiku notes library (documents, Markdown notes, boards, databases — 数据库) with the `kiku-cli` command line tool. Use it whenever a task touches the user's notes or knowledge base — "my notes", "my library", "Kiku", 笔记, 笔记库, 文档库, 知识库, 周报, 会议纪要, 待办, 数据库 — to find or summarize something in them, write a new note, update or reorganize existing ones, collect todos, query or fill a data table, draw a diagram on a board, or read, answer and resolve the comments the user left on a document (评论, 批注, "address my comments", "处理批注"). Edit the library through `kiku-cli`, not by writing its files directly.
---

# Kiku: the user's notes library

Kiku keeps notes as plain files in the folders the user opened in it:
`.xml` documents, `.md` notes, `.excalidraw` boards and `.sqlite` 数据库. The
user edits them in the app; you work on the same files with `kiku-cli`, which
keeps them valid, rewrites links when a document moves, keeps every replaced
text as a version, and refuses to overwrite a change made since you read.

## First: is `kiku-cli` there?

Run `kiku-cli version`. If it is not found, it ships inside the Kiku app:

- **macOS**: ask the user to click Settings › Agent › Install Command (设置 › Agent › 安装命令行工具; Agent Connector in 0.2.0) in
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
  the latest Kiku from https://kiku and open it once.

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
```

Paths start at a top folder's name (`Kiku.md/工作/周报`, extension optional);
a title only one document has works too. New content is Markdown;
`[[path or title]]` links another document. Reads print the document's
**rev**: pass it back with `--expect-rev REV` when you write. Every write
takes `--dry-run`. Use `kiku-cli run` instead of many commands when the steps
do not need your judgement in between.

**数据库.** Rows have ids (`r12`); values are text as the app shows them and
are written as if pasted.

```
kiku-cli table 书单                                      tables, views, fields and rows
kiku-cli table 书单 --view 在读 --where '评分 >= 8' --sort 评分:desc --fields 书名,评分
kiku-cli table 书单 --group 状态 --stats --as md         grouped, with each column's 统计
kiku-cli table add 书单 --set 书名=三体 --set 状态=在读
kiku-cli table update 书单 --where '状态 = 想读' --set 状态=在读 --dry-run
kiku-cli table delete 书单 r12
kiku-cli table field add 书单 评分 --type rating          fields, views, tables: kiku-cli help table
```

**评论 (comments) and 批注.** The user selects words in Kiku and comments
on them; you read the open comments, make the change each asks for, reply
under your own name and resolve it:

```
kiku-cli comments 周报                    open comments: id, the block ref, the words, every reply
kiku-cli comments --in 项目               every document's in a folder (none: the whole library); --status all
kiku-cli read 周报#2~xs96                 the block a comment is on (refs are in the listing)
kiku-cli comment reply 周报 cl9w7ikg5flx2 '已改：补上了延误原因' --author Claude
kiku-cli comment solve 周报 cl9w7ikg5flx2 --author Claude
kiku-cli comment 周报#2 '这个数字有出处吗？' --quote 两周 --author Claude   a comment of your own on those words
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
- Never write the library's files directly, and leave its `.kiku-cli/` folder alone.
