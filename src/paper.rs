use crate::{
    backtest::{self, BacktestResult},
    broker::{Broker, IndmoneyClient},
    config::Config,
    data::{self, Bar, InstrumentRecord},
    orderflow::{self, Side},
};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Write},
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub fn replay(bars: &[Bar], config: &Config) -> BacktestResult {
    backtest::run(bars, config)
}

const INITIAL_STOP: f64 = 0.15;
const TAKE_PROFIT: f64 = 0.35;
const TRAIL_ACTIVATION: f64 = 0.08;
const TRAIL_DISTANCE: f64 = 0.08;
const MAX_TRADES_PER_DAY: usize = 3;
const COOLDOWN_SECONDS: i64 = 10 * 60;
const STATUS_INTERVAL_SECONDS: i64 = 15;

struct LiveObservation {
    timestamp: i64,
    prior: f64,
    price: f64,
    high: f64,
    low: f64,
    volume: f64,
    bid_depth: Option<f64>,
    ask_depth: Option<f64>,
    oi: Option<f64>,
    poc: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PaperPosition {
    entry_ts: i64,
    expiry: String,
    security_id: String,
    trading_symbol: String,
    side: String,
    strike: f64,
    lot_size: u32,
    entry_ask: f64,
    entry_fee: f64,
    high_water: f64,
    stop_price: f64,
    target_price: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum LedgerEvent {
    SessionFunds {
        timestamp: i64,
        option_buy_funds: f64,
    },
    Entry {
        timestamp: i64,
        position: PaperPosition,
    },
    HighWater {
        timestamp: i64,
        security_id: String,
        price: f64,
    },
    Exit {
        timestamp: i64,
        security_id: String,
        price: f64,
        fee: f64,
        pnl: f64,
        reason: String,
    },
    FeedError {
        timestamp: i64,
        message: String,
    },
}

#[derive(Default)]
struct LedgerState {
    open: Option<PaperPosition>,
    events: Vec<LedgerEvent>,
}

impl LedgerState {
    fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let file =
            File::open(path).with_context(|| format!("open paper ledger {}", path.display()))?;
        let mut state = Self::default();
        for (index, line) in BufReader::new(file).lines().enumerate() {
            let line = line.with_context(|| format!("read paper ledger line {}", index + 1))?;
            if line.trim().is_empty() {
                continue;
            }
            let event: LedgerEvent = serde_json::from_str(&line)
                .with_context(|| format!("parse paper ledger line {}", index + 1))?;
            match &event {
                LedgerEvent::Entry { position, .. } => {
                    if state.open.is_some() {
                        bail!("paper ledger contains a second entry before the prior exit")
                    }
                    state.open = Some(position.clone());
                }
                LedgerEvent::HighWater {
                    security_id, price, ..
                } => {
                    if let Some(position) = state.open.as_mut() {
                        if position.security_id == *security_id {
                            position.high_water = position.high_water.max(*price);
                        }
                    }
                }
                LedgerEvent::Exit { security_id, .. } => {
                    if state
                        .open
                        .as_ref()
                        .is_some_and(|p| p.security_id == *security_id)
                    {
                        state.open = None;
                    }
                }
                LedgerEvent::SessionFunds { .. } | LedgerEvent::FeedError { .. } => {}
            }
            state.events.push(event);
        }
        Ok(state)
    }

    fn append(&mut self, path: &Path, event: LedgerEvent) -> Result<()> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create ledger directory {}", parent.display()))?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .with_context(|| format!("open paper ledger {}", path.display()))?;
        serde_json::to_writer(&mut file, &event).context("serialize paper ledger event")?;
        file.write_all(b"\n")
            .context("append paper ledger newline")?;
        file.sync_data().context("flush paper ledger event")?;
        match &event {
            LedgerEvent::Entry { position, .. } => self.open = Some(position.clone()),
            LedgerEvent::HighWater {
                security_id, price, ..
            } => {
                if let Some(position) = self.open.as_mut() {
                    if position.security_id == *security_id {
                        position.high_water = position.high_water.max(*price);
                    }
                }
            }
            LedgerEvent::Exit { security_id, .. } => {
                if self
                    .open
                    .as_ref()
                    .is_some_and(|p| p.security_id == *security_id)
                {
                    self.open = None;
                }
            }
            LedgerEvent::SessionFunds { .. } | LedgerEvent::FeedError { .. } => {}
        }
        self.events.push(event);
        Ok(())
    }

    fn entries_today(&self, day: NaiveDate) -> usize {
        self.events
            .iter()
            .filter(|event| match event {
                LedgerEvent::Entry { timestamp, .. } => ist_date(*timestamp) == day,
                _ => false,
            })
            .count()
    }

