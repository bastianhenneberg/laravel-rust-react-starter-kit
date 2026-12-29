# The example module

The kit comes with one module, **Notes**: a list of notes the team shares, to create, edit and delete. It is small on
purpose. It shows every piece a module of your own needs, each where it belongs.

| Piece | Where |
|---|---|
| The module: name, menu, icon, its switch and its routes | `src/modules/notes/mod.rs`, its line in `ALL` in `src/modules/mod.rs` |
| Pages and their handlers | `src/modules/notes/handlers/notes.rs`, `resources/js/pages/notes/` |
| Table and record | `database/migrations/notes/`, which the module's provider adds, and `src/models/note.rs` |
| What it does, for the pages and MCP alike | `src/actions/notes.rs` |
| Its permission | `MANAGE_NOTES` and the group `NOTES` in `src/permissions.rs` |
| MCP tools | `src/mcp/notes.rs`, the area `Area::Notes` in `src/mcp/mod.rs` |
| Audit log | `impl Auditable for Note` and `.audit::<Note>()` in `src/audit.rs` |
| Texts | the German of its pages, permission and toasts in `lang/de.json`, `lang-server/notes/` for its MCP tools and `lang-server/audit/` for its columns in the audit log |
| Tests | `tests/notes.rs`, `tests/mcp_notes.rs`, `tests/without_notes.rs`, `resources/js/tests/notes/` |
| Leaving it out of a build | the Cargo feature `notes`, behind which every piece above sits |

A module is open to whoever holds its permission, and only while it is switched on: switched off, its routes answer
404, its menu entry, MCP tools and permission disappear, and the administrator role no longer grants that permission.
Its data stays, and so do the permissions people were given: they count again once the module is back on.

The home page leads into the module someone used last, as long as it is still open to them, otherwise into the first
open one in the order of `ALL`. The sidebar shows the menu of the module one is in; the kit, with one module, has no
bar to switch between modules. An app with several returns one as `moduleBar` from
`resources/js/layouts/module-bar.tsx`: it gets the open modules, and the layout shows it in the page header while at
least one is open.

**Switching it off.** A super admin switches it under Super admin → Modules, for the whole installation. To start
without it, let `enabled()` in `src/modules/notes/mod.rs` return `false`.

**Leaving it out.** Build without the feature `notes` (`default` in `Cargo.toml`, see "Leaving out what you don't
use" in [development.md](development.md#leaving-out-what-you-dont-use)): nothing of it is in the program, its MCP
tools' texts aren't loaded and its pages aren't bundled. A database that had it
keeps the table, and its MCP area keeps its switch. Saving a role or an account in such a build drops the right
`notes.manage`, which the build doesn't know, as it drops any right no code declares: a later build with the notes
needs it granted again.

**Removing it.**

1. Delete `src/modules/notes/` and its line in `ALL`, `src/actions/notes.rs`, `src/models/note.rs` with its line in
   `src/models/mod.rs`, `src/mcp/notes.rs`, and `resources/js/pages/notes/`.
2. Remove `Area::Notes` from `src/mcp/mod.rs`, `MANAGE_NOTES` and `NOTES` from `src/permissions.rs`, and the note
   from `src/audit.rs`. The compiler lists what still refers to them.
3. The table: before your first deploy, delete `database/migrations/notes/`. After it, add a migration that drops
   `notes`; migrations only go forward.
4. Delete `lang-server/notes/` with `"notes"` in `SERVER_TEXTS` (`src/app.rs`) and in `tests/languages.rs`, the feature
   `notes` in `Cargo.toml`, the note tests, the parts of other tests behind `feature = "notes"`, and `with_notes()` and
   `note_keeper()` in `src/testing.rs`. The module system's own tests use a module of the tests,
   `src/modules/fixture.rs`, and stay.
5. Run `cargo run -- wayfinder:generate`, `cargo test`, `npm test` and `npm run types:check`. The translations test
   names the texts in `lang/` that no code uses any more; delete them.

**A module of your own.** Copy the pattern:

1. A folder `src/modules/<name>/` with its `MODULE` (name, title, icon, menu, the permission it needs, the permissions
   it brings) and a flag `module.<name>`, which is its switch. Add the module to `ALL`.
2. A migration with indexes for the order its list uses, a model, and actions that both the pages and MCP call.
3. Its permissions as constants and a group in `src/permissions.rs`.
4. Handlers and pages, MCP tools in an area of their own, and a line in the audit log. A form that changes a record
   sends only what its user changed, and the action holds the row, as the notes do: otherwise the save puts back what
   someone else changed meanwhile.
5. Texts in German and English, then `cargo run -- wayfinder:generate`.
6. Tests for each endpoint: guest, missing permission, invalid input and success, as `tests/notes.rs` does.
