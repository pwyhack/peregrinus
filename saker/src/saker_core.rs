use std::{
    env,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::{
    availability::{
        fetch_arcgis_bdc_block_providers, fetch_broadband_map_providers, merge_provider,
    },
    cache::{CacheLookup, DurableCache},
    geocode::{
        GeocodedAddress, geocode_address, suggest_addresses_census, suggest_addresses_photon,
    },
    pricing_catalog::{CatalogSummaryEntry, catalog_summary, enrich_providers_with_catalog},
    pricing_scraper::{PricingCollection, PricingEngine, merge_live_pricing_observations},
};

pub use crate::model::*;

const SUGGEST_FRESH_TTL: Duration = Duration::from_mins(10);
const SUGGEST_STALE_TTL: Duration = Duration::from_hours(1);
const GEOCODE_FRESH_TTL: Duration = Duration::from_hours(24);
const GEOCODE_STALE_TTL: Duration = Duration::from_hours(24 * 7);
const AVAILABILITY_FRESH_TTL: Duration = Duration::from_hours(24);
const AVAILABILITY_STALE_TTL: Duration = Duration::from_hours(24 * 7);

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedGeocode {
    matched_address: String,
    location: GeocodedLocation,
}

impl From<GeocodedAddress> for CachedGeocode {
    fn from(value: GeocodedAddress) -> Self {
        Self {
            matched_address: value.matched_address,
            location: value.location,
        }
    }
}

impl From<CachedGeocode> for GeocodedAddress {
    fn from(value: CachedGeocode) -> Self {
        Self {
            matched_address: value.matched_address,
            location: value.location,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProviderAggregator {
    client: reqwest::Client,
    broadband_map_api_key: Option<String>,
    suggest_cache: DurableCache<Vec<AddressSuggestion>>,
    geocode_cache: DurableCache<CachedGeocode>,
    availability_cache: DurableCache<Vec<InternetProvider>>,
    pricing_engine: PricingEngine,
}

impl Default for ProviderAggregator {
    fn default() -> Self {
        Self::from_env()
    }
}

impl ProviderAggregator {
    #[must_use]
    pub fn from_env() -> Self {
        Self::with_pricing_sources(
            env::var("BROADBANDMAP_API_KEY").ok(),
            PricingEngine::pricing_sources_from_env(),
        )
    }

    #[must_use]
    pub fn with_pricing_sources(
        broadband_map_api_key: Option<String>,
        pricing_sources: Vec<PricingSourceSpec>,
    ) -> Self {
        let client = build_http_client();
        Self {
            pricing_engine: PricingEngine::new(client.clone(), pricing_sources),
            client,
            broadband_map_api_key: broadband_map_api_key.filter(|key| !key.trim().is_empty()),
            suggest_cache: DurableCache::from_env("suggest", SUGGEST_FRESH_TTL, SUGGEST_STALE_TTL),
            geocode_cache: DurableCache::from_env("geocode", GEOCODE_FRESH_TTL, GEOCODE_STALE_TTL),
            availability_cache: DurableCache::from_env(
                "availability",
                AVAILABILITY_FRESH_TTL,
                AVAILABILITY_STALE_TTL,
            ),
        }
    }

    #[cfg(test)]
    #[must_use]
    pub fn new_in_memory(
        broadband_map_api_key: Option<String>,
        pricing_sources: Vec<PricingSourceSpec>,
    ) -> Self {
        let client = build_http_client();
        Self {
            pricing_engine: PricingEngine::new_in_memory(client.clone(), pricing_sources),
            client,
            broadband_map_api_key: broadband_map_api_key.filter(|key| !key.trim().is_empty()),
            suggest_cache: DurableCache::new_in_memory(SUGGEST_FRESH_TTL, SUGGEST_STALE_TTL),
            geocode_cache: DurableCache::new_in_memory(GEOCODE_FRESH_TTL, GEOCODE_STALE_TTL),
            availability_cache: DurableCache::new_in_memory(
                AVAILABILITY_FRESH_TTL,
                AVAILABILITY_STALE_TTL,
            ),
        }
    }

    #[must_use]
    pub fn catalog_summary(&self) -> Vec<CatalogSummaryEntry> {
        let _ = &self.client;
        catalog_summary()
    }

    /// Return fast address suggestions backed by Photon with U.S. Census fallback.
    ///
    /// # Errors
    ///
    /// Returns [`SearchError::EmptyAddress`] for blank input and [`SearchError::Upstream`] when
    /// both autocomplete sources fail.
    pub async fn suggest_addresses(
        &self,
        query: &AddressQuery,
    ) -> Result<Vec<AddressSuggestion>, SearchError> {
        let address = query.normalized();
        if address.is_empty() {
            return Err(SearchError::EmptyAddress);
        }

        let cache_key = normalize_cache_key(&address);
        match self.suggest_cache.get(&cache_key) {
            CacheLookup::Fresh(suggestions) => return Ok(suggestions),
            CacheLookup::Stale(suggestions) => {
                self.spawn_suggest_refresh(cache_key, address);
                return Ok(suggestions);
            }
            CacheLookup::Miss => {}
        }

        let suggestions = fetch_suggestions(&self.client, &address).await?;
        self.suggest_cache.insert(&cache_key, suggestions.clone());
        Ok(suggestions)
    }

    /// Resolve a street address via the authoritative U.S. Census Geocoder.
    ///
    /// # Errors
    ///
    /// Returns [`SearchError::EmptyAddress`] for blank input, [`SearchError::AddressNotFound`]
    /// when Census cannot geocode the address, and [`SearchError::Upstream`] for source failures.
    pub async fn resolve_address(
        &self,
        query: &AddressQuery,
    ) -> Result<ResolvedAddress, SearchError> {
        let address = query.normalized();
        if address.is_empty() {
            return Err(SearchError::EmptyAddress);
        }

        let started = Instant::now();
        let (geocoded, cache_hit) = self.geocode_with_cache(&address).await?;
        Ok(ResolvedAddress {
            query: address,
            matched_address: geocoded.matched_address,
            location: geocoded.location,
            geocode_ms: elapsed_ms(started),
            cache_hit,
        })
    }

    /// Search real availability sources for internet providers at an address.
    ///
    /// # Errors
    ///
    /// Returns [`SearchError::EmptyAddress`] for blank input, [`SearchError::AddressNotFound`]
    /// when Census cannot geocode the address, and [`SearchError::Upstream`] for source failures.
    pub async fn search(&self, query: &AddressQuery) -> Result<ProviderSearchResult, SearchError> {
        let total_started = Instant::now();
        let address = query.normalized();
        if address.is_empty() {
            return Err(SearchError::EmptyAddress);
        }

        let geocode_started = Instant::now();
        let (geocoded, geocode_cache_hit) = self.geocode_with_cache(&address).await?;
        let geocode_ms = elapsed_ms(geocode_started);

        let availability_started = Instant::now();
        let (mut providers, availability_cache_hit, mut caveats) =
            self.lookup_availability(&geocoded.location).await?;
        let availability_ms = elapsed_ms(availability_started);

        let pricing_started = Instant::now();
        enrich_providers_with_catalog(&mut providers);
        let pricing_collection = self.pricing_engine.collect_and_warm(&providers);
        merge_live_pricing_observations(&mut providers, &pricing_collection.observations);
        let pricing_ms = elapsed_ms(pricing_started);

        append_pricing_caveats(&mut caveats, &pricing_collection);
        let summary = summarize(&providers, &pricing_collection);
        let timings = SearchTimings {
            total_ms: elapsed_ms(total_started),
            geocode_ms,
            availability_ms,
            pricing_ms,
            cache_hits: CacheHitSummary {
                geocode: geocode_cache_hit,
                availability: availability_cache_hit,
                pricing: pricing_collection.cache_hit,
            },
        };

        tracing::info!(
            address = %address,
            matched_address = %geocoded.matched_address,
            geocode_ms = timings.geocode_ms,
            availability_ms = timings.availability_ms,
            pricing_ms = timings.pricing_ms,
            total_ms = timings.total_ms,
            geocode_cache_hit,
            availability_cache_hit,
            pricing_cache_hit = pricing_collection.cache_hit,
            provider_count = summary.provider_count,
            pricing_status = ?summary.pricing_status,
            "address search completed"
        );

        Ok(ProviderSearchResult {
            address,
            matched_address: geocoded.matched_address,
            location: geocoded.location,
            summary,
            timings,
            providers,
            caveats,
        })
    }

    async fn geocode_with_cache(
        &self,
        address: &str,
    ) -> Result<(GeocodedAddress, bool), SearchError> {
        let cache_key = normalize_cache_key(address);
        match self.geocode_cache.get(&cache_key) {
            CacheLookup::Fresh(cached) => return Ok((cached.into(), true)),
            CacheLookup::Stale(cached) => {
                self.spawn_geocode_refresh(cache_key, address.to_owned());
                return Ok((cached.into(), true));
            }
            CacheLookup::Miss => {}
        }

        let geocoded = geocode_address(&self.client, address).await?;
        self.geocode_cache
            .insert(&cache_key, CachedGeocode::from(geocoded.clone()));
        Ok((geocoded, false))
    }

    async fn lookup_availability(
        &self,
        location: &GeocodedLocation,
    ) -> Result<(Vec<InternetProvider>, bool, Vec<String>), SearchError> {
        let mut caveats = Vec::new();

        if let Some(api_key) = self.broadband_map_api_key.as_deref() {
            let cache_key = format!("bmap:{:.5},{:.5}", location.latitude, location.longitude);
            let (providers, cache_hit) = match self.availability_cache.get(&cache_key) {
                CacheLookup::Fresh(cached) => (cached, true),
                CacheLookup::Stale(cached) => {
                    self.spawn_broadband_map_refresh(
                        cache_key,
                        api_key.to_owned(),
                        location.clone(),
                    );
                    (cached, true)
                }
                CacheLookup::Miss => {
                    let fetched =
                        fetch_broadband_map_providers(&self.client, api_key, location).await?;
                    self.availability_cache.insert(&cache_key, fetched.clone());
                    (fetched, false)
                }
            };
            caveats.push(
                "Local availability is FCC-derived and still requires provider checkout for exact eligibility."
                    .into(),
            );
            return Ok((providers, cache_hit, caveats));
        }

        let Some(block_geoid) = location.census_block_geoid.as_deref() else {
            caveats.push(
                "Census did not return a Census block GEOID, so local provider availability could not be inferred."
                    .into(),
            );
            return Ok((Vec::new(), false, caveats));
        };

        let cache_key = format!("arcgis:{block_geoid}");
        let (providers, cache_hit) = match self.availability_cache.get(&cache_key) {
            CacheLookup::Fresh(cached) => (cached, true),
            CacheLookup::Stale(cached) => {
                self.spawn_arcgis_refresh(cache_key, block_geoid.to_owned());
                (cached, true)
            }
            CacheLookup::Miss => {
                match fetch_arcgis_bdc_block_providers(&self.client, block_geoid).await {
                    Ok(fetched) => {
                        self.availability_cache.insert(&cache_key, fetched.clone());
                        (fetched, false)
                    }
                    Err(error) => {
                        tracing::warn!(%block_geoid, %error, "FCC/Esri ArcGIS lookup failed");
                        caveats.push(format!(
                        "FCC/Esri block-level availability lookup failed ({error}); no local providers could be confirmed."
                    ));
                        return Ok((Vec::new(), false, caveats));
                    }
                }
            }
        };

        if providers.is_empty() {
            caveats.push(
                "No FCC/Esri block-level provider records were returned for this Census block."
                    .into(),
            );
        } else {
            caveats.push(
                "Using FCC/Esri block-level availability because BROADBANDMAP_API_KEY is not configured. This is local availability intelligence, not provider checkout confirmation."
                    .into(),
            );
        }

        let mut deduped = Vec::new();
        for provider in providers {
            merge_provider(&mut deduped, provider);
        }

        Ok((deduped, cache_hit, caveats))
    }

    fn spawn_suggest_refresh(&self, cache_key: String, address: String) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let client = self.client.clone();
        let cache = self.suggest_cache.clone();
        runtime.spawn(async move {
            if let Ok(fresh) = fetch_suggestions(&client, &address).await {
                cache.insert(&cache_key, fresh);
            }
        });
    }

    fn spawn_geocode_refresh(&self, cache_key: String, address: String) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let client = self.client.clone();
        let cache = self.geocode_cache.clone();
        runtime.spawn(async move {
            if let Ok(fresh) = geocode_address(&client, &address).await {
                cache.insert(&cache_key, CachedGeocode::from(fresh));
            }
        });
    }

    fn spawn_broadband_map_refresh(
        &self,
        cache_key: String,
        api_key: String,
        location: GeocodedLocation,
    ) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let client = self.client.clone();
        let cache = self.availability_cache.clone();
        runtime.spawn(async move {
            if let Ok(fresh) = fetch_broadband_map_providers(&client, &api_key, &location).await {
                cache.insert(&cache_key, fresh);
            }
        });
    }

    fn spawn_arcgis_refresh(&self, cache_key: String, block_geoid: String) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let client = self.client.clone();
        let cache = self.availability_cache.clone();
        runtime.spawn(async move {
            if let Ok(fresh) = fetch_arcgis_bdc_block_providers(&client, &block_geoid).await {
                cache.insert(&cache_key, fresh);
            }
        });
    }
}