    fn realized_pnl(&self) -> f64 {
        self.events
            .iter()
            .filter_map(|event| match event {
                LedgerEvent::Exit { pnl, .. } => Some(*pnl),
                _ => None,
            })
            .sum()
    }

    fn realized_pnl_today(&self, day: NaiveDate) -> f64 {
        self.events
            .iter()
            .filter_map(|event| match event {
                LedgerEvent::Exit { timestamp, pnl, .. } if ist_date(*timestamp) == day => {
                    Some(*pnl)
                }
                _ => None,
            })
            .sum()
    }

    fn last_exit_ts(&self) -> Option<i64> {
        self.events.iter().rev().find_map(|event| match event {
            LedgerEvent::Exit { timestamp, .. } => Some(*timestamp),
            _ => None,
        })
    }
}

#[derive(Clone, Debug)]
struct OptionLeg {
    security_id: String,
    trading_symbol: String,
    side: String,
    strike: f64,
    bid: f64,
    ask: f64,
    lot_size: u32,
}

pub fn run_live(client: &IndmoneyClient, config: &Config, ledger_path: &Path) -> Result<()> {
    let mut ledger = LedgerState::load(ledger_path)?;
    let now = Utc::now().timestamp();
    if let Some(position) = ledger.open.as_ref() {
        if ist_date(position.entry_ts) != ist_date(now) {
            bail!("ledger has an overnight paper position; inspect it and close/reset the paper session before continuing")
        }
    }

    let mut option_buy_funds = read_option_buy_funds(&client.funds()?)?;
    ledger.append(
        ledger_path,
        LedgerEvent::SessionFunds {
            timestamp: now,
            option_buy_funds,
        },
    )?;
    let instruments = data::instrument_master(&client.instrument_master("fno")?)?;
    let today = ist_date(now);
    let future = data::front_nifty_future(&instruments, today)?;
    let future_expiry = normalize_expiry(&future.expiry_date)?;
    let expiry = normalize_expiry(&data::front_nifty_option_expiry(&instruments, today)?)?;
    let lot_size = positive_u32(&future.lot_units).context("NIFTY future has invalid lot size")?;
    let future_code = format!("NFO_{}", future.security_id);
    println!("Paper session ready: broker option-buy funds ₹{option_buy_funds:.2}; future {} (expiry {}); option expiry {}; futures lot {}. No orders will be sent.", future.trading_symbol, future_expiry, expiry, lot_size);

    let mut bars = Vec::<Bar>::new();
    let mut volume_profile = HashMap::<i64, f64>::new();
    let mut previous_volume = None::<f64>;
    let mut previous_oi = None::<f64>;
    let mut previous_price = None::<f64>;
    let mut last_refresh = Instant::now();
    let mut last_report = 0_i64;

    loop {
        let loop_start = Instant::now();
        let timestamp = Utc::now().timestamp();
        if !config.is_open_at(
            timestamp,
            ist_date(timestamp).format("%Y-%m-%d").to_string() == expiry,
        ) {
            if let Some(position) = ledger.open.clone() {
                let chain_bid = client
                    .option_chain(&expiry, 20)
                    .ok()
                    .and_then(|chain| {
                        chain_leg_by_id(&chain, &position.security_id, &instruments, &expiry)
                    })
                    .map(|leg| leg.bid);
                let bid = chain_bid.or_else(|| {
                    client
                        .market_depth(&format!("NFO_{}", position.security_id))
                        .ok()
                        .and_then(|value| best_bid_from_depth(&value, &position.security_id))
                });
                if let Some(bid) = bid {
                    exit_position(
                        client,
                        ledger_path,
                        &mut ledger,
                        &position,
                        bid,
                        "session_close",
                        timestamp,
                    )?;
                } else {
                    log_feed_error(
                        ledger_path,
                        &mut ledger,
                        "session close could not fetch a valid bid for the open paper position; ledger remains open for manual review".into(),
                        timestamp,
                    )?;
                }
            }
            println!("Paper session stopped outside configured NIFTY session.");
            break;
        }

        let future_snapshot = match client.full_quotes(&future_code) {
            Ok(value) => value,
            Err(error) => {
                log_feed_error(ledger_path, &mut ledger, error.to_string(), timestamp)?;
                thread::sleep(Duration::from_secs(1));
                continue;
            }
        };
        let Some(future_quote) = quote_for(&future_snapshot, &future_code) else {
            log_feed_error(
                ledger_path,
                &mut ledger,
                "NIFTY futures quote missing required instrument".into(),
                timestamp,
            )?;
            thread::sleep(Duration::from_secs(1));
            continue;
        };
        let Some(price) = required_number(future_quote, "live_price") else {
            log_feed_error(
                ledger_path,
                &mut ledger,
                "NIFTY futures quote has no valid positive live_price".into(),
                timestamp,
            )?;
            thread::sleep(Duration::from_secs(1));
            continue;
        };
        let Some(cumulative_volume) = optional_number(future_quote, "volume")
            .filter(|value| value.is_finite() && *value >= 0.0)
        else {
            log_feed_error(
                ledger_path,
                &mut ledger,
                "NIFTY futures quote has no valid cumulative volume".into(),
                timestamp,
            )?;
            thread::sleep(Duration::from_secs(1));
            continue;
        };
        let oi = optional_number(future_quote, "open_interest");
        let depth = future_quote
            .get("market_depth")
            .and_then(|v| v.get("aggregate"));
        let bid_depth = depth.and_then(|v| parse_quantity(v.get("total_buy")));
        let ask_depth = depth.and_then(|v| parse_quantity(v.get("total_sell")));
        let volume = previous_volume.map_or(0.0, |v| (cumulative_volume - v).max(0.0));
        previous_volume = Some(cumulative_volume);
        let prior_price = previous_price.unwrap_or(price);
        let (bar_high, bar_low) = (price.max(prior_price), price.min(prior_price));
        let bin = (price / 5.0).round() as i64;
        if volume > 0.0 {
            *volume_profile.entry(bin).or_default() += volume;
        }
        let poc = volume_profile
            .iter()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(bin, _)| *bin as f64 * 5.0);
        let mut bar = live_bar(LiveObservation {
            timestamp,
            prior: prior_price,
            price,
            high: bar_high,
            low: bar_low,
            volume,
            bid_depth,
            ask_depth,
            oi,
            poc,
        });
        let oi_change_support = oi.zip(previous_oi);
        previous_oi = oi;
        if oi_change_support.is_none() {
            bar.oi = None;
        }
        bars.push(bar);
        if bars.len() > 1000 {
            bars.remove(0);
        }
        previous_price = Some(price);

        let chain = match client.option_chain(&expiry, 20) {
            Ok(value) => value,
            Err(error) => {
                log_feed_error(ledger_path, &mut ledger, error.to_string(), timestamp)?;
                if let Some(position) = ledger.open.clone() {
                    refresh_open_position_from_depth(
                        client,
                        ledger_path,
                        &mut ledger,
                        &position,
                        timestamp,
                    )?;
                }
                thread::sleep(Duration::from_secs(1));
                continue;
            }
        };
        let underlying = optional_number(&chain, "underlying_ltp").unwrap_or(price);

        if let Some(position) = ledger.open.clone() {
            if let Some(leg) = chain_leg_by_id(&chain, &position.security_id, &instruments, &expiry)
            {
                refresh_open_position_from_bid(
                    client,
                    ledger_path,
                    &mut ledger,
                    &position,
                    leg.bid,
                    timestamp,
                )?;
            } else {
                log_feed_error(ledger_path, &mut ledger, "open option absent from current option chain; using direct market-depth quote for exit checks".into(), timestamp)?;
                refresh_open_position_from_depth(
                    client,
                    ledger_path,
                    &mut ledger,
                    &position,
                    timestamp,
                )?;
            }
        } else if bars.len() >= 2 {
            let evaluation = orderflow::evaluate(&bars, bars.len() - 1);
            let day = ist_date(timestamp);
            let entries = ledger.entries_today(day);
            let last_exit = ledger.last_exit_ts();
            let cooldown_ok =
                last_exit.is_none_or(|exit| timestamp.saturating_sub(exit) >= COOLDOWN_SECONDS);
            let realized_today = ledger.realized_pnl_today(day);
            let loss_limit_ok = realized_today > -config.risk.daily_loss_limit;
            if evaluation.side != Side::Neutral
                && can_enter(
                    entries,
                    last_exit,
                    timestamp,
                    realized_today,
                    config.risk.daily_loss_limit,
                )
            {
                if let Some(leg) = choose_eligible_leg(
                    &chain,
                    &instruments,
                    &expiry,
                    underlying,
                    evaluation.side,
                    config,
                ) {
                    let quantity = leg.lot_size;
                    let estimated_cost = leg.ask * f64::from(quantity);
                    if estimated_cost <= option_buy_funds {
                        let entry_fee = match client.option_order_charges(
                            &leg.security_id,
                            quantity,
                            leg.ask,
                            "BUY",
                        ) {
                            Ok(fee) => Some(fee),
                            Err(error) => {
                                log_feed_error(
                                    ledger_path,
                                    &mut ledger,
                                    format!("paper entry fee estimate failed: {error}"),
                                    timestamp,
                                )?;
                                None
                            }
                        };
                        if let Some(entry_fee) =
                            entry_fee.filter(|fee| estimated_cost + *fee <= option_buy_funds)
                        {
                            let position = PaperPosition {
                                entry_ts: timestamp,
                                expiry: expiry.clone(),
                                security_id: leg.security_id.clone(),
                                trading_symbol: leg.trading_symbol.clone(),
                                side: leg.side.clone(),
                                strike: leg.strike,
                                lot_size: quantity,
                                entry_ask: leg.ask,
                                entry_fee,
                                high_water: leg.ask,
                                stop_price: leg.ask * (1.0 - INITIAL_STOP),
                                target_price: leg.ask * (1.0 + TAKE_PROFIT),
                            };
                            ledger.append(
                                ledger_path,
                                LedgerEvent::Entry {
                                    timestamp,
                                    position: position.clone(),
                                },
                            )?;
                            println!("\nPAPER ENTRY {} {} x{} ask ₹{:.2} SL ₹{:.2} target ₹{:.2}; signal {:?} score {}/4; absorption {}; features: price-delta proxy, depth imbalance proxy, session POC proxy, OI when supplied.",
                            position.trading_symbol, position.side, quantity, position.entry_ask,
                            position.stop_price, position.target_price, evaluation.side, evaluation.score,
                            if evaluation.absorption_available { "checked" } else { "unavailable (no aggressor-side volume in live quote feed)" });
                        } else {
                            if entry_fee.is_some() {
                                println!("Eligible option exceeds available option-buy funds after estimated charges; entry skipped.");
                            }
                        }
                    }
                }
            }
            let state = if !loss_limit_ok {
                "daily loss limit"
            } else if !cooldown_ok {
                "cooldown"
            } else if entries >= MAX_TRADES_PER_DAY {
                "daily trade cap"
            } else {
                match evaluation.side {
                    Side::Bullish => "bullish proxy signal",
                    Side::Bearish => "bearish proxy signal",
                    Side::Neutral => "no signal",
                }
            };
            if last_report == 0 || timestamp.saturating_sub(last_report) >= STATUS_INTERVAL_SECONDS
            {
                println!("{} NIFTY FUT {:.2}; {} ({} entries today); absorption {}; paper funds ₹{:.2}; cumulative paper P&L ₹{:.2}",
                    ist_datetime(timestamp), price, state, entries,
                    if evaluation.absorption_available { "checked" } else { "unavailable (aggressor volumes missing)" },
                    option_buy_funds, ledger.realized_pnl());
                last_report = timestamp;
            }
        }

        if last_refresh.elapsed() >= Duration::from_secs(60) {
            last_refresh = Instant::now();
            match client
                .funds()
                .and_then(|value| read_option_buy_funds(&value))
            {
                Ok(funds) => {
                    option_buy_funds = funds;
                    ledger.append(
                        ledger_path,
                        LedgerEvent::SessionFunds {
                            timestamp: Utc::now().timestamp(),
                            option_buy_funds,
                        },
                    )?;
                    println!("\nBroker-reported option-buy funds refreshed: ₹{option_buy_funds:.2}; paper P&L remains separate.");
                }
                Err(error) => log_feed_error(
                    ledger_path,
                    &mut ledger,
                    format!("funds refresh failed; retaining last broker snapshot: {error}"),
                    Utc::now().timestamp(),
                )?,
            }
        }
        let elapsed = loop_start.elapsed();
        if elapsed < Duration::from_secs(1) {
            thread::sleep(Duration::from_secs(1) - elapsed);
        }
    }
    Ok(())
}

