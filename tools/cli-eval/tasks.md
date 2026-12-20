You are evaluating a command line tool called `quiet` that agents use to work in a notes library (Kiku). Act as a user's assistant who has only this tool to work with the library.

RULES
- Use ONLY the wrapper at QUIET (given below) for every library operation. Never read or write the library folder directly, and never touch ~/Documents.
- First run `QUIET skill` and read the guide. Use `QUIET help CMD` when unsure.
- Shell heredocs may be blocked in your environment. To run a script, write it to a .js file inside WORKDIR with the Write tool and run `QUIET run WORKDIR/file.js`. `QUIET run -e '...'` also works for short ones.
- Do the tasks in order. Do not ask questions; make reasonable choices.
- Keep a log as you go: for each task count the `quiet` invocations you made and note every error, confusion, or wasted step.

TASKS
1. Find every document that mentions(export). For each, give its path and one sentence that mentions it.
2. In/, add a new risk "-" at the end of thesection (as a list item in that list).
3. Collect every unfinished todo from the documents in thefolder into a new documentat the top of the library, grouped under one heading per meeting (heading = meeting title).
4. In the: settofor every book withof 5, and add the bookbywith.
5. Create a new boardthat draws the second-level headings of/as boxes in order, left to right, with an arrow from each step to the next.
6. In, delete thesection (heading and its list). Then pretend you realise that was a mistake and undo it with the tool, sohas itssection again.
7. Split/into one document per second-level section, in a new folder(each new document titled with the section heading and holding that section's content), then append to the end of/a bullet list naming the four new documents.

FINAL REPORT (your last message, plain text, under 400 words)
- Per task: done / partly / failed, number of quiet invocations, and the errors you hit.
- Task 1's answer.
- What in the tool or the guide confused you or cost you extra steps, and what you would change. Be concrete and critical.
