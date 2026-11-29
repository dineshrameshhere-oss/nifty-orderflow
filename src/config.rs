use anyhow::{Context, Result};
use std::env;

#[derive(Clone, Debug)]
pub struct Config {
    pub starting_capital: f64,
    pub spread_bps: f64,
    pub slippage_bps: f64,
    pub fee_bps: f64,
    pub max_option_spread_bps: f64,
    pub min_option_premium: f64,
    pub max_option_premium: f64,
    pub risk: crate::risk::RiskConfig,
    pub market_open_ist: String,
    pub market_close_ist: String,
    pub expiry_close_ist: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            starting_capital: 200_000.0,
            spread_bps: 20.0,
            slippage_bps: 5.0,
            fee_bps: 5.0,
            max_option_spread_bps: 500.0,
            min_option_premium: 80.0,
            max_option_premium: 100.0,
            risk: crate::risk::RiskConfig::default(),
            market_open_ist: "09:15".into(),
            market_close_ist: "15:45".into(),
            expiry_close_ist: "15:30".into(),
        }
    }
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let mut cfg = Self::default();
        cfg.starting_capital = env_number("STARTING_CAPITAL", cfg.starting_capital)?;
        cfg.spread_bps = env_number("SPREAD_BPS", cfg.spread_bps)?;
        cfg.slippage_bps = env_number("SLIPPAGE_BPS", cfg.slippage_bps)?;
        cfg.fee_bps = env_number("FEE_BPS", cfg.fee_bps)?;
        cfg.max_option_spread_bps = env_number("MAX_OPTION_SPREAD_BPS", cfg.max_option_spread_bps)?;
        cfg.min_option_premium = env_number("MIN_OPTION_PREMIUM", cfg.min_option_premium)?;
        cfg.max_option_premium = env_number("MAX_OPTION_PREMIUM", cfg.max_option_premium)?;
        cfg.risk.daily_loss_limit = env_number("DAILY_LOSS_LIMIT", cfg.risk.daily_loss_limit)?;
        cfg.market_open_ist = env::var("MARKET_OPEN_IST").unwrap_or(cfg.market_open_ist);
        cfg.market_close_ist = env::var("MARKET_CLOSE_IST").unwrap_or(cfg.market_close_ist);
        cfg.expiry_close_ist = env::var("EXPIRY_CLOSE_IST").unwrap_or(cfg.expiry_close_ist);
        if !cfg.min_option_premium.is_finite()
            || !cfg.max_option_premium.is_finite()
            || !cfg.max_option_spread_bps.is_finite()
            || cfg.min_option_premium <= 0.0
            || cfg.max_option_premium < cfg.min_option_premium
            || cfg.max_option_spread_bps < 0.0
        {
            anyhow::bail!("option premium bounds and spread limit must be finite and valid")
        }
        Ok(cfg)
    }

    pub fn is_open_at(&self, timestamp: i64, expiry_day: bool) -> bool {
        let Some(utc) = chrono::DateTime::<chrono::Utc>::from_timestamp(timestamp, 0) else {
            return false;
        };
        let Some(ist_offset) = chrono::FixedOffset::east_opt(19_800) else {
            return false;
        };
        let parse = |value: &str| chrono::NaiveTime::parse_from_str(value, "%H:%M").ok();
        let (Some(open), Some(close)) = (
            parse(&self.market_open_ist),
            parse(if expiry_day {
                &self.expiry_close_ist
            } else {
                &self.market_close_ist
            }),
        ) else {
            return false;
        };
        let time = utc.with_timezone(&ist_offset).time();
        time >= open && time < close
    }
}

fn env_number<T: std::str::FromStr>(key: &str, default: T) -> Result<T>
where
    T::Err: std::fmt::Display,
{
    match env::var(key) {
        Ok(value) => value
            .parse()
            .map_err(|e| anyhow::anyhow!("invalid {key}: {e}"))
            .context("load config"),
        Err(_) => Ok(default),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_work_without_environment_configuration() {
        let cfg = Config::default();
        assert_eq!(cfg.risk.lot_size, 65);
        assert_eq!(cfg.market_close_ist, "15:45");
        let before_open = chrono::DateTime::parse_from_rfc3339("2026-11-30T09:14:00+05:30")
            .unwrap()
            .timestamp();
        let regular = chrono::DateTime::parse_from_rfc3339("2026-11-30T15:35:00+05:30")
            .unwrap()
            .timestamp();
        assert!(!cfg.is_open_at(before_open, false));
        assert!(cfg.is_open_at(regular, false));
        assert!(!cfg.is_open_at(regular, true));
    }
}