fn live_bar(observation: LiveObservation) -> Bar {
    Bar {
        timestamp: observation.timestamp,
        open: observation.prior,
        high: observation.high,
        low: observation.low,
        close: observation.price,
        volume: observation.volume,
        buy_volume: None,
        sell_volume: None,
        bid_depth: observation.bid_depth,
        ask_depth: observation.ask_depth,
        oi: observation.oi,
        poc: observation.poc,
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
        atm_strike: (observation.price / 50.0).round() * 50.0,
        call_premium: 1.0,
        put_premium: 1.0,
    }
}

fn read_option_buy_funds(value: &Value) -> Result<f64> {
    value
        .pointer("/data/detailed_avl_balance/option_buy")
        .and_then(|amount| {
            amount.as_f64().or_else(|| {
                amount
                    .as_str()
                    .and_then(|text| text.replace(',', "").parse().ok())
            })
        })
        .filter(|v| v.is_finite() && *v >= 0.0)
        .context("INDstocks funds response missing data.detailed_avl_balance.option_buy")
}

fn quote_for<'a>(value: &'a Value, scrip_code: &str) -> Option<&'a Value> {
    value.get("data")?.get(scrip_code)
}

fn required_number(value: &Value, field: &str) -> Option<f64> {
    optional_number(value, field).filter(|v| v.is_finite() && *v > 0.0)
}

