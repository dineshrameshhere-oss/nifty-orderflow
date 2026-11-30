use crate::broker::{Broker, IndmoneyClient};
use anyhow::{bail, Context, Result};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::{fs::File, path::Path};

#[derive(Clone, Debug, Deserialize)]
pub struct Bar {
    pub timestamp: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
    #[serde(default)]
    pub buy_volume: Option<f64>,
    #[serde(default)]
    pub sell_volume: Option<f64>,
    #[serde(default)]
    pub bid_depth: Option<f64>,
    #[serde(default)]
    pub ask_depth: Option<f64>,
    #[serde(default)]
    pub oi: Option<f64>,
    #[serde(default)]
    pub poc: Option<f64>,
    #[serde(default)]
    pub stacked_imbalance_levels: Option<u32>,
    #[serde(default)]
    pub expiry_day: Option<bool>,
    #[serde(default)]
    pub atm_call_spread_bps: Option<f64>,
    #[serde(default)]
    pub atm_put_spread_bps: Option<f64>,
    #[serde(default)]
    pub itm_call_strike: Option<f64>,
    #[serde(default)]
    pub itm_call_premium: Option<f64>,
    #[serde(default)]
    pub itm_call_spread_bps: Option<f64>,
    #[serde(default)]
    pub itm_call_delta: Option<f64>,
    #[serde(default)]
    pub itm_put_strike: Option<f64>,
    #[serde(default)]
    pub itm_put_premium: Option<f64>,
    #[serde(default)]
    pub itm_put_spread_bps: Option<f64>,
    #[serde(default)]
    pub itm_put_delta: Option<f64>,
    pub atm_strike: f64,
    pub call_premium: f64,
    pub put_premium: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct InstrumentRecord {
    #[serde(rename = "SECURITY_ID")]
    pub security_id: String,
    #[serde(rename = "INSTRUMENT_NAME")]
    pub instrument_name: String,
    #[serde(rename = "TRADING_SYMBOL")]
    pub trading_symbol: String,
    #[serde(rename = "LOT_UNITS")]
    pub lot_units: String,
    #[serde(rename = "EXPIRY_DATE")]
    pub expiry_date: String,
    #[serde(rename = "STRIKE_PRICE")]
    pub strike_price: String,
    #[serde(rename = "OPTION_TYPE")]
    pub option_type: String,
    #[serde(rename = "SYMBOL_NAME")]
    pub symbol_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuturesContract {
    pub security_id: String,
    pub trading_symbol: String,
    pub expiry: String,
    pub lot_size: u32,
}

pub fn instrument_master(csv_text: &str) -> Result<Vec<InstrumentRecord>> {
    let mut reader = csv::Reader::from_reader(csv_text.as_bytes());
    reader
        .deserialize()
        .collect::<std::result::Result<Vec<InstrumentRecord>, _>>()
        .context("parse INDstocks F&O instrument master CSV")
}

pub fn front_nifty_future(response: &Value, today: NaiveDate) -> Result<FuturesContract> {
    response
        .pointer("/data/instruments")
        .and_then(Value::as_array)
        .context("INDstocks futures search response has no data.instruments array")?
        .iter()
        .filter_map(|row| {
            let security_id = row.get("security_id")?.as_str()?.to_string();
            let trading_symbol = row.get("trading_symbol")?.as_str()?.to_string();
            let expiry = row.get("expiry")?.as_str()?.to_string();
            let expiry_date = NaiveDate::parse_from_str(&expiry, "%Y-%m-%d").ok()?;
            let lot_size = row
                .get("lot_size")?
                .as_u64()
                .or_else(|| row.get("lot_size")?.as_str()?.parse().ok())?;
            let lot_size = u32::try_from(lot_size).ok().filter(|size| *size > 0)?;
            (expiry_date >= today).then_some((
                expiry_date,
                FuturesContract {
                    security_id,
                    trading_symbol,
                    expiry,
                    lot_size,
                },
            ))
        })
        .min_by_key(|(expiry, _)| *expiry)
        .map(|(_, contract)| contract)
        .context("INDstocks futures search returned no valid unexpired NIFTY FUTIDX contract")
}

pub fn front_nifty_option_expiry(
    instruments: &[InstrumentRecord],
    today: NaiveDate,
) -> Result<String> {
    instruments
        .iter()
        .filter(|row| {
            row.symbol_name.eq_ignore_ascii_case("NIFTY")
                && row.instrument_name.to_ascii_uppercase().contains("OPT")
                && (row.option_type.eq_ignore_ascii_case("CE")
                    || row.option_type.eq_ignore_ascii_case("PE"))
        })
        .filter_map(|row| {
            let expiry = NaiveDate::parse_from_str(&row.expiry_date, "%Y-%m-%d")
                .or_else(|_| NaiveDate::parse_from_str(&row.expiry_date, "%d-%b-%Y"))
                .ok()?;
            (expiry >= today).then_some((expiry, row.expiry_date.clone()))
        })
        .min_by_key(|(expiry, _)| *expiry)
        .map(|(_, expiry)| expiry)
        .context("no unexpired NIFTY index option expiry in INDstocks instrument master")
}

impl Bar {
    pub fn validate(&self, row: usize) -> Result<()> {
        let values = [
            self.open,
            self.high,
            self.low,
            self.close,
            self.volume,
            self.atm_strike,
            self.call_premium,
            self.put_premium,
        ];
        if values.iter().any(|v| !v.is_finite()) {
            bail!("row {row}: non-finite numeric value")
        }
        let optional_values = [
            self.oi,
            self.poc,
            self.bid_depth,
            self.ask_depth,
            self.atm_call_spread_bps,
            self.atm_put_spread_bps,
            self.itm_call_strike,
            self.itm_call_premium,
            self.itm_call_spread_bps,
            self.itm_call_delta,
            self.itm_put_strike,
            self.itm_put_premium,
            self.itm_put_spread_bps,
            self.itm_put_delta,
        ];
        if optional_values
            .into_iter()
            .flatten()
            .any(|v| !v.is_finite())
        {
            bail!("row {row}: optional numeric fields must be finite")
        }
        if self.low > self.open
            || self.low > self.high
            || self.low > self.close
            || self.high < self.open
            || self.high < self.close
        {
            bail!("row {row}: invalid OHLC range")
        }
        if self.volume < 0.0 || self.call_premium <= 0.0 || self.put_premium <= 0.0 {
            bail!("row {row}: volume must be non-negative and option premiums positive")
        }
        if self.buy_volume.is_some_and(|v| !v.is_finite() || v < 0.0)
            || self.sell_volume.is_some_and(|v| !v.is_finite() || v < 0.0)
            || self.bid_depth.is_some_and(|v| v < 0.0)
            || self.ask_depth.is_some_and(|v| v < 0.0)
        {
            bail!("row {row}: volume and depth quantities must be finite and non-negative")
        }
        if self.oi.is_some_and(|v| v < 0.0)
            || self.atm_call_spread_bps.is_some_and(|v| v < 0.0)
            || self.atm_put_spread_bps.is_some_and(|v| v < 0.0)
            || self.itm_call_strike.is_some_and(|v| v <= 0.0)
            || self.itm_call_premium.is_some_and(|v| v <= 0.0)
            || self.itm_call_spread_bps.is_some_and(|v| v < 0.0)
            || self.itm_put_strike.is_some_and(|v| v <= 0.0)
            || self.itm_put_premium.is_some_and(|v| v <= 0.0)
            || self.itm_put_spread_bps.is_some_and(|v| v < 0.0)
        {
            bail!("row {row}: option quote fields must be positive (spreads may be zero)")
        }
        Ok(())
    }
}

pub fn load_csv(path: impl AsRef<Path>) -> Result<Vec<Bar>> {
    let file = File::open(path.as_ref())
        .with_context(|| format!("open data CSV {}", path.as_ref().display()))?;
    let mut bars = Vec::new();
    for (index, row) in csv::Reader::from_reader(file).deserialize().enumerate() {
        let bar: Bar = row.with_context(|| format!("parse CSV row {}", index + 2))?;
        bar.validate(index + 2)?;
        if bars
            .last()
            .is_some_and(|prior: &Bar| prior.timestamp >= bar.timestamp)
        {
            bail!("row {}: timestamps must be strictly increasing", index + 2)
        }
        bars.push(bar);
    }
    if bars.is_empty() {
        bail!("CSV contains no data rows")
    }
    Ok(bars)
}

#[derive(Clone, Debug)]
pub struct HistoricalRequest<'a> {
    pub interval: &'a str,
    pub futures_instrument: &'a str,
    pub call_instrument: &'a str,
    pub put_instrument: &'a str,
    pub strike: f64,
    pub start_ms: i64,
    pub end_ms: i64,
    pub expired_contracts: bool,
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct ApiCandle {
    ts: i64,
    #[serde(rename = "o")]
    open: f64,
    #[serde(rename = "h")]
    high: f64,
    #[serde(rename = "l")]
    low: f64,
    c: f64,
    #[serde(rename = "v")]
    volume: f64,
}

pub fn fetch_indstocks_bars(
    client: &IndmoneyClient,
    request: &HistoricalRequest<'_>,
) -> Result<Vec<Bar>> {
    if request.start_ms >= request.end_ms || !request.strike.is_finite() || request.strike <= 0.0 {
        bail!("invalid INDstocks history range or strike")
    }
    let instruments = [
        request.futures_instrument,
        request.call_instrument,
        request.put_instrument,
    ];
    let mut series: [HashMap<i64, ApiCandle>; 3] = std::array::from_fn(|_| HashMap::new());
    // INDstocks caps intraday history at seven days per request; page without gaps.
    let page_ms = if request.interval.ends_with("day") {
        365 * 24 * 60 * 60 * 1000_i64
    } else {
        7 * 24 * 60 * 60 * 1000_i64
    };
    let mut start = request.start_ms;
    while start < request.end_ms {
        let end = start.saturating_add(page_ms).min(request.end_ms);
        let payload = if request.expired_contracts {
            client.expired_candles(request.interval, &instruments.join(","), start, end)?
        } else {
            client.historical_candles(request.interval, &instruments.join(","), start, end)?
        };
        let data = payload
            .get("data")
            .and_then(Value::as_object)
            .context("INDstocks historical response has no data object")?;
        for (index, instrument) in instruments.iter().enumerate() {
            let item = data
                .get(*instrument)
                .with_context(|| format!("INDstocks history omitted {instrument}"))?;
            let candles_value = item.get("candles").unwrap_or(item);
            let candles: Vec<ApiCandle> = serde_json::from_value(candles_value.clone())
                .with_context(|| format!("parse historical candles for {instrument}"))?;
            for candle in candles {
                if [
                    candle.open,
                    candle.high,
                    candle.low,
                    candle.c,
                    candle.volume,
                ]
                .iter()
                .any(|v| !v.is_finite())
                    || candle.low > candle.high
                    || candle.volume < 0.0
                    || candle.c <= 0.0
                {
                    bail!("INDstocks returned an invalid candle for {instrument}")
                }
                series[index].insert(candle.ts, candle);
            }
        }
        if end <= start {
            bail!("INDstocks historical paging made no progress")
        }
        start = end;
    }

    let bars = aligned_option_bars(&series[0], &series[1], &series[2], request.strike)?;
    for (index, bar) in bars.iter().enumerate() {
        bar.validate(index + 2)?;
    }
    Ok(bars)
}

fn aligned_option_bars(
    futures: &HashMap<i64, ApiCandle>,
    calls: &HashMap<i64, ApiCandle>,
    puts: &HashMap<i64, ApiCandle>,
    strike: f64,
) -> Result<Vec<Bar>> {
    let mut times: Vec<i64> = futures
        .keys()
        .filter(|ts| calls.contains_key(ts) && puts.contains_key(ts))
        .copied()
        .collect();
    times.sort_unstable();
    let mut bars = Vec::with_capacity(times.len());
    for timestamp in times {
        let future = futures[&timestamp];
        let bar = Bar {
            timestamp,
            open: future.open,
            high: future.high,
            low: future.low,
            close: future.c,
            volume: future.volume,
            buy_volume: None,
            sell_volume: None,
            bid_depth: None,
            ask_depth: None,
            oi: None,
            poc: None,
            stacked_imbalance_levels: None,
            expiry_day: None,
            atm_call_spread_bps: None,
            atm_put_spread_bps: None,
            itm_call_strike: None,
            itm_call_premium: None,
            itm_call_spread_bps: None,
            itm_call_delta: None,
            itm_put_strike: None,
            itm_put_premium: None,
            itm_put_spread_bps: None,
            itm_put_delta: None,
            atm_strike: strike,
            call_premium: calls[&timestamp].c,
            put_premium: puts[&timestamp].c,
        };
        bars.push(bar);
    }
    if bars.is_empty() {
        bail!("no matching futures/call/put candle timestamps in INDstocks response")
    }
    Ok(bars)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn selects_front_nifty_future_from_documented_contract_search_response() {
        let response = serde_json::json!({"data":{"count":3,"instruments":[
            {"security_id":"1","trading_symbol":"NIFTY26NOV26FUT","expiry":"2026-11-26","lot_size":65,"option_type":null},
            {"security_id":"2","trading_symbol":"NIFTY26DEC03FUT","expiry":"2026-12-03","lot_size":65,"option_type":null},
            {"security_id":"3","trading_symbol":"NIFTY26DEC31FUT","expiry":"2026-12-31","lot_size":65,"option_type":null}
        ]}});
        let future =
            front_nifty_future(&response, NaiveDate::from_ymd_opt(2026, 11, 30).unwrap()).unwrap();
        assert_eq!(future.security_id, "2");
        assert_eq!(future.lot_size, 65);
        assert_eq!(future.expiry, "2026-12-03");
    }

    #[test]
    fn rejects_missing_futures_search_rows_and_invalid_lot_sizes() {
        let response = serde_json::json!({"data":{"instruments":[
            {"security_id":"1","trading_symbol":"NIFTY26NOV26FUT","expiry":"2026-11-26","lot_size":65},
            {"security_id":"2","trading_symbol":"NIFTY26DEC03FUT","expiry":"2026-12-03","lot_size":0}
        ]}});
        assert!(
            front_nifty_future(&response, NaiveDate::from_ymd_opt(2026, 11, 30).unwrap()).is_err()
        );
        assert!(front_nifty_future(
            &serde_json::json!({}),
            NaiveDate::from_ymd_opt(2026, 11, 30).unwrap()
        )
        .is_err());
    }

    #[test]
    fn selects_nearest_option_expiry_independently_of_monthly_future_expiry() {
        let csv_text = "SECURITY_ID,INSTRUMENT_NAME,TRADING_SYMBOL,LOT_UNITS,EXPIRY_DATE,STRIKE_PRICE,OPTION_TYPE,SYMBOL_NAME\n1,FUTIDX,NIFTY-FUT,65,2026-12-31,0,,NIFTY\n2,OPTIDX,NIFTY-WEEKLY-CE,65,2026-12-01,26100,CE,NIFTY\n3,OPTIDX,NIFTY-MONTHLY-PE,65,2026-12-31,26100,PE,NIFTY\n";
        let records = instrument_master(csv_text).unwrap();
        let expiry =
            front_nifty_option_expiry(&records, NaiveDate::from_ymd_opt(2026, 11, 30).unwrap())
                .unwrap();
        assert_eq!(expiry, "2026-12-01");
    }

    #[test]
    fn rejects_malformed_instrument_master() {
        assert!(instrument_master("wrong,headers\na,b\n").is_err());
    }

    #[test]
    fn historical_join_uses_only_timestamps_shared_by_future_and_both_options() {
        let candle = |ts, close, volume| ApiCandle {
            ts,
            open: close - 1.0,
            high: close + 2.0,
            low: close - 2.0,
            c: close,
            volume,
        };
        let futures = HashMap::from([
            (100, candle(100, 26010.0, 1200.0)),
            (200, candle(200, 26020.0, 1300.0)),
        ]);
        let calls = HashMap::from([
            (100, candle(100, 95.0, 10.0)),
            (200, candle(200, 105.0, 11.0)),
        ]);
        let puts = HashMap::from([(100, candle(100, 90.0, 9.0))]);
        let bars = aligned_option_bars(&futures, &calls, &puts, 26000.0).unwrap();
        assert_eq!(bars.len(), 1);
        assert_eq!(bars[0].timestamp, 100);
        assert_eq!(bars[0].close, 26010.0);
        assert_eq!(bars[0].volume, 1200.0);
        assert_eq!(bars[0].call_premium, 95.0);
        assert_eq!(bars[0].put_premium, 90.0);
    }

    #[test]
    fn rejects_malformed_ohlc() {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        writeln!(
            f,
            "timestamp,open,high,low,close,volume,atm_strike,call_premium,put_premium"
        )
        .unwrap();
        writeln!(f, "1,10,9,8,9,100,10,1,1").unwrap();
        assert!(load_csv(f.path())
            .unwrap_err()
            .to_string()
            .contains("row 2"));
    }

    #[test]
    fn missing_file_is_an_error() {
        assert!(load_csv("missing-data.csv").is_err());
    }
}
