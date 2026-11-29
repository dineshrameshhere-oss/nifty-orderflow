# Research Report: NIFTY 50 Order Flow Signal System

**Research completed before implementation · 30 November 2026 · Asia/Kolkata**

## Scope and evidence notes

The supplied reference tree `D:\algoRust\nifty-paper-agent` was readable. I reviewed its `docs/indstocks-api.md`, `src/data.rs`, and `src/config.rs`. An existing Graphify graph is present there, but my attempted query did not complete; I do not rely on it for claims. The reference tree was treated as read only, and its AI/ML components were ignored. The reference project explicitly guards live order placement off; its INDstocks client is for market data and paper use.

The linked video [The Only Orderflow Guide You'll Ever Need](https://youtu.be/Pz8f0wWW12M) could not be verified at transcript level. The YouTube page exposed no transcript, and the read-only subtitle attempt timed out. The order-flow definitions and numeric thresholds below are therefore **standard-market-structure assumptions for a testable prototype**, not claims about what that exact video teaches. No historical NIFTY futures tick dataset was provided, so this report contains no measured strategy performance.

## 1. NIFTY 50 market structure

- NSE equity derivatives normal session opens **09:15 IST**. As of NSE's November 2026 circular, index derivatives normally close **15:45 IST**, except the expiring index derivative contracts which stop at **15:30 IST on expiry day**. Market-time configuration must therefore be date/expiry aware; 15:30 is not a universal current close. [NSE November 2026 FAQ](https://nsearchives.nseindia.com/web/mediaattachment/2026-11/FAQs_for_CM_and_FO_FOR_CAS_2.0_20261109152618.pdf)
- NIFTY index options have **four weekly expiries excluding monthly expiries**, plus monthly contracts. Weekly expiry is Tuesday of the expiry week and monthly expiry is the last Tuesday; a holiday moves expiry to the previous trading day. NSE also lists quarterly and long-dated contracts. Futures have three consecutive monthly expiries. Verify the active contract calendar from NSE/INDstocks instrument files rather than calculating an expiry from weekday alone. [NSE contract specifications](https://betanseapi.nseindia.com/static/products-services/equity-derivatives-contract-specifications)
- NIFTY 50 lot size is **65 units** for the revised contracts effective after 30 December 2025 expiry; historical expiries may have different lots. Always load lot size and quantity freeze from the current instrument master. [NSE lot revision circular](https://nsearchives.nseindia.com/content/circulars/FAOP70616.pdf)
- NIFTY is a heavily traded index derivatives market, with liquidity concentrated in the near expiry and ATM/near-ATM strikes. This is a qualitative market-structure assumption; this report does not claim an observed volume ranking or quantified spread. Reject stale/zero quotes and cap spread relative to premium before a paper fill.
- An option premium is intrinsic plus time value. Near-expiry options can lose time value quickly; price responds to underlying movement, implied volatility and time to expiry. ATM contracts tend to have greater gamma near expiry, while deeper ITM contracts typically have higher delta and cost more. These are option-pricing properties, not a promise of direction or profit. Use option bid/ask and a conservative fill model.

## 2. Strategy: futures order flow → long options

### Current paper-session rule set (implementation scope)

The live paper process polls the documented REST full-quote endpoint for the nearest unexpired NIFTY future and the index option-chain endpoint at a best-effort one-second cadence. It uses a futures-side directional intent to buy one lot of a NIFTY index CE/PE: nearest-to-spot listed strike whose current ask is ₹80–₹100 inclusive, with lot size read from the F&O instrument master. Entry is marked at ask and exits at bid. Risk is fixed at a 15% initial premium stop, +35% target, and an 8% trailing stop that activates after the bid has reached +8% from entry and then follows 8% below the high-water bid. Entries are capped at three per IST date, with ten minutes between exits and subsequent entries, and the configured realized daily-loss guard. The append-only paper ledger restores trade count, cooldown, and any open position after restart. No order endpoint is called.

The one-second flow features are deliberately weaker than footprint data: price-change-signed cumulative-volume increments, displayed bid/ask depth imbalance, an approximate session volume-at-price POC, and OI only where present. The 3-of-4 confirmation rule means the runtime needs three available agreeing features; missing data must not be invented. INDstocks quotes do not document exchange event timestamps or aggressor-side prints, so this is a labeled proxy strategy, not a true footprint implementation. Poll duration/freshness cannot be guaranteed from the reviewed API contract. Paper mode requires a valid user token/account and live connectivity check, which was not available in this workspace.

The direct historical INDstocks loader aligns a selected future with fixed call and put symbols at the requested strike and only common candle timestamps. OHLCV history does not provide enough of the four directional features (aggressor delta, displayed depth, POC, futures OI change) to establish the live 3-of-4 rule. It can therefore correctly yield zero trades. Dynamic strike selection, contract rolling, realistic historical bid/ask fills, and true futures footprint backtesting require additional historical data and are not claimed as implemented.

### Feature and signal definitions

Input is a timestamped NIFTY futures bar augmented by **aggressor buy volume, aggressor sell volume and current OI**. Define `delta = buy_volume - sell_volume`, `delta_ratio = delta / max(buy_volume + sell_volume, 1)`, and `oi_change = current_oi - prior_oi`. For data without aggressor-side labels, a close-to-close tick-rule sign is a **proxy**: classify the whole bar's volume by close direction; never label it true bid/ask delta.

1. **Directional delta:** bullish when bar delta is positive and `delta_ratio >= +0.20`; bearish when delta is negative and `delta_ratio <= -0.20`.
2. **Volume imbalance:** bullish when buy/sell volume is at least `1.5`; bearish when sell/buy is at least `1.5` (denominators floored at 1).
3. **Stacked imbalance:** require the imbalance threshold for at least three adjacent price levels in footprint data. If a source only supplies candle totals, this feature is unavailable and contributes no score; candle OHLCV cannot prove stacked levels.
4. **Absorption:** high relative volume (at least `1.5 ×` the trailing 20-bar average), strong one-sided delta (absolute delta ratio at least `0.20`), but price closes in the opposite-side 25% of its bar range. This flags effort without progress, not an automatic reversal. Require the next close to break the absorption bar's high/low in the expected direction before entry.
5. **Volume profile:** build volume-at-price from trades/footprint levels; POC is the highest-volume price bin. A candle-only approximation may allocate bar volume by close, but is marked approximate. Require bullish closes above POC or bearish closes below POC for directional confirmation.
6. **Futures OI context:** price up + OI up supports long buildup; price down + OI up supports short buildup; price up + OI down is short covering; price down + OI down is long liquidation. OI is context, never a standalone trigger. Compare same contract and same time window.

### Concrete decision rule

On a completed 5-minute futures bar, assign one point for each: directional delta; 1.5x volume imbalance; price/POC confirmation; compatible price/OI classification. An optional stacked-imbalance point is available only with genuine price-level data. Generate CE/PE intent when at least **3 of 4 available points** agree, no absorption warning is unresolved, and the bar is not stale. This score is a prototype threshold to validate, not a fitted parameter.

Map bullish intent to a NIFTY call and bearish intent to a put at the nearest listed expiry. Prefer ATM; select one strike ITM only if ATM spread exceeds the configured fraction of premium and the ITM quote is valid. If Greeks are available, prefer absolute delta 0.50–0.70; reject if outside 0.40–0.75. Require positive bid, ask >= bid, and spread <= 5% of midpoint. Size whole lots using premium risk and configured daily loss limit.

For the CSV backtest, entry is the next bar's option mark with configured spread/slippage; exit uses the mark with modeled sell costs. The research defaults in the backtest `RiskConfig` are separate from live paper mode's user-specified 15%/35%/8% controls. Backtest signals are evaluated after a bar and fills begin on the next bar; no option tick-level path is inferred inside a candle. These are experiment rules, not recommendations.

### Data constraint

INDstocks historical candles document OHLCV only; OI is not in that candle schema. The documented option chain supplies OI / prior OI for option legs, not a historical NIFTY futures footprint. The provider exposes quotes/depth and a price WebSocket, but documentation reviewed here does not establish historical aggressor-side trades or multi-level futures footprint history. Consequently, accurate historical futures delta, stacked imbalance, and futures OI change require a separate tick/footprint dataset or provider. The software must expose feature provenance (`observed`, `tick_rule_proxy`, `unavailable`) and avoid silently manufacturing order-flow evidence. [INDstocks Historical Data](https://api-docs.indstocks.com/historicalData/), [Option Chain](https://api-docs.indstocks.com/utility/), [Market Quotes](https://api-docs.indstocks.com/MarketQuote/)

## 3. INDmoney / INDstocks API review

The public trading catalog is hosted at `api-docs.indstocks.com` and names `https://api.indstocks.com` as the Indian API base. Authentication uses a dashboard token or documented TOTP generation. Protected calls send the **raw token** in `Authorization`, without `Bearer`. Current Users docs say a token expires at **07:00 IST the next day**, unless replaced or revoked; this is not necessarily 24 hours. The Users page documents `POST https://api.indmoney.com/generate/token` with `x-api-key`, MPIN and TOTP. The local reference's OpenAPI snapshot marks that operation provisional, so the documentation sources disagree and deployment should be verified. The reference code reads `INDSTOCKS_ACCESS_TOKEN` from environment/.env and does not print it.

### Publicly documented Indian API endpoint inventory

**Auth and profile**

- `POST /generate/token` — TOTP token generation documented on the Users page; auth host differs (`api.indmoney.com`). The local reference's OpenAPI copy marks it provisional.
- `GET /user/profile`, `GET /funds` — account/profile and funds.

**Quotes, instruments and history**

- `GET /market/quotes/full`, `/market/quotes/ltp`, `/market/quotes/mkt` — full quote, LTP, market depth; up to 1,000 `scrip-codes` per quote call.
- `GET /market/instruments?source=equity|fno|index|mcx` — instrument master CSV.
- `GET /market/instruments/search`, `/market/instruments/expiries`, `/market/instruments/expired/expiries`, `/market/instruments/expired/contracts` — derivative contract and expiry lookup.
- `GET /market/historical/{interval}`, `/market/historical/expired/{interval}` — current/expired OHLCV candles. Intraday requests are capped to seven days for minute intervals; response candle `ts` is epoch seconds while request bounds are milliseconds.
- `GET /market/option-chain` — option chain with LTP, OI, prior OI, volume, top bid/ask, IV and Greeks.
- WebSocket `wss://ws-prices.indstocks.com/api/v1/ws/prices` — price feed.

**Orders, positions, margin and updates**

- `POST /order`, `/order/modify`, `/order/cancel`; `GET /order-book`, `GET /order`, `GET /order/trades`, `GET /trade-book`.
- `POST /smart/order`, `/smart/order/modify`, `/smart/order/cancel` — GTT/smart orders.
- `GET /portfolio/holdings`, `/portfolio/positions`, `/margin`.
- WebSocket `wss://ws-order-updates.indstocks.com/api/v1/ws/trades` — order/trade updates.

These endpoint names are from the official [API overview](https://api-docs.indstocks.com/api-overview/) plus linked endpoint guides. `GET /order` and `GET /order/trades` require JSON bodies per the detailed reference; the overview's `/trades/{order_id}` path conflicts with the detailed guide. The detailed guide reports `GET /order/trades` as the implemented path. Validate any order path against the current OpenAPI spec and a safe sandbox before live use.

### Rates, errors and unverified points

- Documented rate categories: orders 10 requests/s; data APIs and quotes 5 requests/s and 100,000/day; non-trading/account APIs 15 requests/s and 100,000/day; maximum three WebSocket connections/user and 3,000 instruments per price connection. TOTP generation is at most one call/minute. [INDstocks API conventions](https://api-docs.indstocks.com/conventions/)
- Common errors: `400` `InputException`, `RequestValidationException`, `DataException`; `401`/`403` `TokenException` (docs examples differ by endpoint); `403` `UserException`; `404` `NotFoundException`; `405` `MethodNotAllowedException`; `429` rate limit; `500` `GeneralException`; `503` `NetworkException` / `ServiceUnavailableException`; `504` `GatewayTimeoutException`; `512` `InternalServerException` on documented order/margin quirks. Option chain and market data can instead return `success:false` or `debug_info`; check status and multiple envelope fields. [INDstocks Error Bucket](https://api-docs.indstocks.com/errors/)
- Order entry/change/cancel requires configured static IP whitelisting per the current provider docs. Market-data access does not.
- **Unverified live behavior:** TOTP endpoint runtime availability is not live-tested and its documented status conflicts between the current Users page and the local OpenAPI snapshot; REST index quote prefixes and WebSocket NIFTY index token mapping require live validation; futures footprint/aggressor side and historical futures OI change are not established by the reviewed docs; market-depth sample nesting differs between docs and saved Postman examples. Do not treat generic API overview's promotional latency/history claims as a measured guarantee.

## 4. Free, reproducible testing methodology

1. Keep a versioned CSV schema and sample dataset with timestamps, underlying OHLCV, explicit buy/sell volume or documented tick-rule proxy, OI, ATM strike and the option premium/quotes required for fills. Include provenance and timezone. No credentials are required for backtest.
2. Execute a chronological event loop: signal only on completed futures bar `t`, enter at next bar `t+1` ask (or explicit bar open plus spread/slippage model), and stop/target check only after entry. Charge brokerage/fees and slippage; reject impossible/stale quotes.
3. Use a chronological train/validation/test split and walk-forward folds (e.g. first 60% parameter selection; next 20% validation; last 20% untouched OOS; then rolling train/test windows). Freeze rules before final OOS. Never random-shuffle time series.
4. Report trade count, precision (only if labeled entry outcomes are defined), win rate, profit factor, max drawdown, expectancy, and annualized Sharpe with assumptions, transaction costs, and sample window. Also report exposure and turnover. Accuracy is not a substitute for net expectancy. A >90% predictive accuracy claim is not credible without exceptionally narrow outcome definitions and independent replication.
5. Paper trading consumes a live or replay feed but routes orders only to a local ledger/simulator. Record timestamp, source, signal features, bid/ask, fill model, fees and reason for exit. Compare paper slippage/fill rates with backtest assumptions. Never infer that the bundled synthetic fixture is historical evidence.

**Post-implementation fixture check (30 November 2026):** the bundled 20-bar synthetic file produced one full-series paper trade: win rate 100%, profit factor `inf` (one winning trade, no losses), maximum drawdown ₹0, trade Sharpe 0.000, and net P&L +₹4,841.85 after the configured toy spread/slippage/fee model. This is a fixture pipeline result, not a historical or live market backtest. In the chronological 60/20/20 split, the training slice force-closed one still-open synthetic position at the fold boundary for −₹23.40; validation and out-of-sample slices generated **zero trades**, so OOS performance is unavailable. The full-series and fold values differ because the trade's later target lies outside the training slice. The reference folder contains no dataset/result suitable for this strategy.

## Research map (Graphify-oriented)

```mermaid
flowchart LR
  FUT[NIFTY futures bars / ticks] --> OF[Order-flow features]
  OF --> SIG[3-of-4 directional signal]
  OI[Open-interest context] --> OF
  VP[Volume profile / POC] --> OF
  SIG --> MAP[ATM or liquid ITM option selection]
  CHAIN[Option chain: quote, IV, Greeks] --> MAP
  MAP --> RISK[Premium stop, target, lot sizing, daily cap]
  RISK --> PAPER[Paper ledger / backtest]
  HIST[OHLCV history] -. missing historical aggressor/OI .-> OF
  BROKER[INDstocks API] --> HIST
  BROKER --> CHAIN
```

The filtered graph in this workspace was built from this report, which excludes the reference project's AI/ML components and marks inferred strategy rules as assumptions. The reference graph query did not complete, and no new graph edges are asserted from the inaccessible video transcript.

## Sources

- [NSE equity derivatives contract specifications](https://betanseapi.nseindia.com/static/products-services/equity-derivatives-contract-specifications)
- [NSE revised index lot-size circular, 3 October 2025](https://nsearchives.nseindia.com/content/circulars/FAOP70616.pdf)
- [NSE CAS / derivatives timing FAQ, updated 6 November 2026](https://nsearchives.nseindia.com/web/mediaattachment/2026-11/FAQs_for_CM_and_FO_FOR_CAS_2.0_20261109152618.pdf)
- [INDstocks API overview](https://api-docs.indstocks.com/api-overview/)
- [INDstocks Users and token authentication guide](https://api-docs.indstocks.com/Users/)
- [INDstocks historical data](https://api-docs.indstocks.com/historicalData/)
- [INDstocks option chain](https://api-docs.indstocks.com/utility/)
- [INDstocks market quotes](https://api-docs.indstocks.com/MarketQuote/)
- [INDstocks conventions](https://api-docs.indstocks.com/conventions/)
- [INDstocks error bucket](https://api-docs.indstocks.com/errors/)
- [Provided YouTube video (page only; transcript unavailable)](https://youtu.be/Pz8f0wWW12M)