fn optional_number(value: &Value, field: &str) -> Option<f64> {
    value
        .get(field)
        .and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok()))
}

fn parse_quantity(value: Option<&Value>) -> Option<f64> {
    value
        .and_then(|v| {
            v.as_f64()
                .or_else(|| v.as_str().and_then(|s| s.replace(',', "").parse().ok()))
        })
        .filter(|v| v.is_finite() && *v >= 0.0)
}

fn positive_u32(value: &str) -> Option<u32> {
    value.trim().parse::<u32>().ok().filter(|v| *v > 0)
}

fn active_stop(position: &PaperPosition, high_water: f64) -> (f64, bool) {
    let active = high_water >= position.entry_ask * (1.0 + TRAIL_ACTIVATION);
    let stop = if active {
        position.stop_price.max(high_water * (1.0 - TRAIL_DISTANCE))
    } else {
        position.stop_price
    };
    (stop, active)
}

fn can_enter(
    entries_today: usize,
    last_exit_ts: Option<i64>,
    timestamp: i64,
    realized_pnl_today: f64,
    daily_loss_limit: f64,
) -> bool {
    entries_today < MAX_TRADES_PER_DAY
        && last_exit_ts.is_none_or(|exit| timestamp.saturating_sub(exit) >= COOLDOWN_SECONDS)
        && realized_pnl_today > -daily_loss_limit
}

