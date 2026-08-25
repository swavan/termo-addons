# Addon distribution contract

The source for every termo addon lives in this repo (`swavan/termo-addons`).
This document is the contract between the source here, the `swavan/plugins`
distribution repo, and `termo ext install`.

## What `termo ext install` does

`termo ext install <name>` (the headless add-on manager, also driven from the
GUI add-on manager):

1. Fetches `https://raw.githubusercontent.com/swavan/plugins/main/addons.json`
   and resolves `name` → `(kind, version)`.
2. Downloads
   `https://github.com/swavan/plugins/releases/download/addon-<name>-v<version>/<name>-<os>-<arch>.tar.gz`
   where the platform suffix is:

   | platform        | suffix               |
   |-----------------|----------------------|
   | macOS           | `darwin-universal`   |
   | linux x86_64    | `linux-x86_64`       |
   | linux aarch64   | `linux-aarch64`      |
   | windows x86_64  | `windows-x86_64`     |
3. Verifies the tarball contains `manifest.json` + a dynamic library
   (`.dylib`/`.so`/`.dll`) matching the addon name, stages, and atomically
   swaps it into `<data>/termo/addons/extensions/<name>/`.

So an addon is "released" when three things exist in `swavan/plugins`:

- a **catalog entry** in `addons.json`: `{ name, kind: "extension", version, description }`
- a **release tag** `addon-<name>-v<version>`
- a **release asset** `<name>-<os>-<arch>.tar.gz` on that tag (one per platform)

The catalog carries no source pointer — the source of record is this repo.

## Catalog

`addons.json` entries for extension addons:

```json
{
  "name": "debugger",
  "kind": "extension",
  "version": "0.1.0",
  "description": "Termo code debugger — breakpoints, process control"
}
```

`kind` must be `extension` (termo's addon manager maps `extension` → the
`extensions/` tree the host API loads). `version` must match the addon's
`manifest.json` `version` and the release tag.

## Tarball layout

The tarball unpacks directly into the addon directory — `manifest.json` at the
top level, the dynamic library beside it:

```
debugger-darwin-universal.tar.gz
├── manifest.json
└── libdebugger.dylib
```

## manifest.json

```json
{
  "name": "debugger",
  "version": "0.1.0",
  "abi_version": 1,
  "permissions": {
    "editor.get": "allow",
    "editor.setBreakpoints": "allow",
    "terminal.sendSignal": "allow"
  }
}
```

- `abi_version: 1` is the current extension C ABI.
- `permissions` gates the host-API methods the addon calls. Missing keys deny;
  reads default-allow, writes deny. Grant only what the addon actually needs.
- termo preserves unknown keys on enable/disable — don't drop them.

## Releasing

1. Bump `version` in `addons/<name>/Cargo.toml` and `manifest.json`.
2. Tag `v0.1.0` (or `addon-<name>-v0.1.0` if you're publishing directly).
3. The release workflow builds the matrix (`darwin-universal`,
   `linux-x86_64`, `linux-aarch64`, `windows-x86_64`), tarballs each, and
   attaches them to `swavan/plugins` under the matching tag.
4. Open a PR on `swavan/plugins` adding/updating the `addons.json` entry.

For local iteration, `scripts/stage.sh <addon>` builds the current platform
and copies it into `~/Library/Application Support/termo/addons/extensions/`
so the add-on manager sees it immediately — no release needed.