fn build_http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .http1_only()
        .user_agent("Peregrinus/0.2 (+https://github.com/pwyhack/peregrinus)")
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

async fn fetch_suggestions(
    client: &reqwest::Client,
    address: &str,
) -> Result<Vec<AddressSuggestion>, SearchError> {
    match suggest_addresses_photon(client, address).await {
        Ok(suggestions) if !suggestions.is_empty() => Ok(suggestions),
        Ok(_) => suggest_addresses_census(client, address).await,
        Err(photon_error) => {
            tracing::debug!(%photon_error, "Photon autocomplete failed; falling back to Census");
            suggest_addresses_census(client, address).await
        }
    }
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn append_pricing_caveats(caveats: &mut Vec<String>, pricing: &PricingCollection) {
    if pricing.observations.is_empty() {
        caveats.push(
            "Live pricing observations are warming or unavailable; curated public broadband label catalog plans are shown where matched."
                .into(),
        );
    } else {
        caveats.push(format!(
            "Live pricing intelligence is scraped from public provider marketing pages ({} observations across {} source(s)) and is not an address-specific checkout quote.",
            pricing.observations.len(),
            pricing.source_count
        ));
    }

    if pricing.failure_count > 0 {
        caveats.push(format!(
            "{} live pricing source(s) failed or returned no parseable plan price during this lookup.",
            pricing.failure_count
        ));
    }

    caveats.extend([
        "Provider checkout remains the source of truth for exact-address eligibility, taxes, installation fees, equipment fees, autopay discounts, data caps, and contract terms."
            .into(),
        "FCC availability data reports providers, technology, and block/location coverage; it does not include retail price, promo, equipment, data-cap, or contract terms."
            .into(),
    ]);
}

fn summarize(providers: &[InternetProvider], pricing: &PricingCollection) -> SearchSummary {
    let confirmed_count = providers
        .iter()
        .filter(|provider| provider.availability == Availability::Confirmed)
        .count();
    let likely_count = providers
        .iter()
        .filter(|provider| provider.availability == Availability::Likely)
        .count();
    let fiber_available = providers
        .iter()
        .any(|provider| provider.service_type == ServiceType::Fiber);

    let cheapest_monthly_price_usd = providers
        .iter()
        .flat_map(|provider| provider.plans.iter())
        .filter_map(|plan| plan.monthly_price_usd)
        .min_by(f32::total_cmp);

    let fastest_downstream_mbps = providers
        .iter()
        .flat_map(|provider| provider.plans.iter())
        .filter_map(|plan| plan.downstream_mbps)
        .max();

    let fastest_upstream_mbps = providers
        .iter()
        .flat_map(|provider| provider.plans.iter())
        .filter_map(|plan| plan.upstream_mbps)
        .max();

    let priced_plan_count = providers
        .iter()
        .flat_map(|provider| provider.plans.iter())
        .filter(|plan| plan.monthly_price_usd.is_some())
        .count();

    let live_pricing_observation_count = providers
        .iter()
        .flat_map(|provider| provider.plans.iter())
        .filter(|plan| plan.price_basis == PriceBasis::LivePublicScrape)
        .count();

    let pricing_status = if pricing.warming_count > 0 {
        PricingStatus::Warming
    } else if pricing.failure_count > 0 {
        PricingStatus::Partial
    } else {
        PricingStatus::Ready
    };

    SearchSummary {
        provider_count: providers.len(),
        confirmed_count,
        likely_count,
        fiber_available,
        cheapest_monthly_price_usd,
        fastest_downstream_mbps,
        fastest_upstream_mbps,
        priced_plan_count,
        live_pricing_observation_count,
        pricing_observation_count: pricing.observations.len(),
        pricing_source_count: pricing.source_count,
        pricing_source_failure_count: pricing.failure_count,
        pricing_status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_provider(
        name: &str,
        service_type: ServiceType,
        availability: Availability,
        plans: Vec<InternetPlan>,
    ) -> InternetProvider {
        InternetProvider {
            name: name.into(),
            service_type,
            availability,
            confidence_tier: ConfidenceTier::FccBlockLikely,
            availability_confidence: 90,
            availability_evidence: "Test".into(),
            evidence: ProviderEvidence::default(),
            headline: "Example".into(),
            checkout_url: None,
            plans,
            source: ProviderSource {
                label: "Test".into(),
                url: None,
            },
            badges: vec![],
            notes: vec![],
        }
    }

    fn sample_plan(
        down: Option<u32>,
        up: Option<u32>,
        price: Option<f32>,
        price_basis: PriceBasis,
    ) -> InternetPlan {
        InternetPlan {
            name: "Plan".into(),
            downstream_mbps: down,
            upstream_mbps: up,
            speed_basis: SpeedBasis::PublicPlan,
            monthly_price_usd: price,
            price_basis,
            promo_months: None,
            equipment_fee_usd: None,
            install_fee_usd: None,
            data_cap_gb: None,
            unlimited_data: None,
            contract_required: None,
            observed_at: None,
            parser_version: None,
            source_url: None,
            notes: vec![],
        }
    }

    #[test]
    fn normalizes_address_whitespace() {
        let query = AddressQuery {
            address: "  123   Main St   ".into(),
        };
        assert_eq!(query.normalized(), "123 Main St");
    }

    #[tokio::test]
    async fn rejects_empty_address_across_all_endpoints() {
        let aggregator = ProviderAggregator::new_in_memory(None, vec![]);
        let query = AddressQuery {
            address: "   ".into(),
        };

        assert_eq!(
            aggregator.search(&query).await,
            Err(SearchError::EmptyAddress)
        );
        assert_eq!(
            aggregator.suggest_addresses(&query).await,
            Err(SearchError::EmptyAddress)
        );
        assert_eq!(
            aggregator.resolve_address(&query).await,
            Err(SearchError::EmptyAddress)
        );
    }

    #[test]
    fn summarize_aggregates_speeds_prices_and_pricing_status() {
        let providers = vec![
            sample_provider(
                "FiberCo",
                ServiceType::Fiber,
                Availability::Likely,
                vec![
                    sample_plan(
                        Some(1_000),
                        Some(1_000),
                        Some(70.0),
                        PriceBasis::PublicCatalog,
                    ),
                    sample_plan(
                        Some(2_000),
                        Some(2_000),
                        Some(95.0),
                        PriceBasis::LivePublicScrape,
                    ),
                ],
            ),
            sample_provider(
                "CableCo",
                ServiceType::Cable,
                Availability::Confirmed,
                vec![sample_plan(Some(500), Some(20), None, PriceBasis::Unknown)],
            ),
        ];

        let pricing = PricingCollection {
            observations: vec![],
            source_count: 2,
            failure_count: 0,
            warming_count: 1,
            cache_hit: false,
        };

        let summary = summarize(&providers, &pricing);
        assert_eq!(summary.provider_count, 2);
        assert_eq!(summary.confirmed_count, 1);
        assert_eq!(summary.likely_count, 1);
        assert!(summary.fiber_available);
        assert_eq!(summary.cheapest_monthly_price_usd, Some(70.0));
        assert_eq!(summary.fastest_downstream_mbps, Some(2_000));
        assert_eq!(summary.fastest_upstream_mbps, Some(2_000));
        assert_eq!(summary.priced_plan_count, 2);
        assert_eq!(summary.live_pricing_observation_count, 1);
        assert_eq!(summary.pricing_status, PricingStatus::Warming);
    }

    #[test]
    fn catalog_summary_exposes_23_isps() {
        let aggregator = ProviderAggregator::new_in_memory(None, vec![]);
        assert_eq!(aggregator.catalog_summary().len(), 23);
    }
}
