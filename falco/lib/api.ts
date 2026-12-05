import type {
  AddressSuggestion,
  CatalogSummaryEntry,
  InternetPlan,
  InternetProvider,
  ProviderSearchResult,
  ResolvedAddress,
} from "./types";

export const API_BASE = (
  process.env.NEXT_PUBLIC_SAKER_API_URL ?? "http://127.0.0.1:1314"
).replace(/\/$/, "");

export const SAMPLE_ADDRESSES: readonly { label: string; address: string }[] = [
  { label: "Denver, CO", address: "1437 Bannock St, Denver, CO 80202" },
  { label: "Austin, TX", address: "301 W 2nd St, Austin, TX 78701" },
  { label: "Seattle, WA", address: "600 4th Ave, Seattle, WA 98104" },
  { label: "Brooklyn, NY", address: "209 Joralemon St, Brooklyn, NY 11201" },
];

export type CachedResult<T> = {
  data: T;
  fromCache: boolean;
  stale: boolean;
  elapsedMs: number;
};

type Guard<T> = (value: unknown) => value is T;
const string = (v: unknown): v is string => typeof v === "string";
const number = (v: unknown): v is number =>
  typeof v === "number" && Number.isFinite(v);
const boolean = (v: unknown): v is boolean => typeof v === "boolean";
const record = (v: unknown): v is Record<string, unknown> =>
  typeof v === "object" && v !== null;
const nullable =
  <T>(test: Guard<T>): Guard<T | null> =>
  (v): v is T | null =>
    v === null || test(v);
const list =
  <T>(test: Guard<T>): Guard<T[]> =>
  (v): v is T[] =>
    Array.isArray(v) && v.every(test);
function oneOf<T extends string>(...values: T[]): Guard<T> {
  const allowed = new Set<string>(values);
  return (v): v is T => string(v) && allowed.has(v);
}
function shape<T>(fields: { [K in keyof T]-?: Guard<T[K]> }): Guard<T> {
  return (v): v is T => {
    if (!record(v)) return false;
    for (const key in fields) {
      if (!fields[key](v[key])) return false;
    }
    return true;
  };
}

const optionalNumber = nullable(number);
const optionalString = nullable(string);
const serviceType = oneOf(
  "fiber",
  "cable",
  "fixed_wireless",
  "satellite",
  "dsl",
  "unknown",
);
const location = shape<ResolvedAddress["location"]>({
  latitude: number,
  longitude: number,
  census_block_geoid: optionalString,
});
const suggestion = shape<AddressSuggestion>({
  address: string,
  latitude: number,
  longitude: number,
  source: string,
});
const suggestions = list(suggestion);
const resolvedAddress = shape<ResolvedAddress>({
  query: string,
  matched_address: string,
  location,
  geocode_ms: number,
  cache_hit: boolean,
});
const catalog = list(
  shape<CatalogSummaryEntry>({
    provider_key: string,
    display_name: string,
    service_types: list(serviceType),
    checkout_url: string,
    plan_count: number,
    last_verified: string,
  }),
);
const plan = shape<InternetPlan>({
  name: string,
  downstream_mbps: optionalNumber,
  upstream_mbps: optionalNumber,
  speed_basis: oneOf(
    "provider_checkout",
    "reported_maximum",
    "public_plan",
    "fcc_served_minimum",
    "fcc_underserved_minimum",
    "unknown",
  ),
  monthly_price_usd: optionalNumber,
  price_basis: oneOf(
    "checkout_quote",
    "live_public_scrape",
    "public_catalog",
    "unknown",
  ),
  promo_months: optionalNumber,
  equipment_fee_usd: optionalNumber,
  install_fee_usd: optionalNumber,
  data_cap_gb: optionalNumber,
  unlimited_data: nullable(boolean),
  contract_required: nullable(boolean),
  observed_at: optionalNumber,
  parser_version: optionalString,
  source_url: optionalString,
  notes: list(string),
});
const provider = shape<InternetProvider>({
  name: string,
  service_type: serviceType,
  availability: oneOf("confirmed", "likely", "unknown"),
  confidence_tier: oneOf(
    "checkout_confirmed",
    "fcc_location_derived",
    "fcc_block_likely",
    "public_pricing_only",
    "unknown",
  ),
  availability_confidence: number,
  availability_evidence: string,
  evidence: shape<InternetProvider["evidence"]>({
    source: string,
    technology_label: optionalString,
    total_bsls: optionalNumber,
    served_bsls: optionalNumber,
    underserved_bsls: optionalNumber,
    unserved_bsls: optionalNumber,
    block_geoid: optionalString,
  }),
  headline: string,
  checkout_url: optionalString,
  plans: list(plan),
  source: shape<InternetProvider["source"]>({
    label: string,
    url: optionalString,
  }),
  badges: list(string),
  notes: list(string),
});
const searchResult = shape<ProviderSearchResult>({
  address: string,
  matched_address: string,
  location,
  providers: list(provider),
  caveats: list(string),
  summary: shape<ProviderSearchResult["summary"]>({
    provider_count: number,
    confirmed_count: number,
    likely_count: number,
    fiber_available: boolean,
    cheapest_monthly_price_usd: optionalNumber,
    fastest_downstream_mbps: optionalNumber,
    fastest_upstream_mbps: optionalNumber,
    priced_plan_count: number,
    live_pricing_observation_count: number,
    pricing_observation_count: number,
    pricing_source_count: number,
    pricing_source_failure_count: number,
    pricing_status: oneOf("ready", "warming", "partial"),
  }),
  timings: shape<ProviderSearchResult["timings"]>({
    total_ms: number,
    geocode_ms: number,
    availability_ms: number,
    pricing_ms: number,
    cache_hits: shape<ProviderSearchResult["timings"]["cache_hits"]>({
      geocode: boolean,
      availability: boolean,
      pricing: boolean,
    }),
  }),
});

