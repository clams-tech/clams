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

The installers place `clams` (`clams.exe` on Windows) in `~/.clams/bin`. Archives for each platform
are attached to every [release](https://github.com/clams-tech/clams/releases).
Then run:

```sh
clams --help
```

Your books live in `~/.clams/data` unless you pass `--root` or set `CLAMS_ROOT`.

## Import a wallet, exchange or node export

A Custom connection can read CSV or JSON through a mapping you write or share.
The [mapping author guide](docs/custom-import-mappings.md) walks through an
exchange deposit and a Lightning invoice, from sample data to a verified import.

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
target/release/clams --help
```

## Plugins

Clams runs connector and report plugins as WebAssembly components in a sandbox:

- **Connector plugins** sync bank, card and exchange accounts. They can contact
  only the HTTPS origins you approve when you install them (and, when declared,
  your own configured endpoint).
- **Report plugins** turn a tax year of realized gains (and any other
  datasets they declare) into the files a tax authority or tax software wants,
  and a document Clams renders to PDF. They import nothing, so they cannot
  contact any host or read anything but the report Clams hands them.

You can also install a data-only [mapping template](docs/custom-import-mappings.md#share-your-mapping) for Custom imports.

Install a WebAssembly plugin from the Clams registry by name, from any publisher's URL,
or from a local file:

```sh
clams plugin install acme
clams plugin install https://plugins.example.com/acme.wasm
clams plugin install ./acme.wasm
```

A URL ending in `NAME.wasm` must serve the plugin's manifest beside it as
`NAME.toml`. Plugins installed by name or URL remember where they came from, and
`clams plugin update` installs newer versions after you approve their
origins. `plugin install`, `plugin update` and `plugin list` show each plugin's
kind and the interface version it targets, such as `clams:report@1.0.0`.

Run a report plugin for a tax year with `report export`. Clams computes the
year's realized gains exactly as `report realized-gains` does, refuses a lot
method the plugin does not accept, labels each disposal's holding period by the
terms in the plugin's manifest, and writes the plugin's files and the PDF into
the output directory:

```sh
clams report export --plugin acme-tax --tax-year 2025 --tz +10:00 --output reports/2025
```

Plugin interfaces are versioned like libraries. A minor version only adds, so
plugins built for an older minor version keep working. A breaking change is a
new major version that `clams-cli` runs beside the previous one, and each
`clams-cli` release runs the current and the previous major version of every
interface. A plugin built for a version your `clams-cli` does not run is
refused with a message to update `clams-cli` or install a plugin release built
for a supported version.

### Plugin security

A plugin runs inside a WebAssembly sandbox in `clams-cli`. Clams enforces these
limits on every plugin, whoever wrote it:

- **No access to your computer.** A plugin cannot read or write files, read
  environment variables, start programs or open sockets. The sandbox refuses
  a connector plugin that asks for more than Clams' own HTTP interface, and a
  report plugin that imports anything at all.
- **Report plugins have no network.** A report plugin's world has no imports:
  no HTTP, clock or randomness. It sees only the tax year's gains Clams hands
  it and returns text files and a document; Clams writes the files under names
  it has checked and draws the PDF itself, with no scripts, links, forms or
  attachments.
- **Network only to the origins you approved.** Every request goes over HTTPS,
  with a publicly trusted certificate, to one of the origins listed when you
  installed or updated the plugin (or, when `user_endpoint = true`, the
  endpoint URL you configured for that connection). Redirects are not followed,
  and a request to any other host stops the plugin.
- **No access to your book.** A plugin sees only its own connection's
  credential, its own sync position and records, its configured options and
  endpoint, and the current time. It never sees your other connections,
  wallets, keys, journals or reports.
- **Bounded work.** Each call is limited to 5 minutes, 256 MiB of memory,
  100,000 table elements and 16 MiB per response, and starts fresh with no
  memory of earlier calls.
- **Checked output.** Clams validates everything a plugin returns before it
  reaches your book: entries must balance, use assets your book knows and stay
  within the plugin's own connection. Anything invalid is rejected whole.
- **Signed releases stay with their publisher.** A plugin whose manifest names
  a publisher key installs only with valid signatures by that key, and every
  later update must be signed by the same key; an unsigned update, or one
  signed by anyone else, is refused. Every plugin in the Clams plugin registry
  is signed by the Clams key built into `clams-cli`.
- **A license key goes only to its license server.** A paid plugin's manifest
  names the license server you buy it from. `clams plugin license fetch`
  sends your key to that server alone, together with the plugin id and, for a
  per-tax-year license, the tax year, and stores the signed license it returns.
  The key is never stored, printed or given to the plugin; the plugin receives
  only the license, and verifies it itself.
- **You approve every change of access.** Installing and updating show every
  origin the plugin may contact and its license server, mark new ones, and wait
  for you to type `yes`.

What the sandbox cannot protect:

- **A report plugin can write wrong figures.** Clams checks the shape of a
  report plugin's files, not what they say, so check an export against
  `report realized-gains` before you file it.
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
connector plugin for a fictional bank. The interface it implements is
[`crates/plugin-host/wit/connector.wit`](crates/plugin-host/wit/connector.wit),
whose comments state the full contract: what each call receives and must return,
how sync pages and cursors work, how amounts and legs are validated, and the
time, memory and size limits. The example keeps a copy in its own `wit/`
directory so you can move it out of this repository.

A report plugin starts from [`examples/report-plugin`](examples/report-plugin),
which writes a tax year's realized gains as one CSV file and keeps its own copy
of [`crates/plugin-host/wit/report.wit`](crates/plugin-host/wit/report.wit).
That file states the report contract the same way: the input rows and their
unknown amounts, holding-period labels, licenses, and the rules for returned
files and documents. `render` receives the tax year, the cost method of every
gains policy in force during it (`cost-methods`), the plugin's typed options and
each requested dataset (such as realized gains, holdings, balance sheet, journal
entries or Lightning P&L). Plugins targeting `streaming-report-plugin` receive
realized-gain and journal rows in bounded chunks across `begin-report`,
`begin-network`, `push-gain-rows`, `push-journal-rows` and `finish-report`. A
row's `matched-by` says what matched its units: the policy's cost `method`, the
user's lot `designation` (with `designated-at`, when the designation was
recorded, which may be after the sale), a matching `rule`, or the `pool` of an
average cost method. A pooled row has no `acquisition` and no holding-period
`term`.

A plugin is a WebAssembly component built for `wasm32-unknown-unknown` (a
`wasm32-wasip2` build imports WASI interfaces the sandbox refuses), with
bindings generated by [`wit-bindgen`](https://crates.io/crates/wit-bindgen):

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked wasm-tools
cargo build --release --target wasm32-unknown-unknown
wasm-tools component new target/wasm32-unknown-unknown/release/example_bank.wasm -o example-bank.wasm
clams plugin install ./example-bank.wasm
```

Each plugin ships with a TOML manifest, `NAME.toml`, of at most 64 KiB
(unrecognized keys are ignored for forward compatibility). A connector plugin's
manifest declares its identity, world and allowed origins, plus optional flags
(`user_endpoint`, `credential_file`), `[[options]]`, `[license]` and metadata
(`name`, `description`, `author`, `homepage`, `credential_help`,
`component_sha256`, `component_url`):

```toml
id = "example-bank"                               # lowercase letters, digits and hyphens
version = "1.0.0"                                 # MAJOR.MINOR.PATCH; raise it for every release
world = "clams:connector/connector-plugin@1.0.0"
origins = ["https://bank.example"]                # 1 to 16 HTTPS origins (0 to 16 when user_endpoint = true)
publisher = "RW..."                               # optional: your minisign public key
```

A report plugin's manifest names no origins. It targets
`clams:report/report-plugin@1.0.0` (or
`clams:report/streaming-report-plugin@1.0.0` for streaming large books). It
optionally declares `inputs` (defaulting to `["realized_gains"]`; any subset
of `realized_gains`, `holdings`, `journal_entries`, `balance_sheet`,
`lightning_pnl`), `currencies`, `default_time_zone`, `tax_year_start`,
`[[options]]`, `[license]` and metadata, and—when `inputs` includes
`realized_gains` or `holdings`—the lot methods it accepts (`lot_methods`),
optional `selection_scopes`, `loss_deferral` and `[holding_period]` terms.
Clams refuses an export when any gains policy in force during the tax year uses
a method, scope or loss deferral the manifest does not accept, and names that
policy:

```toml
id = "example-tax"
version = "1.0.0"
world = "clams:report/report-plugin@1.0.0"
lot_methods = ["fifo", "specific_identification"] # 1 to 16 methods, as report realized-gains names them
selection_scopes = ["custody"]                    # optional: pool or custody; absent accepts both
loss_deferral = true                              # optional: absent or false refuses loss-deferral policies
publisher = "RW..."                               # optional: your minisign public key

[holding_period]                                  # optional
base = "short"                                    # label of holdings that meet no term

[[holding_period.terms]]                          # 1 to 4 terms, shortest first
label = "long"
held = "more-than"                                # or at-least
length = 1
unit = "years"                                    # days, months or years
```

The pooled average cost methods (`average_cost`, `periodic_average` and
`portfolio_proportional`) give rows with no acquisition and no holding period,
so a plugin that needs a holding period on every row leaves them out of
`lot_methods`. A plugin that sets `loss_deferral = true` receives rows whose
`disallowed-loss` it must report as an adjustment, not as a deductible loss.

Both connector and report plugins may declare up to 16 `[[options]]` entries
(`name`, `description`, `kind`, and optionally `required = true` or `default`).
Supported `kind` values are `string`, `string-list` (comma-separated items),
`bool`, `choices` (with `choices = [...]`), `integer`, `decimal` and `date`
(`YYYY-MM-DD`). Clams validates user-supplied values against the manifest and
passes them in declaration order as `list<plugin-option>`, each pairing `name`
with a typed `option-value` (`text`, `text-list`, `flag`, `integer`, `decimal`
or `date`). Connector plugins receive `endpoint` and `options` in `sync-page`,
`begin-authorization`, `poll-authorization`, `validate-credential`, `revoke` and
`remap`.

A paid plugin of either kind adds a `[license]` table naming the license server
users buy it from and what one license covers. Clams fetches the license with
the key the user bought, stores it beside the plugin, and refuses to run the
plugin without it; it never verifies the license. The plugin receives the
license's message, its minisign signature and the current time, and verifies
the signature against a public key compiled into it. The comments in
`wit/connector.wit` and `wit/report.wit` describe the request and the license
format:

```toml
[license]
server = "https://licenses.example"               # bare https:// origin of your license server
scope = "tax-year"                                # tax-year (report plugins only) or period
```

A report plugin returns up to 16 text files (`text/csv`, `text/plain`, `application/json`
or `application/xml`, 64 MiB in total, named with letters, digits, `.`, `-` and
`_`) and an optional document of headings, paragraphs, fields and tables (at most
200,000 table rows and 32 MiB of text across up to 256 sections); Clams renders
the document to `ID-YEAR.pdf` using embedded, subset Noto Sans fonts, supporting
Latin, Greek and Cyrillic letters, digits, punctuation and currency symbols with
no control characters.

A connector plugin can reach only its origins, over HTTPS, without redirects,
and users approve them when they install or update it. To publish either kind,
serve `NAME.wasm` and `NAME.toml` side by side from a stable HTTPS URL; users
run `clams plugin install https://your.host/NAME.wasm`, and `clams
plugin update` installs each release whose manifest version is higher.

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

`clams rates sync` fetches exchange rates from `https://exchange-rates.clams.tech/`
by default. To use your own server instead, run the published image:

```sh
docker volume create clams-ratesd-data
docker run --detach --name clams-ratesd --restart unless-stopped \
	--publish 127.0.0.1:8080:8080 \
	--mount type=volume,source=clams-ratesd-data,target=/data \
	ghcr.io/clams-tech/clams-ratesd:latest
clams rates sync --server http://127.0.0.1:8080/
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
