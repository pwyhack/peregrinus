use std::collections::HashSet;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use regex::Regex;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Semaphore;

use crate::cache::{CacheLookup, DurableCache};
use crate::model::{
    InternetPlan, InternetProvider, PriceBasis, PricingObservation, PricingSourceSpec, ServiceType,
    SpeedBasis, format_mbps, provider_key, provider_names_match, service_label,
    unix_timestamp_secs,
};
use crate::pricing_catalog::catalog_summary;

const FRESH: Duration = Duration::from_mins(15);
const STALE: Duration = Duration::from_hours(1);
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PricingCollection {
    pub observations: Vec<PricingObservation>,
    pub source_count: usize,
    pub failure_count: usize,
    pub warming_count: usize,
    pub cache_hit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedPricing {
    observations: Vec<PricingObservation>,
    failed: bool,
}

#[derive(Debug, Clone)]
pub struct PricingEngine {
    client: Client,
    sources: Arc<[PricingSourceSpec]>,
    cache: DurableCache<CachedPricing>,
    permits: Arc<Semaphore>,
    pending: Arc<Mutex<HashSet<String>>>,
}

// A reservation covers both queued and running work, including cancellation at runtime shutdown.
struct Reservation {
    key: String,
    pending: Arc<Mutex<HashSet<String>>>,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.key);
    }
}

impl PricingEngine {
    #[must_use]
    pub fn new(client: Client, pricing_sources: Vec<PricingSourceSpec>) -> Self {
        Self::with_cache(
            client,
            pricing_sources,
            DurableCache::from_env("pricing", FRESH, STALE),
        )
    }

    #[cfg(test)]
    #[must_use]
    pub fn new_in_memory(client: Client, pricing_sources: Vec<PricingSourceSpec>) -> Self {
        Self::with_cache(
            client,
            pricing_sources,
            DurableCache::new_in_memory(FRESH, STALE),
        )
    }

    fn with_cache(
        client: Client,
        sources: Vec<PricingSourceSpec>,
        cache: DurableCache<CachedPricing>,
    ) -> Self {
        let mut seen = HashSet::new();
        let sources: Vec<_> = sources
            .into_iter()
            .filter(|source| seen.insert(cache_key(source)))
            .collect();
        Self {
            client,
            sources: sources.into(),
            cache,
            permits: Arc::new(Semaphore::new(4)),
            pending: Arc::default(),
        }
    }

    #[must_use]
    pub fn default_pricing_sources() -> Vec<PricingSourceSpec> {
        let mut sources: Vec<_> = catalog_summary()
            .into_iter()
            .map(|entry| PricingSourceSpec {
                provider_name: entry.display_name,
                service_type: match entry.service_types.as_slice() {
                    [only] => only.clone(),
                    _ => ServiceType::Unknown,
                },
                url: entry.checkout_url,
            })
            .collect();
        sources.push(PricingSourceSpec {
            provider_name: "Verizon".into(),
            service_type: ServiceType::FixedWireless,
            url: "https://www.verizon.com/home/internet/5g/".into(),
        });
        sources
    }

    #[must_use]
    pub fn pricing_sources_from_env() -> Vec<PricingSourceSpec> {
        let mut sources = Self::default_pricing_sources();
        if let Ok(config) = std::env::var("PEREGRINUS_PRICING_SOURCES") {
            sources.extend(config.split(';').filter_map(parse_source));
        }
        sources
    }

    #[must_use]
    pub fn collect_and_warm(&self, providers: &[InternetProvider]) -> PricingCollection {
        let mut collection = PricingCollection::default();
        for source in self.sources.iter().filter(|source| {
            providers
                .iter()
                .any(|provider| provider_names_match(&provider.name, &source.provider_name))
        }) {
            collection.source_count += 1;
            let key = cache_key(source);
            let lookup = self.cache.get(&key);
            let refresh = !matches!(lookup, CacheLookup::Fresh(_));
            if let CacheLookup::Fresh(cached) | CacheLookup::Stale(cached) = lookup {
                collection.cache_hit = true;
                if cached.failed || cached.observations.is_empty() {
                    collection.failure_count += 1;
                } else {
                    collection.observations.extend(cached.observations);
                }
            }
            if refresh {
                if self.queue_warmup(key, source) {
                    collection.warming_count += 1;
                } else {
                    tracing::warn!("Pricing warmup needs a Tokio runtime");
                    collection.failure_count += 1;
                }
            }
        }
        collection
    }

