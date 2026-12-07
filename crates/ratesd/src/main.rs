#![doc = "Public, unauthenticated exchange-rate archive server for exchange-rates.clams.tech."]
#![doc = ""]
#![doc = "It serves bulk hourly archives and a bounded recent window of BTC rates against fiat. It"]
#![doc = "receives no user data and keeps no per-user records."]
#![doc = r#"

# Self-host ratesd

## Configure the FRED key

Obtain your own API key from [FRED](https://fred.stlouisfed.org/docs/api/api_key.html).
Set `RATESD_FRED_API_KEY` in the server's environment to fetch the daily fiat exchange
rates used to derive BTC prices. Bitstamp's public API requires no key, and the early
`CoinCodex` BTC-USD history is bundled with the binary. Clients need no login or key
to request rates from this server.

The examples below assume that you have exported your key in the current shell:

```sh
export RATESD_FRED_API_KEY='your-fred-api-key'
```

The key is optional. If you omit it or set it to an empty string, the server skips
FRED updates. A fresh installation can still fetch BTC-USD from Bitstamp, the
only market it follows there. Every other fiat currency is BTC-USD crossed with
FRED data. Previously stored FRED data remains available without a key but is no
longer refreshed.

Pass the key at runtime. Keep it out of the Docker image and `fly.toml`.

## Run the binary

Run these commands from the repository root:

```sh
cargo build --release --locked -p clams-ratesd
RATESD_LISTEN=127.0.0.1:8080 \
	RATESD_DATA_DIR="$PWD/.local/ratesd" \
	target/release/clams-ratesd
```

`RATESD_LISTEN` defaults to `0.0.0.0:8080`. The example binds only to loopback.
`RATESD_DATA_DIR` defaults to `data`, relative to the process's working directory.
Use a persistent directory writable by the server user and retain it across restarts
to resume from stored history. Run one server process per data directory.

For public access, place the HTTP listener behind a reverse proxy that provides
HTTPS. Leave `RATESD_CLIENT_IP_HEADER` unset for direct connections. Set it only
when a trusted proxy overwrites that header and clients cannot reach the listener
directly. The header supplies the client address used for rate limiting.

## Run with Docker

Run these commands from the repository root with the FRED key exported:

```sh
docker build --file crates/ratesd/Dockerfile --tag clams-ratesd .
docker volume create clams-ratesd-data
docker run --detach --name clams-ratesd --restart unless-stopped \
	--publish 127.0.0.1:8080:8080 \
	--env RATESD_FRED_API_KEY \
	--mount type=volume,source=clams-ratesd-data,target=/data \
	clams-ratesd
```

Docker forwards the exported key into the container. The image sets
`RATESD_DATA_DIR=/data`; the named volume keeps that data when the container is
replaced. The published port is accessible only on the Docker host's loopback
interface. To run without FRED updates, omit `--env RATESD_FRED_API_KEY`.

## Deploy to Fly.io

Authenticate the Fly CLI to your own account. Replace `your-rates-app` with a unique
app name in every command. From the repository root, create the app and its persistent
volume, stage the exported FRED key as a runtime secret, and deploy:

```sh
fly apps create your-rates-app
fly volumes create exchange_rates --app your-rates-app --region iad --size 1
fly secrets set --stage --app your-rates-app \
	RATESD_FRED_API_KEY="$RATESD_FRED_API_KEY"
fly deploy --config crates/ratesd/fly.toml --app your-rates-app
```

The `--app` flag overrides the Clams app name in the supplied configuration. That
configuration mounts the `exchange_rates` volume at `/data`, provides public HTTPS, and sets
`RATESD_CLIENT_IP_HEADER=fly-client-ip` for Fly's proxy. To run without FRED updates,
skip the `fly secrets set` command.

## Check readiness

For a local binary or Docker container, request the readiness endpoint:

```sh
curl --fail http://127.0.0.1:8080/healthz
```

For Fly, use `https://your-rates-app.fly.dev/healthz` instead. The endpoint returns
`503` while the initial Bitstamp history is loading and `200` with `ok` after the
first snapshot is published. Readiness does not confirm FRED coverage. Source
failures are written to standard error and retried on later refresh passes.
"#]

mod clock;
mod config;
mod cross;
mod limiter;
mod log;
mod pairs;
mod refresh;
mod reply;
mod routes;
mod series;
mod server;
mod service;
mod shutdown;
mod snapshot;
mod sources;
mod startup;
mod store;
mod upstream;


use std::{io, process::ExitCode};

use crate::{config::Config, log::write_report, startup::StartupError};

const LOG_UNAVAILABLE_EXIT: u8 = 74;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let mut stderr = io::stderr().lock();
            if let Err(write_error) = write_report(&mut stderr, "clams-ratesd stopped", &error) {
                let _kind = write_error.kind();
                ExitCode::from(LOG_UNAVAILABLE_EXIT)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

fn run() -> Result<(), StartupError> {
    let config = Config::from_env()?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(StartupError::Runtime)?;
    runtime.block_on(startup::serve(config))
}
