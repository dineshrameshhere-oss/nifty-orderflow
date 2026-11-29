use anyhow::{bail, Result};
use clap::{Parser, ValueEnum};
use std::{env, path::PathBuf};

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum Mode {
    Backtest,
    Paper,
    Replay,
    Live,
}

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
pub enum Source {
    Csv,
    Indstocks,
}

#[derive(Debug, Parser)]
#[command(
    version,
    about = "NIFTY 50 order-flow research and options paper trader"
)]
pub struct Args {
    #[arg(long, value_enum, default_value_t = Mode::Backtest)]
    pub mode: Mode,
    #[arg(long, default_value = "data/sample.csv")]
    pub data: PathBuf,
    #[arg(long, value_enum, default_value_t = Source::Csv)]
    pub source: Source,
    #[arg(long)]
    pub futures_instrument: Option<String>,
    #[arg(long)]
    pub call_instrument: Option<String>,
    #[arg(long)]
    pub put_instrument: Option<String>,
    #[arg(long)]
    pub strike: Option<f64>,
    #[arg(long)]
    pub start_ms: Option<i64>,
    #[arg(long)]
    pub end_ms: Option<i64>,
    #[arg(long, default_value = "1minute")]
    pub interval: String,
    #[arg(
        long,
        help = "Use trading symbols for expired contracts instead of active scrip codes"
    )]
    pub expired_contracts: bool,
    #[arg(long, default_value = "paper-trades.jsonl")]
    pub ledger: PathBuf,
    #[arg(long, help = "Required confirmation for the disabled live mode")]
    pub confirm_live: bool,
}

impl Args {
    pub fn validate(&self) -> Result<()> {
        if matches!(self.mode, Mode::Live) {
            if !self.confirm_live {
                bail!("live mode requires --confirm-live")
            }
            if env::var("ENABLE_LIVE_TRADING").as_deref() != Ok("true") {
                bail!("live mode is disabled; set ENABLE_LIVE_TRADING=true only after reviewing the source")
            }
            bail!("live execution is not implemented: no real-time futures order-flow feed or live order router is enabled")
        }
        if matches!(self.source, Source::Indstocks) && !matches!(self.mode, Mode::Backtest) {
            bail!("--source indstocks is only valid with --mode backtest")
        }
        if matches!(self.mode, Mode::Backtest)
            && matches!(self.source, Source::Indstocks)
            && (self.futures_instrument.as_deref().is_none_or(str::is_empty)
                || self.call_instrument.as_deref().is_none_or(str::is_empty)
                || self.put_instrument.as_deref().is_none_or(str::is_empty)
                || self
                    .strike
                    .is_none_or(|value| !value.is_finite() || value <= 0.0)
                || self.start_ms.is_none()
                || self.end_ms.is_none())
        {
            bail!("INDstocks backtest requires --futures-instrument, --call-instrument, --put-instrument, --strike, --start-ms and --end-ms")
        }
        Ok(())
    }
}
