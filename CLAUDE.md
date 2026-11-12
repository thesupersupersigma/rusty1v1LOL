# rusty1v1LOL — rules for every Claude Code session

Private hobby project: a revival of 1v1.LOL rewritten in Rust (Bevy client,
authoritative Rust server, engine-free shared sim). Start with
`docs/map/README.md` (map of the original game) and `docs/port/` (port notes).
Task prompts live in `prompts/NN_name.md` (gitignored); when a prompt and this
file disagree, this file wins on git and safety, the prompt wins on the task.

## Git: you commit and tag; the user only pushes

The user runs `git push --follow-tags` himself. Your job is to leave every task
as clean commits plus one annotated tag.

1. **Start of session:** run `git status`. If there are uncommitted changes you
   did not make, do not commit them; list them in your final report.
2. **Commit as you go**, one commit per logical step that builds and passes its
   tests. Stage explicit paths (`git add crates/sim docs/port/x.md`), then check
   `git status` before committing so nothing from `ignored/` or `prompts/` and no
   secrets get in.
3. **Commit messages:** Conventional Commits, `type(scope): summary`, imperative,
   72 characters max. Types: `feat`, `fix`, `docs`, `test`, `refactor`, `perf`,
   `build`, `chore`. An optional body (blank line, then plain-English what/why)
   is welcome.
   **Never** put in a commit message or tag: any link or URL to a Claude session or
   claude.ai, "Generated with Claude Code" lines, `Co-Authored-By` trailers, or
   the user's real name. Author identity is already configured; do not change it.
4. **End of task:** after the final tests pass and the last commit is made, create
   an **annotated** tag named after the prompt number:
   `git tag -a task-03 -m "task 03: <one-line summary>"`.
   It must be annotated (`-a`): `git push --follow-tags` skips lightweight tags.
   If the tag already exists, stop and report; never move, delete or recreate tags.
5. **Never:** `push`, `pull`, `fetch`, add or change remotes, `--force` anything,
   `reset --hard`, `rebase`, `commit --amend`, `git config` changes, deleting
   branches or tags, `git clean`, or rewriting history. Work on the current
   branch (`master`) unless a prompt says otherwise.
6. **Final report:** list every commit (short hash + subject) and the tag.

## Always

- Never write the user's real name anywhere. Credit/author = `thesupersupersigma`
  (all lowercase). Crates: `authors = ["thesupersupersigma"]`, `publish = false`,
  no license field until the user decides.
- `ignored/` is read-only (original game, rips, decompiled code, bulk RE data),
  except for subfolders a task prompt explicitly allows you to create.
- Game art/audio/meshes stay in `ignored/assets/`. Committed game-derived data is
  numbers only, in `data/original/`. No decompiled C# in committed files.
- Never launch the original game or contact any JustPlay, Playtika, Photon,
  Steam, Twitch or other live endpoint.
- Do not install toolchains or system packages; crates via cargo are fine.
- Mark guesses as **(inferred)**. Cite `docs/map/*` sections for game values.
- Run tests/clippy before claiming they pass, and quote the real result.
- Final reports start with a short plain-English summary, then technical detail.
