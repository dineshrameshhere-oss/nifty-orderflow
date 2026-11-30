# nifty-orderflow

Cross-platform NIFTY futures order-flow research and options paper-trading CLI. It defaults to an offline CSV backtest. Paper mode reads INDstocks data and records simulated trades only; the program has no enabled order-placement path.

## Requirements and first run

Install stable Rust/Cargo (Rust 1.85+). The HTTP stack uses Rustls and does not require OpenSSL. With no configuration or credentials:

```sh
cargo run
cargo test
```

This runs the bundled **synthetic** fixture. Its output is only a pipeline smoke check, not evidence of trading performance. `cargo run -- --mode replay --data data/sample.csv` uses the CSV simulator and also sends no broker orders.

## Backtest with INDstocks history

The adapter downloads matching NIFTY future, call and put OHLCV candles, paginates minute data in seven-day windows, and joins only shared timestamps. Set `INDSTOCKS_ACCESS_TOKEN` in the environment or copy `.env.example` to `.env`. Use active instrument security IDs with `NFO_` prefix in the active historical API; for expired contracts provide the provider's trading symbols and add `--expired-contracts`.

```sh
cargo run -- --mode backtest --source indstocks \
  --futures-instrument NFO_<future-id> \
  --call-instrument NFO_<call-id> --put-instrument NFO_<put-id> \
  --strike 26100 --start-ms <unix-milliseconds> --end-ms <unix-milliseconds> \
  --interval 1minute
```

This currently backtests **one fixed futures contract and one fixed CE/PE strike pair** across the requested range; it does not roll contracts or dynamically select options. The public historical candle schema reviewed for this project supplies OHLCV, not futures aggressor-side delta, bid/ask depth, or futures OI changes. Therefore direct-source bars cannot produce the full 3-of-4 signal and may show zero trades. This is reported as a data limitation, not filled in with fabricated order flow. For meaningful historical validation use a lawful tick/footprint dataset that supplies the required fields, converted to the documented CSV schema below.

## CSV schema and metrics

Required columns: `timestamp` (Unix seconds), `open,high,low,close,volume`, `atm_strike,call_premium,put_premium`. Optional signal/option fields include `buy_volume,sell_volume,bid_depth,ask_depth,oi,poc,stacked_imbalance_levels,expiry_day`, spreads, and complete `itm_call_*` / `itm_put_*` quotes. CSV timestamps must be strictly increasing. Missing aggressor-side volumes use a close-direction signed-volume proxy; depth imbalance is labeled as a proxy. OHLCV alone cannot establish footprint delta or stacked imbalance.

The CLI reports trades, win rate/precision, profit factor, peak-to-trough drawdown, expectancy, trade Sharpe and net P&L. Walk-forward output is a chronological 60/20/20 train/validation/out-of-sample split. Sharpe is trade-level, not annualized. Small samples may be statistically meaningless. The bundled fixture is synthetic; no real-market backtest result is claimed and >90% prediction accuracy is not a credible default target.

## Paper mode

Paper mode is the live-data process, not CSV replay. It requires a valid INDstocks API token and account access to funds, derivative contract search/expiry, NIFTY futures quote, option-chain and margin-charge endpoints. It does not download or parse the instrument-master CSV. Start it during market hours:

```sh
cargo run -- --mode paper --ledger paper-trades.jsonl
```

The process fetches funds, the nearest unexpired NIFTY FUTIDX contract and upcoming NIFTY option expiries through the documented derivative-contract APIs. It then polls one NIFTY futures full quote and the option chain approximately once per second. A bullish signal chooses a CE; bearish chooses a PE. It selects the nearest-to-spot strike whose **ask** is ₹80–₹100 inclusive, then resolves that selected option's lot size by searching its exact expiry, strike and side. Entry is simulated at ask, exit at bid. No instrument-master CSV lookup is used in paper mode.

