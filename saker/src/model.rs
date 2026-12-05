use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct AddressQuery {
    pub address: String,
}

impl AddressQuery {
    #[must_use]
    pub fn normalized(&self) -> String {
        self.address
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct AddressSuggestion {
    pub address: String,
    pub latitude: f64,
    pub longitude: f64,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct GeocodedLocation {
    pub latitude: f64,
    pub longitude: f64,
    pub census_block_geoid: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ResolvedAddress {
    pub query: String,
    pub matched_address: String,
    pub location: GeocodedLocation,
    pub geocode_ms: u64,
    pub cache_hit: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfidenceTier {
    CheckoutConfirmed,
    FccLocationDerived,
    FccBlockLikely,
    PublicPricingOnly,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceType {
    Fiber,
    Cable,
    FixedWireless,
    Satellite,
    Dsl,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Confirmed,
    Likely,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeedBasis {
    ProviderCheckout,
    ReportedMaximum,
    PublicPlan,
    FccServedMinimum,
    FccUnderservedMinimum,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PriceBasis {
    CheckoutQuote,
    LivePublicScrape,
    PublicCatalog,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PricingStatus {
    Ready,
    Warming,
    Partial,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ProviderEvidence {
    pub source: String,
    pub technology_label: Option<String>,
    pub total_bsls: Option<u32>,
    pub served_bsls: Option<u32>,
    pub underserved_bsls: Option<u32>,
    pub unserved_bsls: Option<u32>,
    pub block_geoid: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct InternetPlan {
    pub name: String,
    pub downstream_mbps: Option<u32>,
    pub upstream_mbps: Option<u32>,
    pub speed_basis: SpeedBasis,
    pub monthly_price_usd: Option<f32>,
    pub price_basis: PriceBasis,
    pub promo_months: Option<u8>,
    pub equipment_fee_usd: Option<f32>,
    pub install_fee_usd: Option<f32>,
    pub data_cap_gb: Option<u32>,
    pub unlimited_data: Option<bool>,
    pub contract_required: Option<bool>,
    pub observed_at: Option<u64>,
    pub parser_version: Option<String>,
    pub source_url: Option<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct ProviderSource {
    pub label: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct InternetProvider {
    pub name: String,
    pub service_type: ServiceType,
    pub availability: Availability,
    pub confidence_tier: ConfidenceTier,
    pub availability_confidence: u8,
    pub availability_evidence: String,
    pub evidence: ProviderEvidence,
    pub headline: String,
    pub checkout_url: Option<String>,
    pub plans: Vec<InternetPlan>,
    pub source: ProviderSource,
    pub badges: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct CacheHitSummary {
    pub geocode: bool,
    pub availability: bool,
    pub pricing: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct SearchTimings {
    pub total_ms: u64,
    pub geocode_ms: u64,
    pub availability_ms: u64,
    pub pricing_ms: u64,
    pub cache_hits: CacheHitSummary,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct SearchSummary {
    pub provider_count: usize,
    pub confirmed_count: usize,
    pub likely_count: usize,
    pub fiber_available: bool,
    pub cheapest_monthly_price_usd: Option<f32>,
    pub fastest_downstream_mbps: Option<u32>,
    pub fastest_upstream_mbps: Option<u32>,
    pub priced_plan_count: usize,
    pub live_pricing_observation_count: usize,
    pub pricing_observation_count: usize,
    pub pricing_source_count: usize,
    pub pricing_source_failure_count: usize,
    pub pricing_status: PricingStatus,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ProviderSearchResult {
    pub address: String,
    pub matched_address: String,
    pub location: GeocodedLocation,
    pub summary: SearchSummary,
    pub timings: SearchTimings,
    pub providers: Vec<InternetProvider>,
    pub caveats: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PricingSourceSpec {
    pub provider_name: String,
    pub service_type: ServiceType,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct PricingObservation {
    pub provider_name: String,
    pub service_type: ServiceType,
    pub plan_name: String,
    pub downstream_mbps: Option<u32>,
    pub upstream_mbps: Option<u32>,
    pub monthly_price_usd: f32,
    pub promo_months: Option<u8>,
    pub equipment_fee_usd: Option<f32>,
    pub install_fee_usd: Option<f32>,
    pub data_cap_gb: Option<u32>,
    pub unlimited_data: Option<bool>,
    pub contract_required: Option<bool>,
    pub price_basis: PriceBasis,
    pub observed_at: u64,
    pub parser_version: String,
    pub source_url: String,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SearchError {
    #[error("address must not be empty")]
    EmptyAddress,
    #[error("no U.S. address match found for this address")]
    AddressNotFound,
    #[error("real provider data source is not configured; set BROADBANDMAP_API_KEY")]
    ProviderDataSourceMissing,
    #[error("{source_name} request failed: {message}")]
    Upstream {
        source_name: String,
        message: String,
    },
}

#[must_use]
pub fn normalize_cache_key(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

#[must_use]
pub fn normalized_provider_name(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .flat_map(char::to_lowercase)
        .collect()
}

#[must_use]
pub fn provider_key(name: &str) -> String {
    let normalized_name = normalized_provider_name(name);

    for (key, aliases) in [
        ("xfinity", &["xfinity", "comcast"][..]),
        ("spectrum", &["spectrum", "charter"]),
        ("att", &["att", "attfiber", "bellsouth"]),
        ("tmobile", &["tmobile"]),
        ("verizon", &["verizon"]),
        ("starlink", &["starlink", "spacex", "spaceexploration"]),
        ("hughesnet", &["hughesnet", "hughes"]),
        ("viasat", &["viasat"]),
        ("quantum", &["quantum"]),
        ("frontier", &["frontier"]),
        ("cox", &["cox"]),
        ("optimum", &["optimum", "altice", "suddenlink"]),
        ("astound", &["astound", "rcn", "wavebroadband", "grande"]),
        ("brightspeed", &["brightspeed"]),
        ("centurylink", &["centurylink", "lumen"]),
        ("earthlink", &["earthlink"]),
        ("googlefiber", &["googlefiber", "google"]),
        ("kinetic", &["kinetic", "windstream"]),
        ("mediacom", &["mediacom"]),
        ("metronet", &["metronet"]),
        ("sparklight", &["sparklight", "cableone"]),
        ("wow", &["wow", "wideopenwest"]),
        ("ziply", &["ziply"]),
    ] {
        if aliases.iter().any(|alias| normalized_name.contains(alias)) {
            return key.into();
        }
    }

    normalized_name
}

#[must_use]
pub fn normalize_display_provider_name(name: &str) -> String {
    match provider_key(name).as_str() {
        "xfinity" => "Xfinity".into(),
        "spectrum" => "Spectrum".into(),
        "att" => "AT&T".into(),
        "tmobile" => "T-Mobile".into(),
        "verizon" => "Verizon".into(),
        "starlink" => "Starlink".into(),
        "hughesnet" => "HughesNet".into(),
        "viasat" => "Viasat".into(),
        "quantum" => "Quantum Fiber".into(),
        "frontier" => "Frontier".into(),
        "cox" => "Cox".into(),
        "optimum" => "Optimum".into(),
        "astound" => "Astound Broadband".into(),
        "brightspeed" => "Brightspeed".into(),
        "centurylink" => "CenturyLink".into(),
        "earthlink" => "EarthLink".into(),
        "googlefiber" => "Google Fiber".into(),
        "kinetic" => "Kinetic".into(),
        "mediacom" => "Mediacom".into(),
        "metronet" => "Metronet".into(),
        "sparklight" => "Sparklight".into(),
        "wow" => "WOW!".into(),
        "ziply" => "Ziply Fiber".into(),
        _ => name.into(),
    }
}

#[must_use]
pub fn provider_names_match(left: &str, right: &str) -> bool {
    provider_key(left) == provider_key(right)
}

#[must_use]
pub const fn service_label(service_type: &ServiceType) -> &'static str {
    match service_type {
        ServiceType::Fiber => "fiber",
        ServiceType::Cable => "cable",
        ServiceType::FixedWireless => "fixed wireless",
        ServiceType::Satellite => "satellite",
        ServiceType::Dsl => "DSL",
        ServiceType::Unknown => "internet",
    }
}

#[must_use]
pub fn format_mbps(value: u32) -> String {
    if value >= 1_000 && value.is_multiple_of(1_000) {
        format!("{} Gbps", value / 1_000)
    } else {
        format!("{value} Mbps")
    }
}

#[must_use]
pub fn upstream_error(source: &str, error: &reqwest::Error) -> SearchError {
    SearchError::Upstream {
        source_name: source.into(),
        message: error.to_string(),
    }
}

#[must_use]
pub fn unix_timestamp_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

#[must_use]
pub fn best_service_type(first: &ServiceType, second: &ServiceType) -> ServiceType {
    if service_type_rank(second) < service_type_rank(first) {
        second.clone()
    } else {
        first.clone()
    }
}

const fn service_type_rank(service_type: &ServiceType) -> u8 {
    match service_type {
        ServiceType::Fiber => 0,
        ServiceType::Cable => 1,
        ServiceType::FixedWireless => 2,
        ServiceType::Dsl => 3,
        ServiceType::Satellite => 4,
        ServiceType::Unknown => 5,
    }
}

#[must_use]
pub fn best_availability(first: &Availability, second: &Availability) -> Availability {
    if availability_rank(second) < availability_rank(first) {
        second.clone()
    } else {
        first.clone()
    }
}

const fn availability_rank(availability: &Availability) -> u8 {
    match availability {
        Availability::Confirmed => 0,
        Availability::Likely => 1,
        Availability::Unknown => 2,
    }
}
