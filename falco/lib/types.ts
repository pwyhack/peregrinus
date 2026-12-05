export type AddressSuggestion = {
  address: string;
  latitude: number;
  longitude: number;
  source: string; // e.g. "photon" | "census"
};

export type GeocodedLocation = {
  latitude: number;
  longitude: number;
  census_block_geoid: string | null;
};

export type ResolvedAddress = {
  query: string;
  matched_address: string;
  location: GeocodedLocation;
  geocode_ms: number;
  cache_hit: boolean;
};

export type ServiceType =
  | "fiber"
  | "cable"
  | "fixed_wireless"
  | "satellite"
  | "dsl"
  | "unknown";
export type Availability = "confirmed" | "likely" | "unknown";
export type ConfidenceTier =
  | "checkout_confirmed"
  | "fcc_location_derived"
  | "fcc_block_likely"
  | "public_pricing_only"
  | "unknown";
export type SpeedBasis =
  | "provider_checkout"
  | "reported_maximum"
  | "public_plan"
  | "fcc_served_minimum"
  | "fcc_underserved_minimum"
  | "unknown";
export type PriceBasis =
  | "checkout_quote"
  | "live_public_scrape"
  | "public_catalog"
  | "unknown";
export type PricingStatus = "ready" | "warming" | "partial";

export type ProviderEvidence = {
  source: string;
  technology_label: string | null;
  total_bsls: number | null;
  served_bsls: number | null;
  underserved_bsls: number | null;
  unserved_bsls: number | null;
  block_geoid: string | null;
};

export type InternetPlan = {
  name: string;
  downstream_mbps: number | null;
  upstream_mbps: number | null;
  speed_basis: SpeedBasis;
  monthly_price_usd: number | null;
  price_basis: PriceBasis;
  promo_months: number | null;
  equipment_fee_usd: number | null;
  install_fee_usd: number | null;
  data_cap_gb: number | null;
  unlimited_data: boolean | null;
  contract_required: boolean | null;
  observed_at: number | null;
  parser_version: string | null;
  source_url: string | null;
  notes: string[];
};

export type ProviderSource = {
  label: string;
  url: string | null;
};

export type InternetProvider = {
  name: string;
  service_type: ServiceType;
  availability: Availability;
  confidence_tier: ConfidenceTier;
  availability_confidence: number; // 0..100
  availability_evidence: string;
  evidence: ProviderEvidence;
  headline: string;
  checkout_url: string | null;
  plans: InternetPlan[];
  source: ProviderSource;
  badges: string[];
  notes: string[];
};

export type CacheHitSummary = {
  geocode: boolean;
  availability: boolean;
  pricing: boolean;
};

export type SearchTimings = {
  total_ms: number;
  geocode_ms: number;
  availability_ms: number;
  pricing_ms: number;
  cache_hits: CacheHitSummary;
};

export type SearchSummary = {
  provider_count: number;
  confirmed_count: number;
  likely_count: number;
  fiber_available: boolean;
  cheapest_monthly_price_usd: number | null;
  fastest_downstream_mbps: number | null;
  fastest_upstream_mbps: number | null;
  priced_plan_count: number;
  live_pricing_observation_count: number;
  pricing_observation_count: number;
  pricing_source_count: number;
  pricing_source_failure_count: number;
  pricing_status: PricingStatus;
};

export type ProviderSearchResult = {
  address: string;
  matched_address: string;
  location: GeocodedLocation;
  summary: SearchSummary;
  timings: SearchTimings;
  providers: InternetProvider[];
  caveats: string[];
};

export type CatalogSummaryEntry = {
  provider_key: string;
  display_name: string;
  service_types: ServiceType[];
  checkout_url: string;
  plan_count: number;
  last_verified: string;
};

export type SortField =
  | "recommended"
  | "price_asc"
  | "download_desc"
  | "upload_desc"
  | "confidence_desc";

export type DensityMode = "comfortable" | "compact";

export type FilterState = {
  serviceTypes: ServiceType[];
  minConfidence: number;
  noContractOnly: boolean;
  unlimitedDataOnly: boolean;
  gigabitOnly: boolean;
  query: string;
  sort: SortField;
};

export type ProviderRow = {
  id: string;
  providerName: string;
  serviceType: ServiceType;
  availability: Availability;
  confidenceTier: ConfidenceTier;
  confidenceScore: number;
  availabilityEvidence: string;
  evidence: ProviderEvidence;
  headline: string;
  checkoutUrl: string | null;
  sourceLabel: string;
  sourceUrl: string | null;
  badges: string[];
  notes: string[];
  plans: InternetPlan[]; // sorted best/priced first
  lowestPriceUsd: number | null;
  highestPriceUsd: number | null;
  hasLivePrice: boolean;
  primaryPriceBasis: PriceBasis;
  maxDownstreamMbps: number | null;
  minDownstreamMbps: number | null;
  maxUpstreamMbps: number | null;
  bestSpeedBasis: SpeedBasis;
  symmetrical: boolean;
  equipmentFeeUsd: number | null;
  installFeeUsd: number | null;
  hasUnlimitedData: boolean;
  hasNoContract: boolean;
  dataCapSummary: string;
  contractSummary: string;
};
