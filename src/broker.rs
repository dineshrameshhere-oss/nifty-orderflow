use anyhow::{bail, Context, Result};
use reqwest::blocking::Client;
use serde_json::Value;
use std::{env, thread, time::Duration};

pub trait Broker {
    fn historical_candles(
        &self,
        interval: &str,
        scrip_codes: &str,
        start_ms: i64,
        end_ms: i64,
    ) -> Result<Value>;
    fn option_chain(&self, expiry: &str, strikes_each_side: u32) -> Result<Value>;
    fn submit_order(&self, _order: &Value) -> Result<String>;
}

pub struct IndmoneyClient {
    http: Client,
    base_url: String,
    token: String,
}

impl IndmoneyClient {
    pub fn from_env() -> Result<Self> {
        let token = env::var("INDSTOCKS_ACCESS_TOKEN").context(
            "INDSTOCKS_ACCESS_TOKEN is missing; configure it in .env or the environment",
        )?;
        if token.trim().is_empty() {
            bail!("INDSTOCKS_ACCESS_TOKEN is empty")
        }
        let base_url =
            env::var("INDSTOCKS_BASE_URL").unwrap_or_else(|_| "https://api.indstocks.com".into());
        Self::new(base_url, token)
    }

    pub fn new(base_url: String, token: String) -> Result<Self> {
        if token.trim().is_empty() {
            bail!("INDSTOCKS_ACCESS_TOKEN is empty")
        }
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(15))
            .build()
            .context("create HTTP client")?;
        Ok(Self {
            http,
            base_url: base_url.trim_end_matches('/').into(),
            token,
        })
    }

    fn get(&self, path: &str, params: &[(&str, String)]) -> Result<Value> {
        let response = self
            .http
            .get(format!("{}{path}", self.base_url))
            .header("Authorization", &self.token)
            .query(params)
            .send()
            .with_context(|| format!("send INDstocks request to {path}"))?;
        let status = response.status();
        let body = response
            .error_for_status()
            .with_context(|| format!("INDstocks {path} returned HTTP {status}"))?
            .json::<Value>()
            .with_context(|| format!("decode INDstocks response from {path}"))?;
        if body.get("success").and_then(Value::as_bool) == Some(false)
            || body.get("status").and_then(Value::as_str) == Some("error")
        {
            bail!("INDstocks {path} returned an API error")
        }
        Ok(body)
    }

    pub fn funds(&self) -> Result<Value> {
        self.get("/funds", &[])
    }

    pub fn nifty_future_contracts(&self) -> Result<Value> {
        const PAGE_SIZE: u32 = 100;
        let mut instruments = Vec::new();
        let mut page = 1_u32;
        loop {
            let response = self.get(
                "/market/instruments/search",
                &[
                    ("underlying", "NIFTY".into()),
                    ("segment", "DERIVATIVE".into()),
                    ("instrument_type", "FUTIDX".into()),
                    ("page", page.to_string()),
                    ("page_size", PAGE_SIZE.to_string()),
                ],
            )?;
            let data = response
                .get("data")
                .context("INDstocks futures search response has no data object")?;
            let rows = data
                .get("instruments")
                .and_then(Value::as_array)
                .context("INDstocks futures search response has no instruments array")?;
            let count = data
                .get("count")
                .and_then(Value::as_u64)
                .context("INDstocks futures search response has no valid count")?;
            instruments.extend(rows.iter().cloned());
            if instruments.len() as u64 >= count || rows.is_empty() {
                break;
            }
            if page >= 100 {
                bail!("INDstocks futures search exceeded the 100-page safety limit")
            }
            page += 1;
            thread::sleep(Duration::from_millis(250));
        }
        Ok(serde_json::json!({"data":{"instruments":instruments}}))
    }

    pub fn nifty_option_expiries(&self) -> Result<Value> {
        self.get(
            "/market/instruments/expiries",
            &[
                ("underlying", "NIFTY".into()),
                ("segment", "DERIVATIVE".into()),
            ],
        )
    }

    pub fn nifty_option_contract(
        &self,
        expiry: &str,
        strike: f64,
        option_type: &str,
    ) -> Result<Value> {
        if !strike.is_finite()
            || strike <= 0.0
            || !matches!(option_type, "CE" | "PE")
            || chrono::NaiveDate::parse_from_str(expiry, "%Y-%m-%d").is_err()
        {
            bail!("invalid NIFTY option contract search parameters")
        }
        let strike = strike.to_string();
        self.get(
            "/market/instruments/search",
            &[
                ("underlying", "NIFTY".into()),
                ("segment", "DERIVATIVE".into()),
                ("instrument_type", "OPTIDX".into()),
                ("expiry", expiry.into()),
                ("strike_from", strike.clone()),
                ("strike_to", strike),
                ("option_type", option_type.into()),
                ("page", "1".into()),
                ("page_size", "100".into()),
            ],
        )
    }

    pub fn full_quotes(&self, scrip_codes: &str) -> Result<Value> {
        self.get(
            "/market/quotes/full",
            &[("scrip-codes", scrip_codes.to_string())],
        )
    }

    pub fn market_depth(&self, scrip_codes: &str) -> Result<Value> {
        self.get(
            "/market/quotes/mkt",
            &[("scrip-codes", scrip_codes.to_string())],
        )
    }

    pub fn expired_candles(
        &self,
        interval: &str,
        trading_symbols: &str,
        start_ms: i64,
        end_ms: i64,
    ) -> Result<Value> {
        self.get(
            &format!("/market/historical/expired/{interval}"),
            &[
                ("trading-symbols", trading_symbols.to_string()),
                ("start_time", start_ms.to_string()),
                ("end_time", end_ms.to_string()),
                ("segment", "NFO".into()),
            ],
        )
    }

    pub fn option_order_charges(
        &self,
        security_id: &str,
        quantity: u32,
        price: f64,
        transaction_type: &str,
    ) -> Result<f64> {
        let response = self
            .http
            .get(format!("{}/margin", self.base_url))
            .header("Authorization", &self.token)
            .json(&serde_json::json!({
                "segment": "DERIVATIVE",
                "exchange": "NSE",
                "securityID": security_id,
                "txnType": transaction_type,
                "quantity": quantity.to_string(),
                "price": price.to_string(),
                "product": "MARGIN"
            }))
            .send()
            .context("send INDstocks paper charge estimate request")?;
        let status = response.status();
        let value = response
            .error_for_status()
            .with_context(|| format!("INDstocks /margin returned HTTP {status}"))?
            .json::<Value>()
            .context("decode INDstocks charge estimate")?;
        value
            .pointer("/data/charges/total_charges")
            .and_then(Value::as_f64)
            .filter(|amount| amount.is_finite() && *amount >= 0.0)
            .context("INDstocks charge response has no valid total_charges")
    }
}

