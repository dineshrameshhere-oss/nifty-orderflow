# EGM-Lite Checklist — INDstocks Live Paper Trading and Direct Backtest Data

> **BLUF:** Keep the existing CSV backtest as the offline default; add direct INDstocks historical-data ingestion and a separate live paper session that only logs simulated trades. The public feed documentation does not establish aggressor-side futures trades or a complete footprint stream, so the live order-flow signal path must remain explicitly proxy-labeled or fail closed until the feed contract is verified.

## Scope and change targets

- [x] Update [src/cli.rs](/D:/orderFlowRust/src/cli.rs) and [src/main.rs](/D:/orderFlowRust/src/main.rs) to expose a direct INDstocks backtest source and a distinct live paper feed path without changing the default CSV backtest or enabling order placement.
- [x] Extend [src/broker.rs](/D:/orderFlowRust/src/broker.rs) with documented read-only requests needed for historical/expired contract candles, one-second quote snapshots, option chain quotes, margin charge estimates, and `GET /funds`; validate JSON response envelopes and never log access tokens.
- [x] Update [src/data.rs](/D:/orderFlowRust/src/data.rs) to align fixed futures/call/put history on common timestamps, independently select the nearest active NIFTY future and option expiry for live paper, and preserve unavailable historical order-flow fields as unavailable. `src/strategy.rs` retains the existing CSV mapping logic.
- [x] Update [src/orderflow.rs](/D:/orderFlowRust/src/orderflow.rs) so aggressor volumes, close-direction signed-volume, displayed depth, POC, and missing OI are not conflated; signals still require three agreeing confirmations.
- [x] Update [src/paper.rs](/D:/orderFlowRust/src/paper.rs) and [src/config.rs](/D:/orderFlowRust/src/config.rs) for one option lot; ask premium ₹80–₹100 inclusive; initial stop 15%; +35% target; 8% trailing stop activated at +8%; maximum three entries per IST date; ten-minute post-exit cooldown; broker option-buy funds; and spread-side, charge-aware P&L. `src/risk.rs` daily loss configuration is reused.
- [x] Persist an append-only paper ledger that restores open position, high-water mark, entries, cooldown and P&L. Feed/API errors retry without opening new positions. Exchange timestamps are not in the documented quote response, so stale exchange data cannot be proven or rejected locally; this remains an explicit limit.
- [x] Update [.env.example](/D:/orderFlowRust/.env.example), [README.md](/D:/orderFlowRust/README.md), and [research/RESEARCH_REPORT.md](/D:/orderFlowRust/research/RESEARCH_REPORT.md) with startup, data provenance, fixed-contract direct backtest, paper fills/costs, recovery and known live-data limits.
- [x] Add offline unit/integration coverage for funds parsing, malformed/network API errors, historical alignment, option expiry and premium boundaries, SL/trailing/target, trade cap/cooldown/loss guard, feed-error log rate limiting, malformed-ledger failure and restart recovery. Account-only polling cadence/freshness and charge comparisons remain deferred empirical checks below.
- [x] Run `cargo fmt --check`, `cargo build --locked`, `cargo test`, and `cargo clippy --all-targets -- -D warnings`; default CSV CLI and paper-without-token CLI smoke checks also ran. Paper mode cannot reach `submit_order`; that method is hard-disabled.

## Deferred empirical tests

- [ ] [⏳ ACK] With the user's valid INDstocks access token and account, verify `/funds`, live quote subscription, instrument mapping, and NIFTY futures/options availability before a market session. No credentials are present in this workspace, so live connectivity cannot be established in CI.
- [ ] [⏳ ACK] During a market session, confirm actual timestamp cadence, REST quote freshness, chosen option contract and live premium, and paper ledger updates. Do not infer exact one-second updates when the provider returns late or stale snapshots.
- [ ] [⏳ ACK] Test the application while started before the configured open and on exchange holidays; the implementation currently expects the user to start during an active session and has no exchange holiday calendar.
- [ ] [⏳ ACK] Compare paper entry/exit marks and F&O charges against contemporaneous INDstocks quotes/charges. Paper P&L is a simulation and cannot change or reconcile broker funds as if a real order had occurred.
- [ ] [⏳ ACK] Validate historical direct-source availability for the required date range and expired NIFTY contracts; broker entitlements, API retention, and rate limits can vary.

## Unverified blind-spot risks