export function normalizeAddressKey(query: string): string {
  return query.trim().replace(/\s+/g, " ").toLowerCase();
}

export function shouldFetchSuggestions(query: string): boolean {
  const key = normalizeAddressKey(query);
  return (
    key.length >= 5 ||
    /^\d+\s+\S{2,}/.test(key) ||
    (key.length >= 4 && key.includes(","))
  );
}

let requestSequence = 0;

type Entry<T> = { key: string; savedAt: number; data: T };
function addressCache<T>(
  name: string,
  valid: Guard<T>,
  freshMs: number,
  lifetimeMs: number,
  limit: number,
) {
  const storageKey = `peregrinus:v1:${API_BASE}:${name}`;
  const entries = new Map<string, Entry<T> & { requestId: number }>();
  const isEntry = shape<Entry<T>>({
    key: string,
    savedAt: number,
    data: valid,
  });
  let loaded = false;

  function usable(entry: Entry<T>) {
    const age = Date.now() - entry.savedAt;
    return age >= 0 && age < lifetimeMs;
  }

  function load() {
    if (loaded) return;
    loaded = true;
    try {
      const stored: unknown = JSON.parse(
        window.sessionStorage.getItem(storageKey) ?? "[]",
      );
      if (Array.isArray(stored)) {
        for (const entry of stored.slice(-limit)) {
          if (isEntry(entry) && usable(entry))
            entries.set(entry.key, { ...entry, requestId: 0 });
        }
      }
    } catch {
      /* Browser storage is optional. */
    }
  }

  return {
    read(address: string): CachedResult<T> | null {
      if (typeof window === "undefined") return null;
      const start = performance.now();
      load();
      const key = normalizeAddressKey(address);
      const entry = entries.get(key);
      if (!entry || !usable(entry)) {
        entries.delete(key);
        return null;
      }
      return {
        data: entry.data,
        fromCache: true,
        stale: Date.now() - entry.savedAt >= freshMs,
        elapsedMs: Math.round(performance.now() - start),
      };
    },
    write(address: string, data: T, requestId: number) {
      if (typeof window === "undefined") return;
      load();
      const key = normalizeAddressKey(address);
      const prior = entries.get(key);
      if (prior && prior.requestId > requestId) return;
      entries.delete(key);
      entries.set(key, { key, data, savedAt: Date.now(), requestId });
      for (const [entryKey, entry] of entries) {
        if (!usable(entry) || entries.size > limit) entries.delete(entryKey);
      }
      try {
        window.sessionStorage.setItem(
          storageKey,
          JSON.stringify([...entries.values()]),
        );
      } catch {
        /* Keep the in-memory result if storage is full or disabled. */
      }
    },
  };
}

