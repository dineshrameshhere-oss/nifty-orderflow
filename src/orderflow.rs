use crate::data::Bar;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Bullish,
    Bearish,
    Neutral,
}

#[derive(Clone, Debug)]
pub struct Evaluation {
    pub side: Side,
    pub score: u8,
    pub delta: f64,
    pub delta_ratio: f64,
    pub absorption: bool,
    pub absorption_available: bool,
    pub stacked_imbalance: bool,
    pub reasons: Vec<&'static str>,
}

pub fn delta(bar: &Bar, previous: Option<&Bar>) -> f64 {
    match (bar.buy_volume, bar.sell_volume) {
        (Some(buy), Some(sell)) => buy - sell,
        _ => {
            let prior_close = previous.map_or(bar.open, |prev| prev.close);
            if bar.close > prior_close {
                bar.volume
            } else if bar.close < prior_close {
                -bar.volume
            } else {
                0.0
            }
        }
    }
}

pub fn imbalance_side(bar: &Bar) -> Side {
    let Some((buy, sell)) = bar
        .buy_volume
        .zip(bar.sell_volume)
        .or_else(|| bar.bid_depth.zip(bar.ask_depth))
    else {
        return Side::Neutral;
    };
    if buy >= sell.max(1.0) * 1.5 {
        Side::Bullish
    } else if sell >= buy.max(1.0) * 1.5 {
        Side::Bearish
    } else {
        Side::Neutral
    }
}

pub fn oi_side(bar: &Bar, previous: Option<&Bar>) -> Side {
    let Some((oi, prior_oi)) = bar.oi.zip(previous.and_then(|p| p.oi)) else {
        return Side::Neutral;
    };
    let price_change = previous.map_or(bar.close - bar.open, |p| bar.close - p.close);
    if oi > prior_oi && price_change > 0.0 {
        Side::Bullish
    } else if oi > prior_oi && price_change < 0.0 {
        Side::Bearish
    } else {
        Side::Neutral
    }
}

pub fn absorption(bar: &Bar, recent: &[Bar]) -> bool {
    let Some((buy, sell)) = bar.buy_volume.zip(bar.sell_volume) else {
        return false;
    };
    if recent.is_empty() || bar.high <= bar.low {
        return false;
    }
    let average = recent.iter().map(|b| b.volume).sum::<f64>() / recent.len() as f64;
    let total = buy + sell;
    if average <= 0.0 || bar.volume < average * 1.5 || total <= 0.0 {
        return false;
    }
    let ratio = (buy - sell) / total;
    let close_location = (bar.close - bar.low) / (bar.high - bar.low);
    (ratio >= 0.20 && close_location <= 0.25) || (ratio <= -0.20 && close_location >= 0.75)
}

