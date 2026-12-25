# Working on eSync

- **Every change people can notice gets a note.** Add one file, `src/notes/<YYYY-MM-DD>-<short-name>.json`, in the same pull request. eSync shows new notes once, at the first start after an update.

  ```json
  {
    "kind": "new",
    "title": "A menu on every song",
    "text": "The three dots beside a song add it to the queue or take you to its album, artist or folder.",
    "on": ["computer"]
  }
  ```

  - `kind`: `new` or `fixed`.
  - `title`: what they can do now, or what works again, in a few words. `text`: one or two short sentences: what it does and where to find it.
  - `on`: leave it out when the change is everywhere; otherwise any of `computer`, `phone`, `windows`, `macos`, `linux`, `android`, `ios`.
  - Readers aren't developers: no version or pull request numbers, no code words, no names of people.
  - No note for work nobody would notice (cleanups, builds, small tuning). For more work on something released in the last day or two, edit its note's wording instead of adding another; keep the file name, or everyone sees it again.
- Before merging, run `npm run build`, and `cargo test` for Rust changes. Pull requests aren't built on GitHub, so a mistake only shows after the merge.
- This repository's contents are published. Keep personal names, paths and account details out of files and commit titles.
