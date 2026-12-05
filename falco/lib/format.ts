import type {
  Availability,
  ConfidenceTier,
  FilterState,
  InternetPlan,
  PriceBasis,
  ProviderEvidence,
  ProviderRow,
  ProviderSearchResult,
  ServiceType,
  SpeedBasis,
} from "./types";

export const DEFAULT_FILTERS: FilterState = {
  serviceTypes: [],
  minConfidence: 0,
  noContractOnly: false,
  unlimitedDataOnly: false,
  gigabitOnly: false,
  query: "",
  sort: "recommended",
};

const usd = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
  minimumFractionDigits: 0,
  maximumFractionDigits: 2,
});
const speed = new Intl.NumberFormat("en-US", { maximumFractionDigits: 3 });

export function formatPrice(value: number | null): string {
  return value === null ? "—" : usd.format(value);
}

export function formatPriceRange(
  min: number | null,
  max: number | null,
): string {
  const known = min ?? max;
  if (known === null) return "Check provider";
  if (min === null || max === null || min === max)
    return `${formatPrice(known)}/mo`;
  return `${formatPrice(min)} – ${formatPrice(max)}/mo`;
}

export function formatMbps(value: number | null): string {
  if (value === null) return "—";
  return value >= 1000
    ? `${speed.format(value / 1000)} Gbps`
    : `${speed.format(value)} Mbps`;
}

export function formatSpeedRange(
  min: number | null,
  max: number | null,
): string {
  if (min === null || max === null || min === max)
    return formatMbps(min ?? max);
  return `${formatMbps(min)} – ${formatMbps(max)}`;
}

export function isSymmetrical(down: number | null, up: number | null): boolean {
  return (
    down !== null &&
    up !== null &&
    down >= 100 &&
    Math.abs(down - up) / down <= 0.1
  );
}

const serviceLabels: Record<ServiceType, string> = {
  fiber: "Fiber",
  cable: "Cable",
  fixed_wireless: "Fixed wireless",
  satellite: "Satellite",
  dsl: "DSL",
  unknown: "Unknown",
};
const confidenceLabels: Record<ConfidenceTier, string> = {
  checkout_confirmed: "Checkout confirmed",
  fcc_location_derived: "FCC location",
  fcc_block_likely: "FCC block likely",
  public_pricing_only: "Public pricing only",
  unknown: "Unverified",
};
const speedLabels: Record<SpeedBasis, string> = {
  provider_checkout: "Provider checkout",
  reported_maximum: "Reported maximum",
  public_plan: "Public plan",
  fcc_served_minimum: "FCC served floor",
  fcc_underserved_minimum: "FCC underserved floor",
  unknown: "Unknown",
};
const priceLabels: Record<PriceBasis, string> = {
  checkout_quote: "Checkout quote",
  live_public_scrape: "Live public pricing",
  public_catalog: "Public catalog",
  unknown: "Unknown",
};

export function formatServiceType(serviceType: ServiceType): string {
  return serviceLabels[serviceType];
}
export function formatConfidenceTier(tier: ConfidenceTier): string {
  return confidenceLabels[tier];
}
export function formatSpeedBasis(basis: SpeedBasis): string {
  return speedLabels[basis];
}
export function formatPriceBasis(basis: PriceBasis): string {
  return priceLabels[basis];
}

export function formatEvidenceSummary(evidence: ProviderEvidence): string {
  const parts: string[] = [];
  if (evidence.served_bsls !== null && evidence.total_bsls !== null) {
    parts.push(`${evidence.served_bsls}/${evidence.total_bsls} BSLs served`);
  }
  if (evidence.block_geoid) parts.push(`Block ${evidence.block_geoid}`);
  return parts.join(" · ") || evidence.source;
}

function bounds(values: (number | null)[]): [number | null, number | null] {
  const known = values.filter((value): value is number => value !== null);
  return known.length ? [Math.min(...known), Math.max(...known)] : [null, null];
}

export function formatDataCap(plans: InternetPlan[]): string {
  const [min, max] = bounds(plans.map((plan) => plan.data_cap_gb));
  const unlimited = plans.some((plan) => plan.unlimited_data === true);
  if (min === null) return unlimited ? "Unlimited" : "Check provider";
  const caps = min === max ? `${min} GB` : `${min} – ${max} GB`;
  return unlimited ? `${caps} or unlimited` : caps;
}

export function formatContract(plans: InternetPlan[]): string {
  const required = plans.some((plan) => plan.contract_required === true);
  const optional = plans.some((plan) => plan.contract_required === false);
  if (required && optional) return "Varies by plan";
  if (required) return "Contract required";
  return optional ? "No contract" : "Check provider";
}

export function formatRelativeTime(unixSeconds: number | null): string {
  if (unixSeconds === null) return "—";
  const seconds = Math.max(0, Math.floor(Date.now() / 1000) - unixSeconds);
  if (seconds < 60) return "Just now";
  if (seconds < 3600) return `${Math.floor(seconds / 60)} min ago`;
  if (seconds < 86400) return `${Math.floor(seconds / 3600)} hr ago`;
  const days = Math.floor(seconds / 86400);
  return `${days} ${days === 1 ? "day" : "days"} ago`;
}

// Unknown prices and speeds belong at the end in either sort direction.
function compareKnown(
  left: number | null,
  right: number | null,
  descending = false,
): number {
  if (left === right) return 0;
  if (left === null) return 1;
  if (right === null) return -1;
  return descending ? right - left : left - right;
}

