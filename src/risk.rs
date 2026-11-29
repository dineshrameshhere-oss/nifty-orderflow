#[derive(Clone, Debug)]
pub struct RiskConfig {
    pub lot_size: u32,
    pub risk_fraction: f64,
    pub stop_fraction: f64,
    pub target_fraction: f64,
    pub daily_loss_limit: f64,
}

impl Default for RiskConfig {
    fn default() -> Self {
        Self {
            lot_size: 65,
            risk_fraction: 0.01,
            stop_fraction: 0.30,
            target_fraction: 0.60,
            daily_loss_limit: 5_000.0,
        }
    }
}

pub fn quantity(capital: f64, premium: f64, config: &RiskConfig) -> u32 {
    if capital <= 0.0 || premium <= 0.0 || config.lot_size == 0 || config.stop_fraction <= 0.0 {
        return 0;
    }
    let risk_per_lot = premium * config.stop_fraction * f64::from(config.lot_size);
    ((capital * config.risk_fraction / risk_per_lot).floor() as u32) * config.lot_size
}

pub fn within_daily_limit(realized_pnl: f64, config: &RiskConfig) -> bool {
    realized_pnl > -config.daily_loss_limit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_only_whole_lots_within_budget() {
        let cfg = RiskConfig::default();
        let qty = quantity(200_000.0, 100.0, &cfg);
        assert_eq!(qty % cfg.lot_size, 0);
        assert!(f64::from(qty) * 100.0 * cfg.stop_fraction <= 2_000.0);
        assert_eq!(quantity(1.0, 100.0, &cfg), 0);
    }

    #[test]
    fn stops_opening_at_daily_loss_limit() {
        let cfg = RiskConfig::default();
        assert!(within_daily_limit(-4_999.0, &cfg));
        assert!(!within_daily_limit(-5_000.0, &cfg));
    }
}
