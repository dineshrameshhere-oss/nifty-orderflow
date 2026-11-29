use crate::{
    data::Bar,
    orderflow::{Evaluation, Side},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionType {
    Call,
    Put,
}

#[derive(Clone, Debug)]
pub struct OptionSignal {
    pub option_type: OptionType,
    pub strike: f64,
    pub mark: f64,
    pub score: u8,
    pub is_itm: bool,
}

pub fn map_signal(bar: &Bar, evaluation: &Evaluation, max_spread_bps: f64) -> Option<OptionSignal> {
    let (option_type, mark, atm_spread, itm) = match evaluation.side {
        Side::Bullish => (
            OptionType::Call,
            bar.call_premium,
            bar.atm_call_spread_bps,
            bar.itm_call_strike
                .zip(bar.itm_call_premium)
                .zip(bar.itm_call_spread_bps)
                .zip(bar.itm_call_delta),
        ),
        Side::Bearish => (
            OptionType::Put,
            bar.put_premium,
            bar.atm_put_spread_bps,
            bar.itm_put_strike
                .zip(bar.itm_put_premium)
                .zip(bar.itm_put_spread_bps)
                .zip(bar.itm_put_delta),
        ),
        Side::Neutral => return None,
    };
    let use_itm = atm_spread.is_some_and(|spread| spread > max_spread_bps);
    let (strike, mark) = if use_itm {
        let (((strike, premium), spread), delta) = itm?;
        if premium <= 0.0 || spread > max_spread_bps || !(0.40..=0.75).contains(&delta.abs()) {
            return None;
        }
        (strike, premium)
    } else {
        (bar.atm_strike, mark)
    };
    Some(OptionSignal {
        option_type,
        strike,
        mark,
        score: evaluation.score,
        is_itm: use_itm,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar() -> Bar {
        Bar {
            timestamp: 1,
            open: 100.0,
            high: 101.0,
            low: 99.0,
            close: 100.0,
            volume: 1.0,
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
            atm_strike: 24000.0,
            call_premium: 120.0,
            put_premium: 115.0,
        }
    }

    #[test]
    fn maps_direction_to_atm_call_or_put_and_ignores_neutral() {
        let eval = |side| Evaluation {
            side,
            score: 3,
            delta: 1.0,
            delta_ratio: 0.3,
            absorption: false,
            absorption_available: true,
            stacked_imbalance: false,
            reasons: vec![],
        };
        let call = map_signal(&bar(), &eval(Side::Bullish), 500.0).unwrap();
        assert_eq!(call.option_type, OptionType::Call);
        assert_eq!(call.mark, 120.0);
        assert_eq!(call.strike, 24000.0);
        let put = map_signal(&bar(), &eval(Side::Bearish), 500.0).unwrap();
        assert_eq!(put.option_type, OptionType::Put);
        assert!(map_signal(&bar(), &eval(Side::Neutral), 500.0).is_none());
    }

    #[test]
    fn selects_liquid_itm_only_when_atm_spread_is_wide_and_greeks_are_valid() {
        let mut b = bar();
        b.atm_call_spread_bps = Some(600.0);
        b.itm_call_strike = Some(23950.0);
        b.itm_call_premium = Some(150.0);
        b.itm_call_spread_bps = Some(300.0);
        b.itm_call_delta = Some(0.62);
        let eval = Evaluation {
            side: Side::Bullish,
            score: 3,
            delta: 1.0,
            delta_ratio: 0.3,
            absorption: false,
            absorption_available: true,
            stacked_imbalance: false,
            reasons: vec![],
        };
        let selected = map_signal(&b, &eval, 500.0).unwrap();
        assert!(selected.is_itm);
        assert_eq!(selected.strike, 23950.0);
        assert_eq!(selected.mark, 150.0);
        b.itm_call_delta = Some(0.9);
        assert!(map_signal(&b, &eval, 500.0).is_none());
    }
}