    fn queue_warmup(&self, key: String, source: &PricingSourceSpec) -> bool {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return false;
        };
        if !self
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.clone())
        {
            return true;
        }
        let reservation = Reservation {
            key,
            pending: Arc::clone(&self.pending),
        };
        let engine = self.clone();
        let source = source.clone();
        runtime.spawn(async move {
            let Ok(_permit) = engine.permits.acquire().await else {
                return;
            };
            // A previous task can finish between the caller's lookup and this reservation.
            if matches!(engine.cache.get(&reservation.key), CacheLookup::Fresh(_)) {
                return;
            }
            let mut page = fetch_page(&engine.client, &source.url).await;
            if matches!(page, Err(FetchError::Transient)) {
                tokio::time::sleep(Duration::from_millis(250)).await;
                page = fetch_page(&engine.client, &source.url).await;
            }
            if let Err(error) = tokio::task::spawn_blocking(move || {
                let observations = page.map_or_else(
                    |_| Vec::new(),
                    |body| extract_pricing_observations(&source, &body),
                );
                engine.cache.insert(
                    &reservation.key,
                    CachedPricing {
                        failed: observations.is_empty(),
                        observations,
                    },
                );
                drop(reservation);
            })
            .await
            {
                tracing::warn!(%error, "Pricing warmup could not finish");
            }
        });
        true
    }
}

fn cache_key(source: &PricingSourceSpec) -> String {
    format!(
        "scraper-v2|{}|{}|{}",
        provider_key(&source.provider_name),
        service_label(&source.service_type),
        source.url
    )
}

fn parse_source(raw: &str) -> Option<PricingSourceSpec> {
    let mut parts = raw.split('|').map(str::trim);
    let name = parts.next()?;
    let service = parts.next()?.to_ascii_lowercase().replace([' ', '-'], "_");
    let service_type = match service.as_str() {
        "fiber" => ServiceType::Fiber,
        "cable" => ServiceType::Cable,
        "fixed_wireless" => ServiceType::FixedWireless,
        "satellite" => ServiceType::Satellite,
        "dsl" => ServiceType::Dsl,
        "unknown" => ServiceType::Unknown,
        _ => return None,
    };
    let url = parts.next()?;
    let parsed = reqwest::Url::parse(url).ok()?;
    (parts.next().is_none()
        && !name.is_empty()
        && matches!(parsed.scheme(), "https" | "http")
        && parsed.has_host())
    .then(|| PricingSourceSpec {
        provider_name: name.into(),
        service_type,
        url: url.into(),
    })
}

enum FetchError {
    Transient,
    Permanent,
}

