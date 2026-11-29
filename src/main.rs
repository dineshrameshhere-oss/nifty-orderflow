use anyhow::Result;
use clap::Parser;
use nifty_orderflow::{backtest, broker::IndmoneyClient, config::Config, data, paper};

mod cli;

fn main() -> Result<()> {
    dotenvy::dotenv().ok();
    let args = cli::Args::parse();
    args.validate()?;
    let config = Config::from_env()?;
    match args.mode {
        cli::Mode::Backtest => {
            let bars = match args.source {
                cli::Source::Csv => data::load_csv(&args.data)?,
                cli::Source::Indstocks => {
                    let client = IndmoneyClient::from_env()?;
                    data::fetch_indstocks_bars(
                        &client,
                        &data::HistoricalRequest {
                            interval: &args.interval,
                            futures_instrument: args.futures_instrument.as_deref().unwrap(),
                            call_instrument: args.call_instrument.as_deref().unwrap(),
                            put_instrument: args.put_instrument.as_deref().unwrap(),
                            strike: args.strike.unwrap(),
                            start_ms: args.start_ms.unwrap(),
                            end_ms: args.end_ms.unwrap(),
                            expired_contracts: args.expired_contracts,
                        },
                    )?
                }
            };
            let result = backtest::run(&bars, &config);
            let folds = backtest::walk_forward(&bars, &config);
            println!(
                "Mode: backtest from {} ({} aligned input bars)",
                match args.source {
                    cli::Source::Csv => args.data.display().to_string(),
                    cli::Source::Indstocks => "INDstocks historical API".into(),
                },
                bars.len(),
            );
            print_metrics("full", &result.metrics);
            print_metrics("train", &folds.train);
            print_metrics("validation", &folds.validation);
            print_metrics("out_of_sample", &folds.out_of_sample);
        }
        cli::Mode::Paper => {
            let client = IndmoneyClient::from_env()?;
            paper::run_live(&client, &config, &args.ledger)?;
        }
        cli::Mode::Replay => {
            let bars = data::load_csv(&args.data)?;
            let result = paper::replay(&bars, &config);
            println!(
                "Mode: CSV paper replay ({} input bars; no broker orders sent)",
                bars.len()
            );
            print_metrics("replay", &result.metrics);
        }
        cli::Mode::Live => unreachable!("Args::validate rejects live mode"),
    }
    Ok(())
}

fn print_metrics(label: &str, m: &backtest::Metrics) {
    let profit_factor = if m.profit_factor.is_infinite() {
        "inf".into()
    } else {
        format!("{:.3}", m.profit_factor)
    };
    println!("{label}: trades={} win_rate={:.1}% precision={:.1}% profit_factor={} max_drawdown={:.2} expectancy={:.2} trade_sharpe={:.3} net_pnl={:.2}",
        m.trades, m.win_rate * 100.0, m.precision * 100.0, profit_factor,
        m.max_drawdown, m.expectancy, m.trade_sharpe, m.net_pnl);
}
