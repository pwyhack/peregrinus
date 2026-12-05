import { ChevronDown, TriangleAlert } from "lucide-react";
import type { ProviderSearchResult } from "@/lib/types";

const SOURCES: { name: string; body: string }[] = [
  {
    name: "FCC Broadband Data Collection (block level)",
    body: "Providers self-report which broadband-serviceable locations they serve. We match your Census block and show how many homes in it each provider serves. Speeds marked “FCC min” are reporting thresholds, not plan speeds.",
  },
  {
    name: "BroadbandMap location data",
    body: "When available, address-level records and maximum advertised speeds replace block-level estimates and raise confidence.",
  },
  {
    name: "Broadband nutrition labels",
    body: "Plan prices, fees, data caps and contract terms transcribed from providers’ FCC-mandated broadband labels. Regional pricing can differ.",
  },
  {
    name: "Live pricing pages",
    body: "Public pricing pages fetched in the background. Prices marked “Live” were observed directly; while they load the table updates in place.",
  },
];

const pricingStatus = {
  ready: "Complete",
  warming: "Still collecting live prices",
  partial: "Partial — some sources failed",
} as const;

function Fact({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-baseline justify-between gap-4 border-b border-zinc-100 py-1.5 text-xs last:border-0">
      <dt className="text-zinc-500">{label}</dt>
      <dd className="text-right font-mono tabular-nums text-slate-700">{value}</dd>
    </div>
  );
}

export function Methodology({ result }: { result: ProviderSearchResult }) {
  const { location, summary, timings } = result;
  const cache = (hit: boolean) => (hit ? "cached" : "fresh");
  return (
    <details className="group border-t border-zinc-200">
      <summary className="flex cursor-pointer list-none items-center gap-2 py-3 text-xs font-medium text-zinc-500 hover:text-slate-900 [&::-webkit-details-marker]:hidden">
        Sources &amp; methodology
        {result.caveats.length > 0 ? (
          <span className="tabular-nums text-amber-700">
            · {result.caveats.length}{" "}
            {result.caveats.length === 1 ? "caveat" : "caveats"}
          </span>
        ) : null}
        <ChevronDown
          aria-hidden
          className="h-3.5 w-3.5 transition-transform group-open:rotate-180"
        />
      </summary>
      <div className="grid gap-8 pb-6 pt-1 lg:grid-cols-3">
        <section>
          <h2 className="text-xs font-semibold text-slate-900">This search</h2>
          <dl className="mt-2">
            <Fact label="Matched address" value={result.matched_address} />
            <Fact label="Census block" value={location.census_block_geoid ?? "—"} />
            <Fact
              label="Lat / Lng"
              value={`${location.latitude.toFixed(5)}, ${location.longitude.toFixed(5)}`}
            />
            <Fact
              label="Pricing"
              value={`${pricingStatus[summary.pricing_status]} · ${summary.pricing_observation_count} obs / ${summary.pricing_source_count} sources${
                summary.pricing_source_failure_count > 0
                  ? ` · ${summary.pricing_source_failure_count} failed`
                  : ""
              }`}
            />
            <Fact
              label="Server time"
              value={`${timings.total_ms} ms (geocode ${timings.geocode_ms} · availability ${timings.availability_ms} · pricing ${timings.pricing_ms})`}
            />
            <Fact
              label="Cache"
              value={`geocode ${cache(timings.cache_hits.geocode)} · availability ${cache(timings.cache_hits.availability)} · pricing ${cache(timings.cache_hits.pricing)}`}
            />
          </dl>
        </section>
        <section>
          <h2 className="text-xs font-semibold text-slate-900">Caveats</h2>
          {result.caveats.length > 0 ? (
            <ul className="mt-2 space-y-2">
              {result.caveats.map((caveat) => (
                <li key={caveat} className="flex gap-2 text-xs leading-relaxed text-slate-700">
                  <TriangleAlert
                    aria-hidden
                    className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-600"
                  />
                  {caveat}
                </li>
              ))}
            </ul>
          ) : (
            <p className="mt-2 text-xs text-zinc-500">No caveats reported.</p>
          )}
        </section>
        <section>
          <h2 className="text-xs font-semibold text-slate-900">
            How InstantInternetSearch sources data
          </h2>
          <dl className="mt-2 space-y-2.5">
            {SOURCES.map((source) => (
              <div key={source.name}>
                <dt className="text-xs font-medium text-slate-900">{source.name}</dt>
                <dd className="text-xs leading-relaxed text-zinc-600">{source.body}</dd>
              </div>
            ))}
          </dl>
          <p className="mt-3 text-xs text-zinc-500">
            Provider checkout is always the source of truth for exact-address
            eligibility, taxes and promotional terms.
          </p>
        </section>
      </div>
    </details>
  );
}