fn exit_reason(
    position: &PaperPosition,
    bid: f64,
    stop: f64,
    trail_active: bool,
) -> Option<&'static str> {
    if bid >= position.target_price {
        Some("target")
    } else if bid <= stop {
        Some(if trail_active {
            "trailing_stop"
        } else {
            "stop_loss"
        })
    } else {
        None
    }
}

fn normalize_expiry(value: &str) -> Result<String> {
    let date = NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(value, "%d-%b-%Y"))
        .context("NIFTY contract master has an unsupported expiry date")?;
    Ok(date.format("%Y-%m-%d").to_string())
}

fn parse_option_chain(
    value: &Value,
    instruments: &[InstrumentRecord],
    _expiry: &str,
) -> Vec<OptionLeg> {
    let Some(strikes) = value.pointer("/data/strikes").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for (strike_text, legs) in strikes {
        let Ok(strike) = strike_text.parse::<f64>() else {
            continue;
        };
        for (key, side) in [("ce", "CE"), ("pe", "PE")] {
            let Some(leg) = legs.get(key) else { continue };
            let Some(security_id) = leg.get("security_id").and_then(Value::as_str) else {
                continue;
            };
            let Some(instrument) = instruments.iter().find(|row| {
                row.security_id == security_id
                    && normalize_expiry(&row.expiry_date).ok().as_deref() == Some(_expiry)
            }) else {
                continue;
            };
            let (Some(bid), Some(ask)) = (
                required_number(leg, "top_bid_price"),
                required_number(leg, "top_ask_price"),
            ) else {
                continue;
            };
            if ask < bid {
                continue;
            }
            result.push(OptionLeg {
                security_id: security_id.to_string(),
                trading_symbol: leg
                    .get("trading_symbol")
                    .and_then(Value::as_str)
                    .unwrap_or(&instrument.trading_symbol)
                    .to_string(),
                side: side.to_string(),
                strike,
                bid,
                ask,
                lot_size: positive_u32(&instrument.lot_units).unwrap_or(0),
            });
        }
    }
    result
}

fn choose_eligible_leg(
    chain: &Value,
    instruments: &[InstrumentRecord],
    expiry: &str,
    underlying: f64,
    side: Side,
    config: &Config,
) -> Option<OptionLeg> {
    let needed = match side {
        Side::Bullish => "CE",
        Side::Bearish => "PE",
        Side::Neutral => return None,
    };
    parse_option_chain(chain, instruments, expiry)
        .into_iter()
        .filter(|leg| {
            leg.side == needed
                && (config.min_option_premium..=config.max_option_premium).contains(&leg.ask)
                && leg.lot_size > 0
                && leg.bid > 0.0
                && spread_bps(leg.bid, leg.ask)
                    .is_some_and(|spread| spread <= config.max_option_spread_bps)
        })
        .min_by(|a, b| {
            (a.strike - underlying)
                .abs()
                .total_cmp(&(b.strike - underlying).abs())
        })
}