pub fn evaluate(bars: &[Bar], index: usize) -> Evaluation {
    let bar = &bars[index];
    let previous = index.checked_sub(1).map(|i| &bars[i]);
    let d = delta(bar, previous);
    let aggressor_volume = bar
        .buy_volume
        .zip(bar.sell_volume)
        .map(|(b, s)| b + s)
        .unwrap_or(bar.volume);
    let ratio = if aggressor_volume > 0.0 {
        d / aggressor_volume
    } else {
        0.0
    };
    let recent = &bars[index.saturating_sub(20)..index];
    let absorption_available = bar.buy_volume.zip(bar.sell_volume).is_some();
    let is_absorption = absorption(bar, recent);
    let delta_side = if ratio >= 0.20 {
        Side::Bullish
    } else if ratio <= -0.20 {
        Side::Bearish
    } else {
        Side::Neutral
    };
    let poc_side = match bar.poc {
        Some(poc) if bar.close > poc => Side::Bullish,
        Some(poc) if bar.close < poc => Side::Bearish,
        _ => Side::Neutral,
    };
    let mut bull = 0;
    let mut bear = 0;
    let mut reasons = Vec::new();
    for (side, reason) in [
        (delta_side, "directional delta"),
        (
            imbalance_side(bar),
            if bar.buy_volume.zip(bar.sell_volume).is_some() {
                "1.5x aggressor-volume imbalance"
            } else {
                "1.5x bid/ask depth imbalance proxy"
            },
        ),
        (poc_side, "close versus volume-profile POC"),
        (oi_side(bar, previous), "price and open-interest buildup"),
    ] {
        if side != Side::Neutral {
            if side == Side::Bullish {
                bull += 1
            } else {
                bear += 1
            }
            reasons.push(reason);
        }
    }
    let side = if bull >= 3 && bull > bear && !is_absorption {
        Side::Bullish
    } else if bear >= 3 && bear > bull && !is_absorption {
        Side::Bearish
    } else {
        Side::Neutral
    };
    Evaluation {
        side,
        score: bull.max(bear),
        delta: d,
        delta_ratio: ratio,
        absorption: is_absorption,
        absorption_available,
        stacked_imbalance: bar.stacked_imbalance_levels.unwrap_or(0) >= 3,
        reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(
        close: f64,
        buy: Option<f64>,
        sell: Option<f64>,
        oi: Option<f64>,
        poc: Option<f64>,
    ) -> Bar {
        Bar {
            timestamp: close as i64,
            open: close - 1.0,
            high: close + 1.0,
            low: close - 2.0,
            close,
            volume: buy.unwrap_or(0.0) + sell.unwrap_or(0.0),
            buy_volume: buy,
            sell_volume: sell,
            bid_depth: None,
            ask_depth: None,
            oi,
            poc,
            stacked_imbalance_levels: Some(3),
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
            atm_strike: 24000.0,
            call_premium: 100.0,
            put_premium: 100.0,
        }
    }

    #[test]
    fn delta_uses_aggressor_volume_or_tick_rule_proxy() {
        let b = bar(102.0, Some(80.0), Some(20.0), None, None);
        assert_eq!(delta(&b, None), 60.0);
        let mut proxy = bar(102.0, None, None, None, None);
        proxy.volume = 100.0;
        assert_eq!(delta(&proxy, None), 100.0);
    }

    #[test]
    fn imbalance_rule_handles_bull_bear_and_missing_side_data() {
        assert_eq!(
            imbalance_side(&bar(102.0, Some(60.0), Some(30.0), None, None)),
            Side::Bullish
        );
        assert_eq!(
            imbalance_side(&bar(98.0, Some(30.0), Some(60.0), None, None)),
            Side::Bearish
        );
        assert_eq!(
            imbalance_side(&bar(100.0, None, None, None, None)),
            Side::Neutral
        );
        let mut depth_proxy = bar(100.0, None, None, None, None);
        depth_proxy.bid_depth = Some(90.0);
        depth_proxy.ask_depth = Some(50.0);
        assert_eq!(imbalance_side(&depth_proxy), Side::Bullish);
    }

    #[test]
    fn oi_rule_requires_price_and_interest_buildup() {
        let prior = bar(100.0, None, None, Some(100.0), None);
        let up = bar(101.0, None, None, Some(120.0), None);
        let down = bar(99.0, None, None, Some(120.0), None);
        assert_eq!(oi_side(&up, Some(&prior)), Side::Bullish);
        assert_eq!(oi_side(&down, Some(&prior)), Side::Bearish);
    }

    #[test]
    fn absorption_rule_flags_effort_without_price_progress() {
        let prior = bar(100.0, Some(50.0), Some(50.0), None, None);
        let mut current = bar(99.4, Some(90.0), Some(10.0), None, None);
        current.high = 102.0;
        current.low = 99.0;
        current.volume = 1000.0;
        assert!(absorption(&current, &[prior]));
    }

    #[test]
    fn stacked_imbalance_needs_three_adjacent_levels() {
        let mut b = bar(102.0, Some(80.0), Some(20.0), None, Some(100.0));
        b.stacked_imbalance_levels = Some(2);
        assert!(!evaluate(&[b.clone()], 0).stacked_imbalance);
        b.stacked_imbalance_levels = Some(3);
        assert!(evaluate(&[b], 0).stacked_imbalance);
    }

    #[test]
    fn signal_requires_three_confirmations_and_absorption_blocks_it() {
        let bars = vec![
            bar(100.0, Some(70.0), Some(30.0), Some(100.0), Some(99.0)),
            bar(101.0, Some(70.0), Some(30.0), Some(120.0), Some(99.0)),
        ];
        assert_eq!(evaluate(&bars, 1).side, Side::Bullish);
        let mut blocked = bars.clone();
        blocked[1].high = 103.0;
        blocked[1].low = 100.0;
        blocked[1].close = 100.2;
        blocked[1].volume = 150.0;
        assert!(evaluate(&blocked, 1).absorption);
        assert_eq!(evaluate(&blocked, 1).side, Side::Neutral);
    }

    #[test]
    fn evaluation_reports_absorption_as_unavailable_without_aggressor_volumes() {
        let mut quote_bar = bar(101.0, None, None, None, Some(99.0));
        quote_bar.volume = 1_000.0;
        let result = evaluate(&[quote_bar.clone(), quote_bar], 1);
        assert!(!result.absorption_available);
        assert!(!result.absorption);
    }
}
