# Clams

Local accounting for Bitcoin and Lightning. Clams turns the data from your own
wallets and nodes, plus your explicit choices, into deterministic, explainable
accounting that stays on your machine.

This repository holds the source of the `clams-cli` command-line application,
the libraries it is built from, and `clams-ratesd`, the exchange-rate server
behind `exchange-rates.clams.tech` that you can run yourself.

## Install

macOS and Linux:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/clams-tech/clams/releases/latest/download/clams-cli-installer.sh | sh
```

Windows (PowerShell):

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/clams-tech/clams/releases/latest/download/clams-cli-installer.ps1 | iex"
```

The installers place `clams-cli` in `~/.clams/bin`. Archives for each platform
are attached to every [release](https://github.com/clams-tech/clams/releases).
Then run:

```sh
clams-cli --help
```

Your books live in `~/.clams/data` unless you pass `--root` or set `CLAMS_ROOT`.

## Verify a release

Every release is built from its tag by the workflow in
[`.github/workflows/release.yml`](.github/workflows/release.yml), and each
archive carries a GitHub build attestation. To check that an archive was built
from this repository:

```sh
gh attestation verify clams-cli-x86_64-unknown-linux-gnu.tar.xz --repo clams-tech/clams
```

Each archive also has a `.sha256` file next to it.

## Build from source

The Rust toolchain version is pinned in [`rust-toolchain.toml`](rust-toolchain.toml);
`rustup` installs it on first build. The build also needs `protoc` (Protocol
Buffers compiler) 3.15 or later on your `PATH`.

```sh
cargo build --release --locked -p clams-cli
target/release/clams-cli --help
```

## Plugins

Bank and card accounts sync through connector plugins: WebAssembly components
that run in a sandbox and can contact only the HTTPS origins you approve when
you install them. Install one from the Clams registry by name, from any
publisher's URL, or from a local file:

```sh
clams-cli plugin install acme
clams-cli plugin install https://plugins.example.com/acme.wasm
clams-cli plugin install ./acme.wasm
```

A URL ending in `NAME.wasm` must serve the plugin's manifest beside it as
`NAME.toml`. Plugins installed by name or URL remember where they came from, and
`clams-cli plugin update` installs newer versions after you approve their
origins.

### Plugin security

A plugin runs inside a WebAssembly sandbox in `clams-cli`. Clams enforces these
limits on every plugin, whoever wrote it:

- **No access to your computer.** A plugin cannot read or write files, read
  environment variables, start programs or open sockets. The sandbox refuses
  any plugin that asks for more than Clams' own HTTP interface.
- **Network only to the origins you approved.** Every request goes over HTTPS,
  with a publicly trusted certificate, to one of the origins listed when you
  installed or updated the plugin. Redirects are not followed, and a request to
  any other host stops the plugin.
- **No access to your book.** A plugin sees only its own connection's
  credential, its own sync position and records, and the current time. It never
  sees your other connections, wallets, keys, journals or reports.
- **Bounded work.** Each call is limited to 5 minutes, 256 MiB of memory and
  16 MiB per response, and starts fresh with no memory of earlier calls.
- **Checked output.** Clams validates everything a plugin returns before it
  reaches your book: entries must balance, use assets your book knows and stay
  within the plugin's own connection. Anything invalid is rejected whole.
- **Signed releases stay with their publisher.** A plugin whose manifest names
  a publisher key installs only with valid signatures by that key, and every
  later update must be signed by the same key; an unsigned update, or one
  signed by anyone else, is refused. Every plugin in the Clams plugin registry
  is signed by the Clams key built into `clams-cli`.
- **Your Clams account key stays with Clams plugins.** Only plugins from the
  Clams plugin registry, signed by the Clams key, receive it;
  `connection authorize` refuses to pass it to any other plugin.
- **You approve every change of access.** Installing and updating show every
  origin the plugin may contact, mark new ones, and wait for you to type `yes`.

What the sandbox cannot protect:

- **Data the plugin fetches can go to any approved origin.** A plugin for your
  bank that also lists another company's origin can send your transactions
  there. Read the origin list before you approve it.
- **Updates replace the plugin's code.** An update with the same origins can
  still behave differently. Install and update only from publishers you trust.
- **Unsigned plugins are trusted as far as HTTPS.** A plugin installed without
  a publisher key can be replaced by whoever controls its URL, so a
  compromised host could serve a malicious version to `plugin update`.
  `plugin install` and `plugin list` show whether a plugin is signed and by
  which key.
- **A plugin can record wrong numbers.** Clams checks that entries are well
  formed, not that they are true, so review a new plugin's activity before you
  rely on it.

### Write a plugin

Start from [`examples/connector-plugin`](examples/connector-plugin), a complete
plugin for a fictional bank. The interface it implements is
[`crates/plugin-host/wit/connector.wit`](crates/plugin-host/wit/connector.wit),
whose comments state the full contract: what each call receives and must return,
how sync pages and cursors work, how amounts and legs are validated, and the
time, memory and size limits. The example keeps a copy in its own `wit/`
directory so you can move it out of this repository.

A plugin is a WebAssembly component built for `wasm32-unknown-unknown` (a
`wasm32-wasip2` build imports WASI interfaces the sandbox refuses), with
bindings generated by [`wit-bindgen`](https://crates.io/crates/wit-bindgen):

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked wasm-tools
cargo build --release --target wasm32-unknown-unknown
wasm-tools component new target/wasm32-unknown-unknown/release/example_bank.wasm -o example-bank.wasm
clams-cli plugin install ./example-bank.wasm
```

Each plugin ships with a manifest, `NAME.toml`, with these keys and no others:

```toml
id = "example-bank"                               # lowercase letters, digits and hyphens
version = "1.0.0"                                 # MAJOR.MINOR.PATCH; raise it for every release
world = "clams:connector/connector-plugin@1.0.0"
origins = ["https://bank.example"]                # 1 to 16 HTTPS origins the plugin may call
publisher = "RW..."                               # optional: your minisign public key
```

The plugin can reach only those origins, over HTTPS, without redirects, and
users approve them when they install or update it. To publish, serve
`NAME.wasm` and `NAME.toml` side by side from a stable HTTPS URL; users run
`clams-cli plugin install https://your.host/NAME.wasm`, and `clams-cli plugin
update` installs each release whose manifest version is higher.

Sign your releases so a compromised host cannot replace your plugin. Create a
key once with [minisign](https://jedisct1.github.io/minisign/), put its public
key in the manifest as `publisher`, and keep the secret key off the server that
hosts the plugin. Sign every release, then serve the two `.minisig` files beside
the plugin:

```sh
minisign -G -p publisher.pub -s publisher.key
minisign -S -s publisher.key -t "clams-plugin example-bank 1.0.0" -m example-bank.wasm example-bank.toml
```

The trusted comment must be exactly `clams-plugin <id> <version>` from the
manifest. Users who install a signed plugin are pinned to your key: later
updates must be signed by it, so losing the secret key means users must remove
and reinstall the plugin to accept a new one.

## Run your own rates server

`clams-cli rates sync` fetches exchange rates from `https://exchange-rates.clams.tech/`
by default. To use your own server instead, run the published image:

```sh
docker volume create clams-ratesd-data
docker run --detach --name clams-ratesd --restart unless-stopped \
	--publish 127.0.0.1:8080:8080 \
	--mount type=volume,source=clams-ratesd-data,target=/data \
	ghcr.io/clams-tech/clams-ratesd:latest
clams-cli rates sync --server http://127.0.0.1:8080/
```

Set `RATESD_FRED_API_KEY` in the container's environment to fetch fiat
currencies other than USD. The full self-hosting guide, covering the binary,
Docker and Fly.io, is the module documentation at the top of
[`crates/ratesd/src/main.rs`](crates/ratesd/src/main.rs).

## Licensing

Clams is free software under the
[GNU Affero General Public License version 3 only](LICENSE) (`AGPL-3.0-only`).
If you run a modified version as a network service, the AGPL requires you to
offer its users the corresponding source. Third-party material retains its
applicable terms.

Clams LLC may offer commercial licenses to organizations that want to use,
modify, distribute or incorporate the software without the obligations of
`AGPL-3.0-only`. Unless you have a separate written agreement with Clams LLC,
`AGPL-3.0-only` governs your use of this repository. Contact
[hello@clams.tech](mailto:hello@clams.tech).

"Clams" and the Clams logo are trademarks of Clams LLC. The license does not
grant permission to use them: a modified or redistributed version must not use
the Clams name or logo in a way that suggests it is Clams or is endorsed by
Clams LLC.

## Contributing

Issues are welcome. Clams LLC does not accept outside code or other
copyrightable contributions; see [CONTRIBUTING.md](CONTRIBUTING.md).
