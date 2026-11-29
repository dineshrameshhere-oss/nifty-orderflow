use nifty_orderflow::{
    backtest,
    config::Config,
    data::load_csv,
    orderflow::{evaluate, Side},
};

#[test]
fn bundled_sample_runs_as_chronological_oos_backtest() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/data/sample.csv");
    let bars = load_csv(path).expect("bundled sample is valid");
    let result = backtest::run(&bars, &Config::default());
    assert!(!result.trades.is_empty());
    assert!(result
        .trades
        .iter()
        .all(|trade| trade.entry_timestamp < trade.exit_timestamp));
    assert!(result.metrics.net_pnl.is_finite());
    let folds = backtest::walk_forward(&bars, &Config::default());
    assert_eq!(
        folds.train.trades + folds.validation.trades + folds.out_of_sample.trades,
        result.trades.len()
    );
}

#[test]
fn sample_has_both_bullish_and_bearish_orderflow_signals() {
    let bars = load_csv(concat!(env!("CARGO_MANIFEST_DIR"), "/data/sample.csv")).unwrap();
    let sides: Vec<_> = (0..bars.len()).map(|i| evaluate(&bars, i).side).collect();
    assert!(sides.contains(&Side::Bullish));
    assert!(sides.contains(&Side::Bearish));
}
