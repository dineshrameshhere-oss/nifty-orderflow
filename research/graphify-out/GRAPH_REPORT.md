# Graph Report - research  (2026-11-30)

## Corpus Check
- Corpus is ~2,144 words - fits in a single context window. You may not need a graph.

## Summary
- 25 nodes · 28 edges · 4 communities
- Extraction: 54% EXTRACTED · 39% INFERRED · 7% AMBIGUOUS · INFERRED: 11 edges (avg confidence: 0.75)
- Token cost: unavailable (agent runtime metadata not exposed; no estimate reported)

## Community Hubs (Navigation)
- Market and API Sources
- Signal and Risk Flow
- Futures Features
- Data Constraints

## God Nodes (most connected - your core abstractions)
1. `NIFTY order flow research report` - 12 edges
2. `Futures order flow features` - 4 edges
3. `NIFTY 50 market structure` - 3 edges
4. `ATM or liquid ITM option selection` - 3 edges
5. `INDstocks API` - 3 edges
6. `3-of-4 directional signal` - 2 edges
7. `Option chain quotes, IV and Greeks` - 2 edges
8. `Premium stop, target, lot sizing and daily loss cap` - 2 edges
9. `Paper ledger and backtest` - 2 edges
10. `INDstocks historical OHLCV data` - 2 edges

## Surprising Connections (you probably didn't know these)
- `ATM or liquid ITM option selection` --conceptually_related_to--> `Premium stop, target, lot sizing and daily loss cap`  [INFERRED]
  RESEARCH_REPORT.md → RESEARCH_REPORT.md  _Bridges community 1 → community 3_
- `NIFTY order flow research report` --cites--> `INDstocks API`  [EXTRACTED]
  RESEARCH_REPORT.md → RESEARCH_REPORT.md  _Bridges community 0 → community 1_
- `NIFTY order flow research report` --cites--> `NSE equity derivatives contract specifications`  [EXTRACTED]
  RESEARCH_REPORT.md → RESEARCH_REPORT.md  _Bridges community 0 → community 2_

## Communities (4 total, 0 thin omitted)

### Community 0 - "Market and API Sources"
Cohesion: 0.22
Nodes (10): INDstocks API conventions, INDstocks error bucket, INDstocks historical data documentation, INDstocks option chain documentation, INDstocks market quotes documentation, INDstocks Users and token authentication guide, Local reference OpenAPI snapshot, The Only Orderflow Guide You'll Ever Need (+2 more)

### Community 1 - "Signal and Risk Flow"
Cohesion: 0.29
Nodes (8): 3-of-4 directional signal, Futures open-interest context, Futures order flow features, INDstocks historical OHLCV data, INDstocks API, Option chain quotes, IV and Greeks, ATM or liquid ITM option selection, Volume profile and point of control

### Community 2 - "Futures Features"
Cohesion: 0.50
Nodes (4): NIFTY 50 market structure, NSE equity derivatives contract specifications, NSE revised index lot-size circular, NSE derivatives timing FAQ

### Community 3 - "Data Constraints"
Cohesion: 0.67
Nodes (3): Paper ledger and backtest, Premium stop, target, lot sizing and daily loss cap, Synthetic fixture result: one full-series paper trade; OOS performance unavailable

## Ambiguous Edges - Review These
- `TOTP endpoint status discrepancy: Users page documents generation; local OpenAPI snapshot marks it provisional; runtime untested` → `INDstocks Users and token authentication guide`  [AMBIGUOUS]
  RESEARCH_REPORT.md · relation: conceptually_related_to
- `TOTP endpoint status discrepancy: Users page documents generation; local OpenAPI snapshot marks it provisional; runtime untested` → `Local reference OpenAPI snapshot`  [AMBIGUOUS]
  RESEARCH_REPORT.md · relation: conceptually_related_to

## Knowledge Gaps
- **9 isolated node(s):** `Futures open-interest context`, `Volume profile and point of control`, `INDstocks option chain documentation`, `INDstocks historical data documentation`, `INDstocks market quotes documentation` (+4 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 9 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `NIFTY order flow research report` connect `Market and API Sources` to `Signal and Risk Flow`, `Futures Features`?**
  _High betweenness centrality (0.775) - this node is a cross-community bridge._
- **Are the 4 inferred relationships involving `Futures order flow features` (e.g. with `Futures open-interest context` and `3-of-4 directional signal`) actually correct?**
  _`Futures order flow features` has 4 INFERRED edges - model-reasoned connections that need verification._
- **What connects `Futures open-interest context`, `Volume profile and point of control`, `INDstocks option chain documentation` to the rest of the system?**
  _9 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Why does `INDstocks API` connect `Signal and Risk Flow` to `Market and API Sources`?**
  _High betweenness centrality (0.524) - this node is a cross-community bridge._
- **Are the 3 inferred relationships involving `ATM or liquid ITM option selection` (e.g. with `3-of-4 directional signal` and `Option chain quotes, IV and Greeks`) actually correct?**
  _`ATM or liquid ITM option selection` has 3 INFERRED edges - model-reasoned connections that need verification._

### Low-confidence Hints
_AMBIGUOUS edges — the extractor was unsure. Verify before acting on these._

- **What is the exact relationship between `TOTP endpoint status discrepancy: Users page documents generation; local OpenAPI snapshot marks it provisional; runtime untested` and `INDstocks Users and token authentication guide`?**
  _Edge tagged AMBIGUOUS (relation: conceptually_related_to) - confidence is low._
- **What is the exact relationship between `TOTP endpoint status discrepancy: Users page documents generation; local OpenAPI snapshot marks it provisional; runtime untested` and `Local reference OpenAPI snapshot`?**
  _Edge tagged AMBIGUOUS (relation: conceptually_related_to) - confidence is low._