impl Broker for IndmoneyClient {
    fn historical_candles(
        &self,
        interval: &str,
        scrip_codes: &str,
        start_ms: i64,
        end_ms: i64,
    ) -> Result<Value> {
        self.get(
            &format!("/market/historical/{interval}"),
            &[
                ("scrip-codes", scrip_codes.to_string()),
                ("start_time", start_ms.to_string()),
                ("end_time", end_ms.to_string()),
            ],
        )
    }

    fn option_chain(&self, expiry: &str, strikes_each_side: u32) -> Result<Value> {
        self.get(
            "/market/option-chain",
            &[
                ("exchange", "NSE".into()),
                ("segment", "INDEX".into()),
                ("underlying-scrip", "40000001".into()),
                ("expiry", expiry.into()),
                ("strike_count", strikes_each_side.to_string()),
            ],
        )
    }

    fn submit_order(&self, _order: &Value) -> Result<String> {
        bail!("live order placement is disabled in this build")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_missing_token_without_printing_or_fallback() {
        assert!(IndmoneyClient::new("https://api.indstocks.com".into(), String::new()).is_err());
        assert!(IndmoneyClient::new("http://127.0.0.1:1".into(), "token".into()).is_ok());
    }

    #[test]
    fn network_failure_returns_context_without_secret() {
        let token = "do-not-print-this-token";
        let client = IndmoneyClient::new("http://127.0.0.1:1".into(), token.into()).unwrap();
        let error = client
            .historical_candles("1minute", "NFO_1", 1, 2)
            .unwrap_err()
            .to_string();
        assert!(error.contains("send INDstocks request"));
        assert!(!error.contains(token));
    }

    #[test]
    fn live_order_submission_is_disabled() {
        let client =
            IndmoneyClient::new("https://api.indstocks.com".into(), "token".into()).unwrap();
        assert!(client
            .submit_order(&Value::Null)
            .unwrap_err()
            .to_string()
            .contains("disabled"));
    }
}
