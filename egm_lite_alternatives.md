> **BLUF:** Use INDstocks WebSocket prices for one-second paper monitoring and use its read-only `/funds` API for the opening balance; retain a strict proxy label because the documented stream does not establish aggressor-side trades or a historical footprint. Add a separate tick/order-book feed only if true footprint signals remain a hard requirement.

## Alternatives Considered

### A. INDstocks only, explicitly labeled price/volume proxy — recommended for the first paper session

- Subscribe to the INDstocks price feed for the active NIFTY futures contract and the selected NIFTY option; aggregate observed updates into one-second bars.
- Read the available option-buy balance from `/funds` at startup and keep paper P&L in a durable local ledger. No order endpoint is called.
- Use the requested one-lot, ₹80–₹100 option filter, stop/target, daily trade cap, and cooldown. Confirm every signal uses fresh market data and log source timestamps.
- Limitation: public docs describe LTP/quote modes but do not establish a historical or live aggressor-side trade/footprint feed. Any delta calculated from price changes is a proxy and must not be presented as true order-flow delta.

### B. INDstocks plus a licensed futures trade/order-book feed — required for full footprint validation

- Keep INDstocks for account funds and option contract/quote selection; source NIFTY futures trades and depth from a feed with documented aggressor-side or order-book events.
- This can support more defensible delta, volume-at-price and imbalance measurements, subject to the feed's exact fields and licensing.
- Trade-off: another provider, integration and subscription/entitlement dependency; live behavior still needs a market-session smoke test.

## Open behavioral assumption

Interpret “8% trail SL” as: initial stop at 15% below entry; activate trailing only after the option premium reaches +8% from entry; then trail 8% below the highest observed premium. A +35% target closes first if hit. Confirm this interpretation before implementing the checklist.

## Data and restart safeguards to include in the execution checklist

- Fail closed when auth, instrument resolution, funds, option quote, or subscription fails; never report a fake successful paper session.
- Persist paper position, daily entry count, cooldown deadline, and append-only trade events so restart does not duplicate entries or forget an open position.
- Reject stale/out-of-order timestamps and pause new entries after disconnect; reconcile a restored open position before resuming.
- Separate broker-reported available funds from paper equity (starting funds plus paper realized/unrealized P&L); do not imply paper trades alter broker funds.
