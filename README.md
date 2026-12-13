<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="web/public/logo-full-dark.svg">
    <img src="web/public/logo-full.svg" width="260" alt="Stonky">
  </picture>
</p>

<p align="center"><b>A trading terminal in the browser for Indian stocks, with crypto alongside.</b></p>

Stonky charts every NSE equity from 2018 to today, from the exchange's daily
Bhavcopy files: daily, weekly and monthly bars, adjusted for splits, bonuses and
rights issues, with the same indicators, drawing tools, alerts, backtests and
Frost Script as the rest of the terminal. Crypto markets stream live beside them.

> **A tool, not advice.** Stonky charts market data and works out technical
> studies from it. It is not a financial adviser or a broker, and every trade
> you make is your own decision.

## Run it on a Mac (no build needed)

GitHub builds the app (the *Personal image* workflow); the Mac only downloads it.

1. Install Docker Desktop and log it in to GitHub once:
   `docker login ghcr.io -u <your GitHub name>` with a token that has `read:packages`.
2. In this folder, create `.env`:
   ```
   POSTGRES_PASSWORD=tradoor-local-db
   TRADOOR_LOCAL_PASSWORD=<12 characters or more>
   TRADOOR_BHAVCOPY=nse
   ```
3. `docker compose -f compose.mac.yml up -d`, then open http://127.0.0.1:8080.

To update: `docker compose -f compose.mac.yml pull && docker compose -f compose.mac.yml up -d`.

The first start downloads the NSE history (about an hour); new days arrive each
evening after 19:00 IST.

## Build it yourself

`docker compose -f compose.local.yml up -d --build` builds everything from this
checkout (Rust, WebAssembly and the web app; about 15 GB of disk while building).
See [docs/architecture.md](docs/architecture.md) for how it fits together.

## Settings

| Variable | |
|---|---|
| `TRADOOR_BHAVCOPY` | `nse`, `bse` or `nse,bse`: whose Bhavcopy is read; empty reads none |
| `TRADOOR_BHAVCOPY_FROM` | first day fetched, `2018-01-01` by default |
| `TRADOOR_LOCAL_PASSWORD` | the password other devices sign in with |

The settings keep their original names so existing setups and data carry over.

## Data

NSE's end-of-day files are published for personal use. Redistributing NSE data
may need a licence from NSE.

## License

AGPL-3.0 (see [LICENSE](LICENSE)). Stonky is a modified version of Tradoor
Terminal, which is licensed under the AGPL-3.0; this notice is kept as the
licence requires.