- [ ] [⚠️ UNVERIFIED] INDstocks price WebSocket documentation describes LTP/quote modes but does not establish aggressor-side trade prints, historical futures delta, stacked footprint data, or the exact quote-mode bid/ask payload required by this strategy. Verify the live payload; until then, label any price-change-derived delta as a proxy and never claim it is true delta.
- [x] The requested “8% trail SL” is interpreted as keeping a 15% initial premium stop, activating the trail when bid reaches +8% from entry, then setting it 8% below the highest observed bid; the +35% target closes when hit.
- [x] Option selection uses the nearest active NIFTY option expiry, correct CE/PE side, ask in the inclusive ₹80–₹100 band, nearest strike to spot, and instrument-master lot size.
- [ ] [⚠️ UNVERIFIED] “Available funds” should use INDstocks `detailed_avl_balance.option_buy` as the start-of-session broker snapshot. Report broker funds separately from paper equity = that snapshot plus paper realized and open-position P&L; refresh the broker snapshot periodically without adding paper P&L into the broker's own reported balance.
- [ ] [⚠️ UNVERIFIED] Exact P&L depends on spread-side fills and current statutory/broker charges. Use available INDstocks charge data or a sourced fee schedule, record the assumptions per trade, and do not call mid/LTP-only P&L exact.

## User-agreed pre-review exclusions

- No broker order placement, modification, cancellation, or GTT request in paper mode.
- No OpenAlgo installation or dependency.
- No changes to the default no-credential CSV backtest behavior.

## Accepted CONTEST rationales

- None recorded.

## Baseline before implementation

- No Git metadata is present at `D:\orderFlowRust`; the current project files and `egm_lite_alternatives.md` are the pre-existing baseline. SHA-256 hashes recorded before implementation:
  - `src/cli.rs` `FF9E49CF904B2FF8DB3CA7CF41A964AF298ABC568528BCA47A0F329B72AB1012`
  - `src/main.rs` `3FAEAE33E8751944F8B60EAFC85710EFC647EFDB50512BD77DD56715C180D960`
  - `src/broker.rs` `C5CB30D16D93026191A98C9C5446626BBA6A5F2FF1ECA76AE511CC7EA601320C`
  - `src/data.rs` `2F919930B1D3CF3BCC17F8BD0CE6DB079110E63777F4DC0FF3AF1D3DEF7E3572`
  - `src/orderflow.rs` `2191FD935BCA3DE635FE3AF3259C73474060D4F173F5785D920AB0B6E79ADB4D`
  - `src/strategy.rs` `AC5B48AE5817E60AC6628BD52DC2CB51381533A9FE46832DE320DBB06FD4530A`
  - `src/paper.rs` `E6DBF9B339679076BEC13CCC4851F6E50537D0B1681252C82333511AD8136A89`
  - `src/risk.rs` `31F13B9DB192B596D0A6F91F0FDA4FE1381EB800E67D71DB0682C1C499263926`
  - `src/config.rs` `82489ED7CC3D6824CC1109701F5CC92E466DC6F32476929BE08DC3FDDCB10FE0`
  - `src/lib.rs` `A1597E7D8CFFFF4C53D31DB4EA16408CC3826C8E0F059D153FF34B8FD246D9B0`
  - `tests/backtest_pipeline.rs` `ED838D78A40A6C69F471B25710B7A64CAB1C47D1E097E75D7A7A884E6F9256D4`
  - `.env.example` `77F23D46A316C53DF6EA2EB8D3C4B47DC60193EE05C5344EF8B8F5B5D16E9A42`
  - `README.md` `B558C24ED4DD271494C11C5133FE1815A9864BB4BF3BC66BD78C674C809763E9`
  - `research/RESEARCH_REPORT.md` `21BE8AE3906D796D510D0F5928420AFA619ADDFFE95E6C3871455C5AA952F715`
  - `Cargo.toml` `457C756AF19134412394E372B327E5602B14243DBCE5ABAA2E506442FC877987`
  - `Cargo.lock` `55A95037AE012C4ACC6C42D77A0C564AA85015BD316B4C2B39C5E94C006E3FFA`

---
### 🔍 Assumption Lifecycle Legend:
- `[⚠️ UNVERIFIED]`: Siloed external contract. Requires indisputable evidence to verify.
- `[⏳ ACK]`: Acknowledged assumption. Factual evidence unavailable; risk accepted and opaque-box empirical test strictly scheduled.
