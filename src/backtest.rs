use crate::{
    config::Config,
    data::Bar,
    orderflow::{self, Side},
    risk,
    strategy::{self, OptionType},
};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize)]
pub struct Trade {
    pub entry_timestamp: i64,
    pub exit_timestamp: i64,
    pub option_type: String,
    pub strike: f64,
    pub quantity: u32,
    pub entry_price: f64,
    pub exit_price: f64,
    pub pnl: f64,
    pub exit_reason: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Metrics {
    pub trades: usize,
    pub win_rate: f64,
    pub precision: f64,
    pub profit_factor: f64,
    pub max_drawdown: f64,
    pub expectancy: f64,
    pub trade_sharpe: f64,
    pub net_pnl: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct BacktestResult {
    pub metrics: Metrics,
    pub trades: Vec<Trade>,
}

#[derive(Clone, Debug, Serialize)]
pub struct WalkForward {
    pub train: Metrics,
    pub validation: Metrics,
    pub out_of_sample: Metrics,
}

pub fn run(bars: &[Bar], config: &Config) -> BacktestResult {
    let mut trades = Vec::new();
    let mut day_pnl: HashMap<i64, f64> = HashMap::new();
    let mut i = 0;
    while i + 1 < bars.len() {
        if !config.is_open_at(bars[i].timestamp, bars[i].expiry_day.unwrap_or(false)) {
            i += 1;
            continue;
        }
        let evaluation = orderflow::evaluate(bars, i);
        let Some(signal) =
            strategy::map_signal(&bars[i], &evaluation, config.max_option_spread_bps)
        else {
            i += 1;
            continue;
        };
        let entry_bar = &bars[i + 1];
        if !config.is_open_at(entry_bar.timestamp, entry_bar.expiry_day.unwrap_or(false)) {
            i += 1;
            continue;
        }
        let Some(entry_mark) = premium(entry_bar, signal.option_type, signal.is_itm) else {
            i += 1;
            continue;
        };
        if !(config.min_option_premium..=config.max_option_premium).contains(&entry_mark) {
            i += 1;
            continue;
        }
        let quantity = risk::quantity(config.starting_capital, entry_mark, &config.risk);
        let day = ist_day(entry_bar.timestamp);
        if quantity == 0
            || !risk::within_daily_limit(*day_pnl.get(&day).unwrap_or(&0.0), &config.risk)
        {
            i += 1;
            continue;
        }
        let entry = buy_fill(entry_mark, config);
        let stop = entry * (1.0 - config.risk.stop_fraction);
        let target = entry * (1.0 + config.risk.target_fraction);
        let mut exit_idx = i + 1;
        let mut reason = "session_end";
        for j in i + 1..bars.len() {
            if !config.is_open_at(bars[j].timestamp, bars[j].expiry_day.unwrap_or(false)) {
                exit_idx = j - 1;
                reason = "session_close";
                break;
            }
            let Some(mark) = premium(&bars[j], signal.option_type, signal.is_itm) else {
                exit_idx = j - 1;
                reason = "missing_option_quote";
                break;
            };
            exit_idx = j;
            let next_side = orderflow::evaluate(bars, j).side;
            if mark <= stop {
                exit_idx = j;
                reason = "premium_stop";
                break;
            }
            if mark >= target {
                exit_idx = j;
                reason = "premium_target";
                break;
            }
            if (signal.option_type == OptionType::Call && next_side == Side::Bearish)
                || (signal.option_type == OptionType::Put && next_side == Side::Bullish)
            {
                exit_idx = j;
                reason = "reversed_signal";
                break;
            }
        }
        let exit_mark = premium(&bars[exit_idx], signal.option_type, signal.is_itm)
            .expect("exit row has a selected option premium");
        let exit = sell_fill(exit_mark, config);
        let fees = f64::from(quantity) * (entry + exit) * config.fee_bps / 10_000.0;
        let pnl = f64::from(quantity) * (exit - entry) - fees;
        *day_pnl.entry(day).or_default() += pnl;
        trades.push(Trade {
            entry_timestamp: entry_bar.timestamp,
            exit_timestamp: bars[exit_idx].timestamp,
            option_type: match signal.option_type {
                OptionType::Call => "CE",
                OptionType::Put => "PE",
            }
            .into(),
            strike: signal.strike,
            quantity,
            entry_price: entry,
            exit_price: exit,
            pnl,
            exit_reason: reason.into(),
        });
        i = exit_idx + 1;
    }
    let metrics = metrics(&trades);
    BacktestResult { metrics, trades }
}

pub fn walk_forward(bars: &[Bar], config: &Config) -> WalkForward {
    let train_end = bars.len() * 60 / 100;
    let validation_end = bars.len() * 80 / 100;
    WalkForward {
        train: metrics(&run(&bars[..train_end], config).trades),
        validation: metrics(&run(&bars[train_end..validation_end], config).trades),
        out_of_sample: metrics(&run(&bars[validation_end..], config).trades),
    }
}

fn premium(bar: &Bar, option_type: OptionType, is_itm: bool) -> Option<f64> {
    match (option_type, is_itm) {
        (OptionType::Call, true) => bar.itm_call_premium,
        (OptionType::Put, true) => bar.itm_put_premium,
        (OptionType::Call, false) => Some(bar.call_premium),
        (OptionType::Put, false) => Some(bar.put_premium),
    }
}

fn buy_fill(mark: f64, config: &Config) -> f64 {
    mark * (1.0 + config.spread_bps / 20_000.0 + config.slippage_bps / 10_000.0)
}

fn sell_fill(mark: f64, config: &Config) -> f64 {
    mark * (1.0 - config.spread_bps / 20_000.0 - config.slippage_bps / 10_000.0)
}

fn ist_day(epoch_seconds: i64) -> i64 {
    (epoch_seconds + 19_800).div_euclid(86_400)
}

pub fn metrics(trades: &[Trade]) -> Metrics {
    if trades.is_empty() {
        return Metrics::default();
    }
    let wins: Vec<f64> = trades
        .iter()
        .filter(|t| t.pnl > 0.0)
        .map(|t| t.pnl)
        .collect();
    let losses: Vec<f64> = trades
        .iter()
        .filter(|t| t.pnl < 0.0)
        .map(|t| t.pnl.abs())
        .collect();
    let net_pnl = trades.iter().map(|t| t.pnl).sum::<f64>();
    let win_rate = wins.len() as f64 / trades.len() as f64;
    let mean = net_pnl / trades.len() as f64;
    let variance = trades.iter().map(|t| (t.pnl - mean).powi(2)).sum::<f64>() / trades.len() as f64;
    let mut equity = 0.0;
    let mut peak: f64 = 0.0;
    let mut max_drawdown: f64 = 0.0;
    for trade in trades {
        equity += trade.pnl;
        peak = peak.max(equity);
        max_drawdown = max_drawdown.max(peak - equity);
    }
    Metrics {
        trades: trades.len(),
        win_rate,
        precision: win_rate,
        profit_factor: if wins.is_empty() {
            0.0
        } else if losses.is_empty() {
            f64::INFINITY
        } else {
            wins.iter().sum::<f64>() / losses.iter().sum::<f64>()
        },
        max_drawdown,
        expectancy: mean,
        trade_sharpe: if variance > 0.0 {
            mean / variance.sqrt() * (trades.len() as f64).sqrt()
        } else {
            0.0
        },
        net_pnl,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::load_csv;

    #[test]
    fn fixture_runs_through_backtest_and_walk_forward_pipeline() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/data/sample.csv");
        let bars = load_csv(path).unwrap();
        let result = run(&bars, &Config::default());
        assert!(!result.trades.is_empty());
        assert!(result.metrics.net_pnl.is_finite());
        let folds = walk_forward(&bars, &Config::default());
        assert_eq!(
            folds.train.trades + folds.validation.trades + folds.out_of_sample.trades,
            run(&bars, &Config::default()).trades.len()
        );
    }
}