fn spread_bps(bid: f64, ask: f64) -> Option<f64> {
    let mid = (bid + ask) / 2.0;
    (bid.is_finite() && ask.is_finite() && bid > 0.0 && ask >= bid && mid > 0.0)
        .then_some((ask - bid) / mid * 10_000.0)
}

fn best_bid_from_depth(value: &Value, security_id: &str) -> Option<f64> {
    let code = format!("NFO_{security_id}");
    value
        .pointer(&format!("/data/{code}/market_depth/depth/0/buy"))
        .and_then(|buy| required_number(buy, "price"))
}

fn refresh_open_position_from_depth(
    client: &IndmoneyClient,
    ledger_path: &Path,
    ledger: &mut LedgerState,
    position: &PaperPosition,
    timestamp: i64,
) -> Result<()> {
    let code = format!("NFO_{}", position.security_id);
    match client
        .market_depth(&code)
        .ok()
        .and_then(|value| best_bid_from_depth(&value, &position.security_id))
    {
        Some(bid) => refresh_open_position_from_bid(
            client,
            ledger_path,
            ledger,
            position,
            bid,
            timestamp,
        ),
        None => log_feed_error(
            ledger_path,
            ledger,
            "direct market-depth fallback has no valid best bid; holding paper position without an exit mark".into(),
            timestamp,
        ),
    }
}

fn refresh_open_position_from_bid(
    client: &IndmoneyClient,
    ledger_path: &Path,
    ledger: &mut LedgerState,
    position: &PaperPosition,
    bid: f64,
    timestamp: i64,
) -> Result<()> {
    let high_water = position.high_water.max(bid);
    if high_water > position.high_water {
        ledger.append(
            ledger_path,
            LedgerEvent::HighWater {
                timestamp,
                security_id: position.security_id.clone(),
                price: high_water,
            },
        )?;
    }
    let (stop, trail_active) = active_stop(position, high_water);
    if let Some(reason) = exit_reason(position, bid, stop, trail_active) {
        exit_position(
            client,
            ledger_path,
            ledger,
            position,
            bid,
            reason,
            timestamp,
        )
    } else {
        print!(
            "\r{} {} bid ₹{:.2} high ₹{:.2} stop ₹{:.2} target ₹{:.2} paper uPnL ₹{:.2}   ",
            ist_datetime(timestamp),
            position.trading_symbol,
            bid,
            high_water,
            stop,
            position.target_price,
            (bid - position.entry_ask) * f64::from(position.lot_size) - position.entry_fee
        );
        let _ = std::io::stdout().flush();
        Ok(())
    }
}

fn chain_leg_by_id(
    chain: &Value,
    id: &str,
    instruments: &[InstrumentRecord],
    expiry: &str,
) -> Option<OptionLeg> {
    parse_option_chain(chain, instruments, expiry)
        .into_iter()
        .find(|leg| leg.security_id == id)
}

fn exit_position(
    client: &IndmoneyClient,
    ledger_path: &Path,
    ledger: &mut LedgerState,
    position: &PaperPosition,
    bid: f64,
    reason: &str,
    timestamp: i64,
) -> Result<()> {
    if bid <= 0.0 || !bid.is_finite() {
        bail!("refusing paper exit with invalid option bid")
    }
    let (exit_fee, fee_complete) =
        match client.option_order_charges(&position.security_id, position.lot_size, bid, "SELL") {
            Ok(fee) => (fee, true),
            Err(error) => {
                log_feed_error(
                    ledger_path,
                    ledger,
                    format!(
                        "paper exit fee estimate failed; realized P&L omits exit charge: {error}"
                    ),
                    timestamp,
                )?;
                (0.0, false)
            }
        };
    let pnl =
        (bid - position.entry_ask) * f64::from(position.lot_size) - position.entry_fee - exit_fee;
    ledger.append(
        ledger_path,
        LedgerEvent::Exit {
            timestamp,
            security_id: position.security_id.clone(),
            price: bid,
            fee: exit_fee,
            pnl,
            reason: if fee_complete {
                reason.to_string()
            } else {
                format!("{reason}; exit fee unavailable")
            },
        },
    )?;
    println!("\nPAPER EXIT {} bid ₹{bid:.2}; gross {:.2}, {}fees {:.2}, reported net P&L ₹{pnl:.2}; reason {reason}.",
        position.trading_symbol, (bid - position.entry_ask) * f64::from(position.lot_size),
        if fee_complete { "estimated " } else { "incomplete " }, position.entry_fee + exit_fee);
    Ok(())
}

