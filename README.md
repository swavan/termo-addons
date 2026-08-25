# termo addons

Source for termo's extension addons — the `cdylib` UI extensions that dlopen
into termo and drive the host API (`editor`, `terminal`, `git`, `search`, LSP,
…). The distribution hub is [`swavan/plugins`](https://github.com/swavan/plugins):
it holds the `addons.json` catalog and the `addon-<name>-v<version>` release
assets that `termo ext install <name>` downloads. **This repo holds the source.**

Each addon is one crate under [`addons/`](addons/), built as a `cdylib`:

```
addons/
  debugger/     ← code debugger: breakpoints, process control
  kubernetes/   ← Kubernetes cluster explorer: profiles, namespaces, objects
  gitlens/      ← blame, diff, file history (planned)
```

## The host API

An addon receives termo's state as JSON in `on_event` and answers with
`ActionBatch` — toasts, tab opens, and `host_request` calls against the host
API. The authoritative reference is `docs/extensions-api.md` in the
[termo repo](https://codeberg.org/swavan/termo). This repo's
[docs/addon-contract.md](docs/addon-contract.md) is the **distribution**
contract (catalog entry, release tag/asset naming, tarball layout, manifest).

## Building one addon

```sh
cargo build -p debugger --release
```

## Installing while developing

```sh
scripts/stage.sh debugger
```

builds the current platform's `cdylib` and copies it (with `manifest.json`)
into `~/Library/Application Support/termo/addons/extensions/debugger/` so the
add-on manager sees it immediately. Then `termo ext list` / restart, enable it.

## Releasing

1. Bump `version` in `addons/<name>/Cargo.toml` + `manifest.json`.
2. Tag `addon-<name>-v<version>` and push — the [release workflow]
   builds `darwin-universal`, `linux-x86_64`, `windows-x86_64` tarballs
   (linux-aarch64 pending) and uploads them to `swavan/plugins`.
3. PR the `addons.json` catalog entry into `swavan/plugins`.

See [docs/addon-contract.md](docs/addon-contract.md) for the full flow.

## Layout

```
addons/<name>/       the addon crate (cdylib) + manifest.json
scripts/             local dev tooling
.github/workflows/   release packaging
docs/                the distribution contract
```
