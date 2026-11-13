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