fn log_feed_error(
    path: &Path,
    ledger: &mut LedgerState,
    message: String,
    timestamp: i64,
) -> Result<()> {
    let already_reported = ledger.events.iter().rev().find_map(|event| match event {
        LedgerEvent::FeedError {
            timestamp: prior_ts,
            message: prior_message,
        } => Some(prior_message == &message && timestamp.saturating_sub(*prior_ts) < 30),
        _ => None,
    });
    if already_reported == Some(true) {
        return Ok(());
    }
    eprintln!("INDstocks paper feed unavailable: {message}; new entries paused.");
    ledger.append(path, LedgerEvent::FeedError { timestamp, message })
}

fn ist_date(timestamp: i64) -> NaiveDate {
    DateTime::<Utc>::from_timestamp(timestamp, 0)
        .unwrap_or_else(Utc::now)
        .with_timezone(&chrono::FixedOffset::east_opt(19_800).expect("valid IST offset"))
        .date_naive()
}

fn ist_datetime(timestamp: i64) -> String {
    DateTime::<Utc>::from_timestamp(timestamp, 0)
        .unwrap_or_else(Utc::now)
        .with_timezone(&chrono::FixedOffset::east_opt(19_800).expect("valid IST offset"))
        .format("%H:%M:%S IST")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_position() -> PaperPosition {
        PaperPosition {
            entry_ts: DateTime::parse_from_rfc3339("2026-11-30T10:00:00+05:30")
                .unwrap()
                .timestamp(),
            expiry: "2026-12-01".into(),
            security_id: "123".into(),
            trading_symbol: "NIFTY26DEC0126100CE".into(),
            side: "CE".into(),
            strike: 26100.0,
            lot_size: 65,
            entry_ask: 90.0,
            entry_fee: 10.0,
            high_water: 90.0,
            stop_price: 76.5,
            target_price: 121.5,
        }
    }

    fn option_record(id: &str, strike: &str, side: &str, lot: &str) -> InstrumentRecord {
        InstrumentRecord {
            security_id: id.into(),
            instrument_name: "OPTIDX".into(),
            trading_symbol: format!("NIFTY-{strike}-{side}"),
            lot_units: lot.into(),
            expiry_date: "2026-12-01".into(),
            strike_price: strike.into(),
            option_type: side.into(),
            symbol_name: "NIFTY".into(),
        }
    }

    #[test]
    fn uses_broker_reported_option_buy_funds_and_rejects_missing_value() {
        assert_eq!(
            read_option_buy_funds(
                &serde_json::json!({"data":{"detailed_avl_balance":{"option_buy":1234.5}}})
            )
            .unwrap(),
            1234.5
        );
        assert_eq!(
            read_option_buy_funds(
                &serde_json::json!({"data":{"detailed_avl_balance":{"option_buy":"1,234.50"}}})
            )
            .unwrap(),
            1234.5
        );
        assert!(read_option_buy_funds(&serde_json::json!({"data":{}})).is_err());
    }

    #[test]
    fn option_selection_includes_both_premium_bounds_and_prefers_nearest_atm() {
        let instruments = vec![
            option_record("1", "26050", "CE", "65"),
            option_record("2", "26100", "CE", "65"),
            option_record("3", "26150", "CE", "65"),
        ];
        let chain = serde_json::json!({"data":{"strikes":{
            "26050":{"ce":{"security_id":"1","trading_symbol":"NIFTY-26050-CE","last_price":79.0,"top_bid_price":78.0,"top_ask_price":80.0}},
            "26100":{"ce":{"security_id":"2","trading_symbol":"NIFTY-26100-CE","last_price":90.0,"top_bid_price":98.0,"top_ask_price":100.0}},
            "26150":{"ce":{"security_id":"3","trading_symbol":"NIFTY-26150-CE","last_price":100.0,"top_bid_price":100.0,"top_ask_price":101.0}}
        }}});
        let chosen = choose_eligible_leg(
            &chain,
            &instruments,
            "2026-12-01",
            26100.0,
            Side::Bullish,
            &Config::default(),
        )
        .unwrap();
        assert_eq!(chosen.security_id, "2");
        assert_eq!(chosen.ask, 100.0);
        assert_eq!(chosen.lot_size, 65);
        assert!(choose_eligible_leg(
            &chain,
            &instruments,
            "2026-12-01",
            26100.0,
            Side::Bearish,
            &Config::default(),
        )
        .is_none());
    }

    #[test]
    fn live_option_selection_rejects_spreads_above_configured_limit() {
        let instruments = vec![
            option_record("wide", "26100", "CE", "65"),
            option_record("tight", "26150", "CE", "65"),
        ];
        let chain = serde_json::json!({"data":{"strikes":{
            "26100":{"ce":{"security_id":"wide","top_bid_price":89.0,"top_ask_price":100.0}},
            "26150":{"ce":{"security_id":"tight","top_bid_price":98.0,"top_ask_price":100.0}}
        }}});
        let chosen = choose_eligible_leg(
            &chain,
            &instruments,
            "2026-12-01",
            26100.0,
            Side::Bullish,
            &Config::default(),
        )
        .unwrap();
        assert_eq!(chosen.security_id, "tight");
        let tight_config = Config {
            max_option_spread_bps: 200.0,
            ..Config::default()
        };
        assert!(choose_eligible_leg(
            &chain,
            &instruments,
            "2026-12-01",
            26100.0,
            Side::Bullish,
            &tight_config,
        )
        .is_none());
        assert_eq!(spread_bps(78.0, 82.0), Some(500.0));
    }

    #[test]
    fn direct_depth_quote_reads_documented_best_bid_and_rejects_missing_bid() {
        let value = serde_json::json!({"data":{"NFO_123":{"market_depth":{"depth":[
            {"buy":{"quantity":"10","price":"89.5"},"sell":{"quantity":"8","price":"90.0"}}
        ]}}}});
        assert_eq!(best_bid_from_depth(&value, "123"), Some(89.5));
        assert_eq!(best_bid_from_depth(&serde_json::json!({}), "123"), None);
    }

    #[test]
    fn premium_stops_target_and_trailing_stop_follow_requested_percentages() {
        let position = sample_position();
        assert_eq!(active_stop(&position, 90.0), (76.5, false));
        assert_eq!(exit_reason(&position, 76.5, 76.5, false), Some("stop_loss"));
        let (stop, active) = active_stop(&position, 120.0);
        assert!(active);
        assert!((stop - 110.4).abs() < 1e-9);
        assert_eq!(
            exit_reason(&position, 110.4, stop, active),
            Some("trailing_stop")
        );
        assert_eq!(exit_reason(&position, 121.5, stop, active), Some("target"));
    }

    #[test]
    fn entry_guard_enforces_daily_cap_cooldown_and_realized_loss_limit() {
        let now = 1_800_000_000;
        assert!(can_enter(
            2,
            Some(now - COOLDOWN_SECONDS),
            now,
            0.0,
            5_000.0
        ));
        assert!(!can_enter(3, None, now, 0.0, 5_000.0));
        assert!(!can_enter(
            1,
            Some(now - COOLDOWN_SECONDS + 1),
            now,
            0.0,
            5_000.0
        ));
        assert!(!can_enter(1, None, now, -5_000.0, 5_000.0));
    }

    #[test]
    fn ledger_recovers_open_position_and_daily_limits_after_restart() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path();
        let position = sample_position();
        let day = ist_date(position.entry_ts);
        let mut state = LedgerState::default();
        state
            .append(
                path,
                LedgerEvent::Entry {
                    timestamp: position.entry_ts,
                    position: position.clone(),
                },
            )
            .unwrap();
        state
            .append(
                path,
                LedgerEvent::HighWater {
                    timestamp: position.entry_ts + 60,
                    security_id: position.security_id.clone(),
                    price: 120.0,
                },
            )
            .unwrap();
        let mut recovered = LedgerState::load(path).unwrap();
        assert_eq!(recovered.entries_today(day), 1);
        assert_eq!(
            recovered.entries_today(day.succ_opt().expect("next test date")),
            0
        );
        assert_eq!(recovered.open.as_ref().unwrap().high_water, 120.0);
        recovered
            .append(
                path,
                LedgerEvent::Exit {
                    timestamp: position.entry_ts + 120,
                    security_id: position.security_id,
                    price: 100.0,
                    fee: 20.0,
                    pnl: 630.0,
                    reason: "test".into(),
                },
            )
            .unwrap();
        let closed = LedgerState::load(path).unwrap();
        assert!(closed.open.is_none());
        assert_eq!(closed.realized_pnl_today(day), 630.0);
        assert_eq!(closed.last_exit_ts(), Some(position.entry_ts + 120));
    }

    #[test]
    fn malformed_ledger_fails_closed() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), "{broken json}\n").unwrap();
        assert!(LedgerState::load(file.path()).is_err());
    }

    #[test]
    fn repeated_feed_error_is_rate_limited_in_ledger() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut state = LedgerState::default();
        log_feed_error(file.path(), &mut state, "offline".into(), 100).unwrap();
        log_feed_error(file.path(), &mut state, "offline".into(), 101).unwrap();
        log_feed_error(file.path(), &mut state, "offline".into(), 130).unwrap();
        assert_eq!(state.events.len(), 2);
    }
}