const minute = 60_000;
const suggestionCache = addressCache(
  "suggestions",
  suggestions,
  minute,
  6 * minute,
  40,
);
const searchCache = addressCache(
  "searches",
  searchResult,
  2 * minute,
  30 * minute,
  12,
);
export function readCachedSuggestions(
  query: string,
): CachedResult<AddressSuggestion[]> | null {
  return suggestionCache.read(query);
}
export function readCachedSearch(
  address: string,
): CachedResult<ProviderSearchResult> | null {
  return searchCache.read(address);
}

async function request<T>(
  path: string,
  valid: Guard<T>,
  init: RequestInit,
): Promise<T> {
  const response = await fetch(`${API_BASE}${path}`, {
    cache: "no-store",
    ...init,
  });
  if (!response.ok) {
    const body: unknown = await response.json().catch(() => null);
    throw new Error(
      record(body) && string(body.error)
        ? body.error
        : `Saker returned HTTP ${response.status}`,
    );
  }
  const body: unknown = await response.json();
  if (!valid(body))
    throw new Error(`Unexpected Saker response for ${path.split("?")[0]}`);
  return body;
}

function postAddress(address: string, signal?: AbortSignal): RequestInit {
  return {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ address: address.trim() }),
    signal,
  };
}

export async function suggestAddresses(
  query: string,
  signal?: AbortSignal,
): Promise<AddressSuggestion[]> {
  signal?.throwIfAborted();
  if (!shouldFetchSuggestions(query)) return [];
  const cached = readCachedSuggestions(query);
  if (cached && !cached.stale) return cached.data;
  const requestId = ++requestSequence;
  const data = await request(
    `/v1/search/address/suggest?q=${encodeURIComponent(query.trim())}`,
    suggestions,
    { signal },
  );
  suggestionCache.write(query, data, requestId);
  return data;
}

export async function searchProviders(
  address: string,
  options?: { signal?: AbortSignal; bypassCache?: boolean },
): Promise<CachedResult<ProviderSearchResult>> {
  options?.signal?.throwIfAborted();
  if (!options?.bypassCache) {
    const cached = readCachedSearch(address);
    if (cached && !cached.stale) return cached;
  }
  const start = performance.now();
  const requestId = ++requestSequence;
  const data = await request(
    "/v1/search/address",
    searchResult,
    postAddress(address, options?.signal),
  );
  searchCache.write(address, data, requestId);
  return {
    data,
    fromCache: false,
    stale: false,
    elapsedMs: Math.round(performance.now() - start),
  };
}

export async function resolveAddress(
  address: string,
  signal?: AbortSignal,
): Promise<ResolvedAddress> {
  return request(
    "/v1/search/address/resolve",
    resolvedAddress,
    postAddress(address, signal),
  );
}

export async function fetchCatalog(
  signal?: AbortSignal,
): Promise<CatalogSummaryEntry[]> {
  return request("/v1/providers/catalog", catalog, { signal });
}

export async function checkHealth(signal?: AbortSignal): Promise<boolean> {
  try {
    const health = await request(
      "/healthz",
      shape<{ ok: boolean }>({ ok: boolean }),
      { signal },
    );
    return health.ok;
  } catch {
    signal?.throwIfAborted();
    return false;
  }
}

const recentKey = "peregrinus:recent-addresses";
export function getRecentAddresses(): AddressSuggestion[] {
  if (typeof window === "undefined") return [];
  try {
    const stored: unknown = JSON.parse(
      window.localStorage.getItem(recentKey) ?? "[]",
    );
    if (!Array.isArray(stored)) return [];
    // The previous Census-only client saved suggestions without a source.
    return stored
      .map((item: unknown) =>
        record(item) && item.source === undefined
          ? { ...item, source: "census" }
          : item,
      )
      .filter(suggestion)
      .slice(0, 5);
  } catch {
    return [];
  }
}

export function saveRecentAddress(suggestion: AddressSuggestion): void {
  if (typeof window === "undefined") return;
  const key = normalizeAddressKey(suggestion.address);
  const older = getRecentAddresses().filter(
    (item) => normalizeAddressKey(item.address) !== key,
  );
  try {
    window.localStorage.setItem(
      recentKey,
      JSON.stringify([suggestion, ...older].slice(0, 5)),
    );
  } catch {
    /* Recent searches are optional. */
  }
}

export function clearRecentAddresses(): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.removeItem(recentKey);
  } catch {
    /* Storage can be disabled. */
  }
}