Paper risk behavior: 15% initial premium stop; +35% target; trailing stop activates at +8% from entry and ratchets to 8% below the highest observed option bid; at most three entries per IST date; ten-minute cooldown after an exit; and configured daily realized-loss cap. The daily cap is a secondary guard, not a guaranteed maximum loss: quote gaps, feed delays and fees can exceed the nominal stop. Entries require the configured maximum bid/ask spread (default 500 bps, measured against midpoint), as well as the configured ask-price band. Entry/exit charge estimates use the documented margin/charges API response. If charges are unavailable, entry is skipped; the open-position exit path records an exit even when an exit-charge estimate fails and flags the omitted charge in the ledger. Broker-reported funds remain separate from paper P&L. The JSONL ledger is append-only, records the simulated fills and state, and restores the open position and trade limits after restart. Malformed ledgers and overnight open positions fail closed. For an open position, a direct market-depth request is used if the option chain errors or omits the held option; at session close the same fallback is attempted before leaving an unresolved position in the ledger for manual review.

**Signal provenance limitation:** INDstocks REST snapshots do not document aggressor-side executions or an exchange event timestamp in the quote response. The one-second signal uses price-change signed-volume, displayed depth imbalance, cumulative session volume-profile POC and OI only when supplied. These are labeled proxies/optional context, not true trade delta or footprint. Absorption requires aggressor-side buy/sell volume and is now reported as unavailable when that input is missing; its veto cannot protect live proxy signals. The POC starts when this process starts, so a mid-session launch has only a partial session profile. Routine status output is limited to once every 15 seconds while market data continues to be polled approximately once per second. Polling cadence is best-effort: calls may take longer than a second, and the API response cannot prove quote freshness. Feed failures pause new entries, are rate-limited in the ledger, and retry on the next poll. Verify connectivity and payloads with your account before relying on the process during a session; this workspace has no access token to perform that live check.

No orders are sent from `--mode paper`. `--mode live` always exits disabled, including with `--confirm-live`; `Broker::submit_order` is a hard error. Never treat this program as a production execution system.

## Configuration

`.env` is optional for backtest/replay. On Termux or another Bash shell, run `bash act.sh` and paste your token at the hidden prompt. It creates `.env` from `.env.example` if needed, replaces the token line while preserving other settings, and restricts the file to the current user. The script never prints the token. Do not commit or share `.env`; it is ignored by Git. The client sends the raw token in the `Authorization` header and never prints it.

| Variable | Default | Meaning |
|---|---:|---|
| `INDSTOCKS_BASE_URL` | `https://api.indstocks.com` | API base URL |
| `MIN_OPTION_PREMIUM` / `MAX_OPTION_PREMIUM` | `80` / `100` | Inclusive ask-price entry band in paper mode |
| `DAILY_LOSS_LIMIT` | `5000` | Realized daily loss after which entries stop |
| `MARKET_OPEN_IST` | `09:15` | Configured session open |
| `MARKET_CLOSE_IST` | `15:45` | Configured regular-session close |
| `EXPIRY_CLOSE_IST` | `15:30` | Configured expiry-day cutoff |
| `STARTING_CAPITAL` | `200000` | CSV backtest/replay simulated capital |
| `SPREAD_BPS`, `SLIPPAGE_BPS`, `FEE_BPS` | `20`, `5`, `5` | CSV simulator fill/cost assumptions |
| `MAX_OPTION_SPREAD_BPS` | `500` | Maximum live paper-entry spread as basis points of the option midpoint; also used by CSV strategy mapping |

Paper-mode stop/target/trailing percentages, trade count and cooldown are currently code constants to keep the requested rules fixed. Session times do not include exchange holidays. If started outside the configured session, the process exits instead of waiting; start on an active trading session after 09:15 IST and before the configured close.

## Platform setup

### Windows PowerShell / Command Prompt

Install Rust from [rustup.rs](https://rustup.rs/). In PowerShell:

```powershell
cd D:\orderFlowRust
cargo run
cargo run -- --mode paper
```

In CMD, use `cd /d D:\orderFlowRust`, then the same Cargo commands.

### Linux x86_64 / aarch64

Install Rust using rustup, then build natively (no OpenSSL dev package needed):

```sh
cd orderFlowRust
cargo run
cargo run -- --mode paper
```

Cross-compiling requires the target and an appropriate linker.

### Android Termux aarch64

```sh
pkg update
pkg install rust clang make
cd ~/orderFlowRust
cargo run
```

Termux/Rust package versions and device memory differ; compile on-device. Paper mode additionally needs network access and your INDstocks token.

## Quality checks

```sh
cargo fmt --check
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
```

See [research/RESEARCH_REPORT.md](research/RESEARCH_REPORT.md) for cited market/API research, assumptions, and the data limitations behind the signals.