async fn fetch_page(client: &Client, url: &str) -> Result<String, FetchError> {
    let mut response = client
        .get(url)
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|error| {
            if error.is_timeout() || error.is_connect() || error.is_request() && !error.is_builder()
            {
                FetchError::Transient
            } else {
                FetchError::Permanent
            }
        })?;
    let status = response.status();
    if status.is_server_error() || matches!(status.as_u16(), 408 | 429) {
        return Err(FetchError::Transient);
    }
    if !status.is_success() {
        return Err(FetchError::Permanent);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| FetchError::Transient)? {
        if chunk.len() > MAX_BODY_BYTES - bytes.len() {
            return Err(FetchError::Permanent);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

// Compile the patterns once for all warmups.
macro_rules! pattern {
    ($name:ident, $pattern:literal) => {
        static $name: LazyLock<Regex> =
            LazyLock::new(|| Regex::new($pattern).expect(stringify!($name)));
    };
}

pattern!(SCRIPT, r"(?is)<script\b([^>]*)>(.*?)</script\s*>");
pattern!(
    JSON_LD,
    r#"(?i)(?:^|\s)type\s*=\s*(?:"application/ld\+json"|'application/ld\+json'|application/ld\+json(?:\s|$))"#
);
pattern!(
    HIDDEN,
    r"(?is)<!--.*?-->|<style\b[^>]*>.*?</style\s*>|<(?:del|s|strike)\b[^>]*>.*?</(?:del|s|strike)\s*>"
);
pattern!(
    CARD_BREAK,
    r#"(?i)</?(?:article|section|li|tr)\b[^>]*>|<div\b[^>]*\bclass\s*=\s*["'][^"']*(?:plan-card|pricing-card|offer-card)\b[^"']*["'][^>]*>"#
);
pattern!(CENTS, r"(?i)<sup\b[^>]*>\s*([0-9]{2})\s*</sup\s*>");
pattern!(TAG, r"(?s)<[a-zA-Z!/?][^>]*>");
pattern!(MONEY, r"\$\s*(\d[\d,]*(?:\s*\.\s*\d{1,2})?)");
pattern!(
    MONTH_AFTER,
    r"(?i)^\s*(?:(?:/|per\b|a\b|each\b)\s*(?:mo(?:nth)?s?)\b|monthly\b|mo\.|mo\b)"
);
pattern!(
    MONTH_BEFORE,
    r"(?i)\bmonthly(?:\s+(?:service|plan|base))?(?:\s+(?:price|rate|charge))?[\s:=-]*$"
);
pattern!(
    STARTING,
    r"(?i)\b(?:start(?:s|ing)?(?:\s+(?:at|from))?|as\s+low\s+as|plans?\s+from)\s*$"
);
pattern!(
    EXCLUDED,
    r"(?i)\b(?:gift\s*cards?|reward\s*cards?|prepaid|bill\s+credits?|amazon|rebates?|sav(?:e|ings?)\s+up\s+to|(?:smart)?phones?|tablets?|(?:smart)?watch(?:es)?|installation|activation|deposits?|connection\s+charge|per\s+line|mobile|equipment\s+(?:rental|fee)|streaming\s+perks?|trade.in)\b"
);
pattern!(
    SPEED,
    r"(?i)\b([0-9][0-9,]*(?:\.[0-9]+)?)\s*(gbps|gig(?:abit)?s?|mbps|meg(?:abit)?s?)\b"
);
pattern!(
    BRANDED_SPEED,
    r"(?i)\b(?:internet|fiber|fios|connect(?:\s+more)?|fast)\s+(\d{2,4})\b"
);
pattern!(GIG_TIER, r"(?i)\b(?:internet\s+gig|gigabit\s+internet)\b");
pattern!(
    NON_MONTHLY,
    r"(?i)(?:\b(?:annually|yearly|per\s+year|annual\s+(?:rate|price|fee)|one[- ]time|weekly|daily)|/(?:yr|year|week|day))\b"
);

#[must_use]
pub fn extract_pricing_observations(
    source: &PricingSourceSpec,
    body: &str,
) -> Vec<PricingObservation> {
    let mut observations = Vec::new();
    let observed_at = unix_timestamp_secs();
    let body = HIDDEN.replace_all(body, " ");
    let visible = SCRIPT.replace_all(&body, |captures: &regex::Captures<'_>| {
        if JSON_LD.is_match(&captures[1])
            && let Ok(tree) = serde_json::from_str(&captures[2])
        {
            structured_offers(&tree, "", source, observed_at, &mut observations);
        }
        " "
    });
    let visible = CENTS.replace_all(&visible, ".$1");
    let cards = CARD_BREAK.replace_all(&visible, "\u{1e}");
    let key = provider_key(&source.provider_name);
    for card in cards.split('\u{1e}') {
        let text = TAG
            .replace_all(card, " ")
            .replace("&nbsp;", " ")
            .replace("&#160;", " ")
            .replace("&dollar;", "$")
            .replace("&#36;", "$")
            .replace("&amp;", "&");
        text_offers(&text, &key, source, observed_at, &mut observations);
    }
    observations
}

fn json_type(node: &Value, kind: &str) -> bool {
    let matches = |value: &Value| {
        value
            .as_str()
            .is_some_and(|s| s.rsplit('/').next() == Some(kind))
    };
    match &node["@type"] {
        Value::Array(types) => types.iter().any(matches),
        value => matches(value),
    }
}

fn valid_terms(node: &Value) -> bool {
    if node["priceCurrency"]
        .as_str()
        .is_some_and(|currency| !currency.eq_ignore_ascii_case("USD"))
    {
        return false;
    }
    let quantity = &node["referenceQuantity"];
    ["unitCode", "unitText"]
        .iter()
        .flat_map(|field| [node[*field].as_str(), quantity[*field].as_str()])
        .flatten()
        .all(|unit| {
            matches!(
                unit.to_ascii_lowercase().as_str(),
                "mon" | "month" | "months" | "monthly" | "p1m"
            )
        })
        && quantity["value"]
            .as_f64()
            .is_none_or(|value| (value - 1.0).abs() < f64::EPSILON)
}

fn structured_offers(
    node: &Value,
    inherited: &str,
    source: &PricingSourceSpec,
    now: u64,
    out: &mut Vec<PricingObservation>,
) {
    if let Some(nodes) = node.as_array() {
        for child in nodes {
            structured_offers(child, inherited, source, now, out);
        }
        return;
    }
    let Some(fields) = node.as_object() else {
        return;
    };
    let product = json_type(node, "Product") || json_type(node, "Service");
    let offer = json_type(node, "Offer")
        || json_type(node, "PriceSpecification")
        || json_type(node, "UnitPriceSpecification");
    if !product && !offer && inherited.is_empty() {
        for value in fields.values() {
            structured_offers(value, "", source, now, out);
        }
        return;
    }
    let item = &node["itemOffered"];
    let context = [
        inherited,
        node["name"].as_str().unwrap_or(""),
        item["name"].as_str().unwrap_or(""),
        node["description"].as_str().unwrap_or(""),
        item["description"].as_str().unwrap_or(""),
    ]
    .join(" ");
    if !valid_terms(node)
        || EXCLUDED.is_match(&context.to_ascii_lowercase().replace("t-mobile", "tmobile"))
        || NON_MONTHLY.is_match(&context)
    {
        return;
    }
    if !node["priceSpecification"].is_null() {
        structured_offers(&node["priceSpecification"], &context, source, now, out);
    } else if let Some(price) = json_price(&node["price"]) {
        let speed = nearest_speed(&context, 0);
        let text = context.to_ascii_lowercase();
        // A marketing page can also list routers, streaming boxes or other merchandise.
        if speed.is_some()
            || ["internet", "broadband", "fiber", "monthly", "/mo"]
                .iter()
                .any(|hint| text.contains(hint))
            || node.get("unitCode").is_some()
            || node.get("unitText").is_some()
            || node.get("referenceQuantity").is_some()
            || (offer && text.trim().is_empty())
        {
            let mut result = observation(source, price, speed, now);
            if let Some(name) = node["name"]
                .as_str()
                .or_else(|| item["name"].as_str())
                .filter(|s| !s.is_empty())
            {
                result.plan_name = name.into();
            }
            push_unique(out, result);
        }
    }
    if let Some(offers) = fields.get("offers") {
        structured_offers(offers, &context, source, now, out);
    }
}

fn json_price(value: &Value) -> Option<f32> {
    let raw = match value {
        Value::String(text) => text.trim().trim_start_matches('$').to_owned(),
        Value::Number(number) => number.to_string(),
        _ => return None,
    };
    parse_price(&raw)
}

fn parse_price(raw: &str) -> Option<f32> {
    let price = raw.replace([',', ' ', '\t', '\n', '\r'], "").parse().ok()?;
    (25.0..=180.0).contains(&price).then_some(price)
}

fn text_offers(
    text: &str,
    key: &str,
    source: &PricingSourceSpec,
    now: u64,
    out: &mut Vec<PricingObservation>,
) {
    let mut prices = MONEY.captures_iter(text).peekable();
    let wireless = matches!(
        source.service_type,
        ServiceType::FixedWireless | ServiceType::Satellite
    );
    let mut previous_end = 0;
    while let Some(price_match) = prices.next() {
        let amount = price_match.get(0).expect("whole money match");
        let start = previous_end.max(text.ceil_char_boundary(amount.start().saturating_sub(160)));
        let end = prices
            .peek()
            .and_then(|next| next.get(0))
            .map_or(text.len(), |next| next.start())
            .min(text.floor_char_boundary((amount.end() + 160).min(text.len())));
        previous_end = amount.end();
        let Some(price) = parse_price(&price_match[1]) else {
            continue;
        };
        let before = &text[start..amount.start()];
        let after = &text[amount.end()..end];
        let monthly = MONTH_AFTER.find(after);
        let starting = wireless
            && STARTING.is_match(before)
            && !NON_MONTHLY.is_match(after.split('.').next().unwrap_or(after));
        if monthly.is_none() && !MONTH_BEFORE.is_match(before) && !starting {
            continue;
        }

        // Bound perk/fee detection to the price phrase so an adjacent promotion does not hide a plan.
        let prefix = before.rsplit(['.', '!', ';', '|']).next().unwrap_or("");
        let suffix = &after[monthly.map_or(0, |m| m.end())..];
        let suffix = suffix.strip_prefix('.').unwrap_or(suffix);
        let suffix = suffix
            .split(['.', '!', ';', '|', ',', '$'])
            .next()
            .unwrap_or("");
        let prefix = &prefix[prefix.ceil_char_boundary(prefix.len().saturating_sub(44))..];
        let suffix = &suffix[..suffix.floor_char_boundary(48.min(suffix.len()))];
        if excluded_price(prefix, suffix) {
            continue;
        }
        let window = &text[start..end];
        let speed =
            nearest_speed(window, amount.start() - start).or_else(|| branded_speed(key, window));
        push_unique(out, observation(source, price, speed, now));
    }
}

// Only attach exclusions on the corresponding side of a price. "T-Mobile Home Internet"
// and the next sentence's gift-card offer are both common on legitimate plan cards.
fn excluded_price(before: &str, after: &str) -> bool {
    let before = before.to_ascii_lowercase().replace("t-mobile", "tmobile");
    let before = [" and ", " plus "]
        .iter()
        .fold(before.as_str(), |clause, separator| {
            clause
                .rsplit_once(separator)
                .map_or(clause, |(_, tail)| tail)
        });
    let after = after.to_ascii_lowercase();
    let after = [
        " plus ",
        " and get ",
        " with a free ",
        " with free ",
        " get a ",
        " + ",
        " get up to ",
    ]
    .iter()
    .fold(after.as_str(), |clause, separator| {
        clause
            .split_once(separator)
            .map_or(clause, |(head, _)| head)
    });
    EXCLUDED.is_match(before) || EXCLUDED.is_match(after)
}

fn nearest_speed(text: &str, position: usize) -> Option<u32> {
    SPEED
        .captures_iter(text)
        .filter_map(|capture| {
            let hit = capture.get(0)?;
            let raw = capture[1].replace(',', "");
            let gig = capture[2].starts_with(['g', 'G']);
            let (whole, fraction) = raw.split_once('.').unwrap_or((&raw, ""));
            let mut speed = whole
                .parse::<u32>()
                .ok()?
                .checked_mul(if gig { 1000 } else { 1 })?;
            if gig && !fraction.is_empty() {
                let digits = &fraction[..fraction.len().min(3)];
                let scaled = format!("{digits:0<3}").parse::<u32>().ok()?;
                speed = speed.checked_add(scaled)?;
            }
            let suffix = text[hit.end()..].trim_start();
            if speed == 0
                || suffix
                    .get(..6)
                    .is_some_and(|word| word.eq_ignore_ascii_case("upload"))
            {
                return None;
            }
            let distance = hit
                .start()
                .saturating_sub(position)
                .max(position.saturating_sub(hit.end()));
            Some((distance, speed))
        })
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, speed)| speed)
}