const availabilityRank: Record<Availability, number> = {
  confirmed: 0,
  likely: 1,
  unknown: 2,
};
const serviceRank: Record<ServiceType, number> = {
  fiber: 0,
  cable: 0,
  fixed_wireless: 1,
  dsl: 1,
  unknown: 1,
  satellite: 2,
};

function recommended(a: ProviderRow, b: ProviderRow): number {
  return (
    availabilityRank[a.availability] - availabilityRank[b.availability] ||
    b.confidenceScore - a.confidenceScore ||
    serviceRank[a.serviceType] - serviceRank[b.serviceType] ||
    compareKnown(a.lowestPriceUsd, b.lowestPriceUsd) ||
    compareKnown(a.maxDownstreamMbps, b.maxDownstreamMbps, true) ||
    a.providerName.localeCompare(b.providerName, "en")
  );
}

export function buildProviderRows(result: ProviderSearchResult): ProviderRow[] {
  return result.providers
    .map((provider): ProviderRow => {
      const plans = [...provider.plans].sort(
        (a, b) =>
          compareKnown(a.monthly_price_usd, b.monthly_price_usd) ||
          compareKnown(a.downstream_mbps, b.downstream_mbps, true) ||
          a.name.localeCompare(b.name, "en"),
      );
      const [lowestPriceUsd, highestPriceUsd] = bounds(
        plans.map((p) => p.monthly_price_usd),
      );
      const [minDownstreamMbps, maxDownstreamMbps] = bounds(
        plans.map((p) => p.downstream_mbps),
      );
      const [, maxUpstreamMbps] = bounds(plans.map((p) => p.upstream_mbps));
      const fastest = plans.find(
        (p) =>
          p.downstream_mbps !== null && p.downstream_mbps === maxDownstreamMbps,
      );
      return {
        id: `${provider.service_type}:${provider.name}`,
        providerName: provider.name,
        serviceType: provider.service_type,
        availability: provider.availability,
        confidenceTier: provider.confidence_tier,
        confidenceScore: provider.availability_confidence,
        availabilityEvidence: provider.availability_evidence,
        evidence: provider.evidence,
        headline: provider.headline,
        checkoutUrl: provider.checkout_url,
        sourceLabel: provider.source.label,
        sourceUrl: provider.source.url,
        badges: provider.badges,
        notes: provider.notes,
        plans,
        lowestPriceUsd,
        highestPriceUsd,
        hasLivePrice: plans.some(
          (p) =>
            p.monthly_price_usd !== null &&
            (p.price_basis === "checkout_quote" ||
              p.price_basis === "live_public_scrape"),
        ),
        primaryPriceBasis:
          lowestPriceUsd === null ? "unknown" : plans[0].price_basis,
        minDownstreamMbps,
        maxDownstreamMbps,
        maxUpstreamMbps,
        bestSpeedBasis: fastest?.speed_basis ?? "unknown",
        symmetrical: plans.some((p) =>
          isSymmetrical(p.downstream_mbps, p.upstream_mbps),
        ),
        equipmentFeeUsd: bounds(plans.map((p) => p.equipment_fee_usd))[0],
        installFeeUsd: bounds(plans.map((p) => p.install_fee_usd))[0],
        hasUnlimitedData: plans.some((p) => p.unlimited_data === true),
        hasNoContract: plans.some((p) => p.contract_required === false),
        dataCapSummary: formatDataCap(plans),
        contractSummary: formatContract(plans),
      };
    })
    .sort(recommended);
}

export function filterAndSortRows(
  rows: ProviderRow[],
  filters: FilterState,
): ProviderRow[] {
  const query = filters.query.trim().toLowerCase();
  const filtered = rows.filter(
    (row) =>
      (filters.serviceTypes.length === 0 ||
        filters.serviceTypes.includes(row.serviceType)) &&
      row.confidenceScore >= filters.minConfidence &&
      (!filters.noContractOnly || row.hasNoContract) &&
      (!filters.unlimitedDataOnly || row.hasUnlimitedData) &&
      (!filters.gigabitOnly || (row.maxDownstreamMbps ?? 0) >= 1000) &&
      (!query ||
        row.providerName.toLowerCase().includes(query) ||
        formatServiceType(row.serviceType).toLowerCase().includes(query) ||
        row.plans.some((p) => p.name.toLowerCase().includes(query))),
  );
  return filtered.sort((a, b) => {
    switch (filters.sort) {
      case "price_asc":
        return (
          compareKnown(a.lowestPriceUsd, b.lowestPriceUsd) || recommended(a, b)
        );
      case "download_desc":
        return (
          compareKnown(a.maxDownstreamMbps, b.maxDownstreamMbps, true) ||
          recommended(a, b)
        );
      case "upload_desc":
        return (
          compareKnown(a.maxUpstreamMbps, b.maxUpstreamMbps, true) ||
          recommended(a, b)
        );
      case "confidence_desc":
        return b.confidenceScore - a.confidenceScore || recommended(a, b);
      case "recommended":
        return recommended(a, b);
    }
  });
}

export function countByServiceType(
  rows: ProviderRow[],
): Record<ServiceType, number> {
  const counts = {
    fiber: 0,
    cable: 0,
    fixed_wireless: 0,
    satellite: 0,
    dsl: 0,
    unknown: 0,
  };
  for (const row of rows) counts[row.serviceType]++;
  return counts;
}