fn branded_speed(key: &str, window: &str) -> Option<u32> {
    if !matches!(
        key,
        "att" | "verizon" | "googlefiber" | "spectrum" | "xfinity"
    ) {
        return None;
    }
    BRANDED_SPEED
        .captures(window)
        .and_then(|c| c[1].parse().ok())
        .or_else(|| GIG_TIER.is_match(window).then_some(1000))
}

fn observation(
    source: &PricingSourceSpec,
    price: f32,
    speed: Option<u32>,
    now: u64,
) -> PricingObservation {
    let label = service_label(&source.service_type);
    PricingObservation {
        provider_name: source.provider_name.clone(),
        service_type: source.service_type.clone(),
        plan_name: speed.map_or_else(
            || format!("{} {label} plan", source.provider_name),
            |mbps| format!("{} {}", source.provider_name, format_mbps(mbps)),
        ),
        downstream_mbps: speed,
        upstream_mbps: None,
        monthly_price_usd: price,
        promo_months: None,
        equipment_fee_usd: None,
        install_fee_usd: None,
        data_cap_gb: None,
        unlimited_data: None,
        contract_required: None,
        price_basis: PriceBasis::LivePublicScrape,
        observed_at: now,
        parser_version: "scraper-v2".into(),
        source_url: source.url.clone(),
    }
}

fn push_unique(out: &mut Vec<PricingObservation>, result: PricingObservation) {
    if !out.iter().any(|existing| {
        existing.downstream_mbps == result.downstream_mbps
            && existing.monthly_price_usd.to_bits() == result.monthly_price_usd.to_bits()
    }) {
        out.push(result);
    }
}

pub fn merge_live_pricing_observations(
    providers: &mut [InternetProvider],
    observations: &[PricingObservation],
) {
    for provider in providers {
        for observed in observations
            .iter()
            .filter(|item| provider_names_match(&provider.name, &item.provider_name))
        {
            if !provider.plans.iter().any(|plan| {
                plan.price_basis == PriceBasis::LivePublicScrape
                    && plan.downstream_mbps == observed.downstream_mbps
                    && plan.monthly_price_usd == Some(observed.monthly_price_usd)
            }) {
                provider.plans.push(live_plan(observed));
            }
            if !provider
                .badges
                .iter()
                .any(|badge| badge == "live price verified")
            {
                provider.badges.push("live price verified".into());
            }
            provider.badges.sort_unstable();
            provider.badges.dedup();
        }
    }
}

fn live_plan(item: &PricingObservation) -> InternetPlan {
    InternetPlan {
        name: item.plan_name.clone(), downstream_mbps: item.downstream_mbps, upstream_mbps: item.upstream_mbps,
        speed_basis: if item.downstream_mbps.is_some() { SpeedBasis::PublicPlan } else { SpeedBasis::Unknown },
        monthly_price_usd: Some(item.monthly_price_usd), price_basis: PriceBasis::LivePublicScrape,
        promo_months: item.promo_months, equipment_fee_usd: item.equipment_fee_usd, install_fee_usd: item.install_fee_usd,
        data_cap_gb: item.data_cap_gb, unlimited_data: item.unlimited_data, contract_required: item.contract_required,
        observed_at: Some(item.observed_at), parser_version: Some(item.parser_version.clone()), source_url: Some(item.source_url.clone()),
        notes: vec!["Observed on the provider's public pricing page. Confirm the rate at checkout for this address.".into()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pricing_catalog::sample_provider;
    use axum::{Router, http::StatusCode, routing::get};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn source(name: &str, service_type: ServiceType) -> PricingSourceSpec {
        PricingSourceSpec {
            provider_name: name.into(),
            service_type,
            url: "https://example.test/internet".into(),
        }
    }

    #[test]
    fn json_ld_offers_inherit_speed_and_exclude_non_monthly_products() {
        let source = source("AT&T", ServiceType::Fiber);
        let html = r#"<script nonce='abc' type='application/ld+json'>
        {"@graph":[{"@type":"Product","name":"Fiber 1.5 Gbps","offers":{"@type":"Offer",
          "priceSpecification":{"@type":"UnitPriceSpecification","price":"75.95","priceCurrency":"USD","unitCode":"MON"}}},
          {"@type":"Offer","price":99,"itemOffered":{"name":"Fiber 2 Gig"}},
          {"@type":"Product","name":"Gift card","offers":{"@type":"Offer","price":50}},
          {"@type":"PriceSpecification","price":100,"unitCode":"ANN"},
          {"@type":"Offer","price":40,"priceCurrency":"EUR"}]}</script>
          <article>1.5 Gbps $75.95/mo</article>"#;
        let offers = extract_pricing_observations(&source, html);
        assert_eq!(offers.len(), 2);
        assert_eq!(offers[0].downstream_mbps, Some(1500));
        assert_eq!(offers[0].monthly_price_usd.to_bits(), 75.95_f32.to_bits());
        assert_eq!(offers[1].downstream_mbps, Some(2000));
        for offer in offers {
            assert_eq!(offer.price_basis, PriceBasis::LivePublicScrape);
            assert_eq!(offer.parser_version, "scraper-v2");
            assert_eq!(offer.source_url, source.url);
            assert!(offer.observed_at > 0);
        }
    }

    #[test]
    fn branded_fiber_and_cable_cards_keep_prices_with_their_tiers() {
        for (name, tech, label, speed) in [
            ("AT&T", ServiceType::Fiber, "Internet 300", 300),
            ("Spectrum", ServiceType::Cable, "Internet Gig", 1000),
            ("Verizon", ServiceType::Fiber, "Fios 500", 500),
        ] {
            let html = format!(
                r#"<script>var price = "$99/mo"</script><style>p::before {{content:"$88/mo"}}</style>
                <article><h2>{label}</h2><del>$90/mo</del><p><b>$</b>49.95&nbsp;/mo</p></article>
                <article><h2>2 Gbps</h2><span>$80 per month</span></article>"#
            );
            let observed = extract_pricing_observations(&source(name, tech), &html);
            assert_eq!(observed.len(), 2);
            assert_eq!(observed[0].downstream_mbps, Some(speed));
            assert_eq!(observed[1].downstream_mbps, Some(2000));
        }
    }

    #[test]
    fn marketing_incentives_and_fees_are_not_plan_prices() {
        let source = source("Cable ISP", ServiceType::Cable);
        let body = "Get a $200 gift card. Add a $15/mo phone line. Pay a $99 installation fee. Activation: $60/month. Add $45/mo. per line. \
            Receive a $300 reward card. Internet $55/mo 500 Mbps. Add a $35/mo tablet. \
            Save up to $60/mo. Get a $50/mo bill credit. Activation $25/mo. Deposit $30/mo.";
        let prices = extract_pricing_observations(&source, body);
        assert_eq!(prices.len(), 1);
        assert_eq!(prices[0].downstream_mbps, Some(500));
        assert_eq!(prices[0].monthly_price_usd.to_bits(), 55_f32.to_bits());
    }

    #[test]
    fn wireless_starting_rate_can_omit_speed_or_billing_suffix() {
        let body = "<section>T-Mobile Home Internet plans starting at $35. Get a $100 gift card and $80 in streaming perks.</section>";
        for tech in [ServiceType::FixedWireless, ServiceType::Satellite] {
            let prices = extract_pricing_observations(&source("Local ISP", tech), body);
            assert_eq!(prices.len(), 1);
            assert_eq!(prices[0].downstream_mbps, None);
            assert_eq!(prices[0].monthly_price_usd.to_bits(), 35_f32.to_bits());
        }
    }

    #[test]
    fn merge_preserves_availability_catalog_and_live_provenance() {
        let observed = extract_pricing_observations(
            &source("Spectrum", ServiceType::Cable),
            "500 Mbps $40/mo",
        );
        let mut both = observed.clone();
        both.extend(extract_pricing_observations(
            &source("Absent ISP", ServiceType::Fiber),
            "2 Gig $90/mo",
        ));
        let mut providers = [sample_provider(
            "Charter Communications",
            ServiceType::Cable,
        )];
        crate::pricing_catalog::enrich_providers_with_catalog(&mut providers);
        let old = providers[0].clone();
        merge_live_pricing_observations(&mut providers, &both);
        merge_live_pricing_observations(&mut providers, &both);
        let result = &providers[0];
        assert_eq!(result.plans.len(), old.plans.len() + 1);
        assert_eq!(result.availability, old.availability);
        assert_eq!(
            result.badges,
            ["live price verified", "public plan catalog"]
        );
        let plan = result.plans.last().unwrap();
        assert_eq!(plan.observed_at, Some(observed[0].observed_at));
        assert_eq!(plan.parser_version.as_deref(), Some("scraper-v2"));
        assert_eq!(plan.source_url.as_ref(), Some(&observed[0].source_url));
        assert_eq!(plan.speed_basis, SpeedBasis::PublicPlan);
        assert_eq!(plan.price_basis, PriceBasis::LivePublicScrape);
    }

    async fn serve(router: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        format!("http://{address}")
    }

    async fn wait_for(mut ready: impl FnMut() -> bool) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while !ready() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn simultaneous_searches_share_four_active_warmups_and_cache_results() {
        let calls = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(Semaphore::new(0));
        let router = Router::new().route(
            "/{id}",
            get({
                let calls = calls.clone();
                let gate = gate.clone();
                move || {
                    let calls = calls.clone();
                    let gate = gate.clone();
                    async move {
                        calls.fetch_add(1, Ordering::SeqCst);
                        gate.acquire().await.unwrap().forget();
                        "500 Mbps at $55/mo"
                    }
                }
            }),
        );
        let base = serve(router).await;
        let sources = (0..6)
            .map(|id| PricingSourceSpec {
                url: format!("{base}/{id}"),
                ..source("Spectrum", ServiceType::Cable)
            })
            .collect();
        let engine = PricingEngine::new_in_memory(Client::new(), sources);
        let providers = [sample_provider("Charter", ServiceType::Cable)];
        let initial = engine.collect_and_warm(&providers);
        assert_eq!((initial.source_count, initial.warming_count), (6, 6));
        assert!(!initial.cache_hit);
        assert_eq!(engine.collect_and_warm(&providers), initial);
        wait_for(|| calls.load(Ordering::SeqCst) == 4).await;
        assert_eq!(engine.permits.available_permits(), 0);
        gate.add_permits(6);
        wait_for(|| engine.collect_and_warm(&providers).warming_count == 0).await;
        let result = engine.collect_and_warm(&providers);
        assert_eq!(result.observations.len(), 6);
        assert_eq!(result.failure_count, 0);
        assert!(result.cache_hit);
        assert_eq!(calls.load(Ordering::SeqCst), 6);
    }

    #[tokio::test]
    async fn stale_observation_is_served_while_refresh_waits() {
        let gate = Arc::new(Semaphore::new(0));
        let router = Router::new().route(
            "/",
            get({
                let gate = gate.clone();
                move || {
                    let gate = gate.clone();
                    async move {
                        gate.acquire().await.unwrap().forget();
                        "1 Gig for $75/mo"
                    }
                }
            }),
        );
        let spec = PricingSourceSpec {
            url: serve(router).await,
            ..source("Spectrum", ServiceType::Cable)
        };
        let old = extract_pricing_observations(&spec, "500 Mbps for $55/mo");
        let cache = DurableCache::new_in_memory(Duration::ZERO, STALE);
        cache.insert(
            &cache_key(&spec),
            CachedPricing {
                observations: old.clone(),
                failed: false,
            },
        );
        wait_for(|| matches!(cache.get(&cache_key(&spec)), CacheLookup::Stale(_))).await;
        let engine = PricingEngine::with_cache(Client::new(), vec![spec], cache);
        let providers = [sample_provider("Charter", ServiceType::Cable)];
        let stale = engine.collect_and_warm(&providers);
        assert_eq!(stale.observations, old);
        assert!(stale.cache_hit);
        assert_eq!(stale.warming_count, 1);
        gate.add_permits(1);
        wait_for(|| {
            engine.collect_and_warm(&providers).observations[0].downstream_mbps == Some(1000)
        })
        .await;
    }

    #[test]
    fn configured_sources_accept_http_fixtures_and_reject_incomplete_entries() {
        let spec = parse_source(" Example ISP | fixed_wireless | http://localhost/test ").unwrap();
        assert_eq!(spec.provider_name, "Example ISP");
        assert_eq!(spec.service_type, ServiceType::FixedWireless);
        assert!(parse_source("ISP|fiber").is_none());
        assert!(parse_source("ISP|fiber|invalid url").is_none());
        assert!(parse_source("ISP|fiber|http://localhost/|extra").is_none());
        assert!(
            PricingEngine::default_pricing_sources()
                .iter()
                .any(|s| s.service_type == ServiceType::Satellite)
        );
    }

    #[tokio::test]
    async fn transient_errors_retry_and_fresh_failures_are_cached() {
        let transient = Arc::new(AtomicUsize::new(0));
        let permanent = Arc::new(AtomicUsize::new(0));
        let router = Router::new()
            .route(
                "/transient",
                get({
                    let calls = transient.clone();
                    move || {
                        let attempt = calls.fetch_add(1, Ordering::SeqCst);
                        async move {
                            if attempt == 0 {
                                (StatusCode::SERVICE_UNAVAILABLE, "")
                            } else {
                                (StatusCode::OK, "1 Gbps $75/mo")
                            }
                        }
                    }
                }),
            )
            .route(
                "/permanent",
                get({
                    let calls = permanent.clone();
                    move || {
                        calls.fetch_add(1, Ordering::SeqCst);
                        async { StatusCode::NOT_FOUND }
                    }
                }),
            );
        let base = serve(router).await;
        let sources = ["transient", "permanent"].map(|path| PricingSourceSpec {
            url: format!("{base}/{path}"),
            ..source("Spectrum", ServiceType::Cable)
        });
        let engine = PricingEngine::new_in_memory(Client::new(), sources.into());
        let providers = [sample_provider("Charter", ServiceType::Cable)];
        assert_eq!(engine.collect_and_warm(&providers).warming_count, 2);
        wait_for(|| engine.collect_and_warm(&providers).warming_count == 0).await;
        let result = engine.collect_and_warm(&providers);
        assert_eq!(result.observations.len(), 1);
        assert_eq!(result.failure_count, 1);
        assert_eq!(transient.load(Ordering::SeqCst), 2);
        assert_eq!(permanent.load(Ordering::SeqCst), 1);
    }
}
