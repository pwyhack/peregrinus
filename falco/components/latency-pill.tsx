"use client";

import { useState } from "react";
import { Zap } from "lucide-react";
import type { ProviderSearchResult } from "@/lib/types";
import { cn } from "./ui";

export const WARMING_RETRIES = 2;

export type SearchMeta = {
  fromCache: boolean;
  stale: boolean;
  elapsedMs: number;
};

export type BackgroundState = {
  revalidating: boolean;
  warmingAttempt: number;
  error: string | null;
};

function Row({
  label,
  value,
  hit,
}: {
  label: string;
  value: string;
  hit?: boolean;
}) {
  return (
    <span className="flex items-baseline justify-between gap-3 py-0.5 text-[11px]">
      <span className="flex items-center gap-1.5 text-zinc-500">
        {label}
        {hit === undefined ? null : (
          <span
            className={cn(
              "rounded px-1 text-[10px]",
              hit ? "bg-emerald-50 text-emerald-700" : "bg-zinc-100 text-zinc-500",
            )}
          >
            {hit ? "cached" : "miss"}
          </span>
        )}
      </span>
      <span className="text-right font-mono tabular-nums text-slate-700">
        {value}
      </span>
    </span>
  );
}

/** The single header telemetry affordance; full breakdown on hover / click. */
export function LatencyPill({
  meta,
  result,
}: {
  meta: SearchMeta;
  result: ProviderSearchResult;
}) {
  const [pinned, setPinned] = useState(false);
  const { timings, location } = result;
  return (
    <span className="group relative inline-flex">
      <button
        type="button"
        aria-expanded={pinned}
        onClick={() => setPinned((p) => !p)}
        onBlur={() => setPinned(false)}
        aria-label={`Search took ${meta.elapsedMs} milliseconds — show details`}
        className="inline-flex h-7 items-center gap-1 rounded-full border border-zinc-200 px-2.5 font-mono text-xs font-medium tabular-nums text-slate-700 transition-colors hover:border-emerald-300 hover:text-emerald-700"
      >
        <Zap aria-hidden className="h-3 w-3 text-emerald-600" />
        {meta.elapsedMs} ms
      </button>
      <span
        role="tooltip"
        className={cn(
          "absolute right-0 top-full z-50 mt-2 w-72 rounded-lg border border-zinc-200 bg-white p-3 text-left font-sans shadow-xl shadow-slate-900/10",
          pinned ? "block" : "hidden group-hover:block",
        )}
      >
        <span className="flex items-baseline justify-between text-xs">
          <span className="font-semibold text-slate-900">Round trip</span>
          <span className="font-mono tabular-nums text-slate-900">
            {meta.elapsedMs} ms
          </span>
        </span>
        <span className="mt-0.5 block text-[11px] text-zinc-500">
          {meta.fromCache
            ? meta.stale
              ? "From browser cache (stale) · revalidating"
              : "From browser cache"
            : "Measured in this browser"}
        </span>
        <span className="mt-2 block border-t border-zinc-100 pt-1.5">
          <Row label="Server total" value={`${timings.total_ms} ms`} />
          <Row
            label="Geocode"
            value={`${timings.geocode_ms} ms`}
            hit={timings.cache_hits.geocode}
          />
          <Row
            label="Availability"
            value={`${timings.availability_ms} ms`}
            hit={timings.cache_hits.availability}
          />
          <Row
            label="Pricing"
            value={`${timings.pricing_ms} ms`}
            hit={timings.cache_hits.pricing}
          />
        </span>
        <span className="mt-1.5 block border-t border-zinc-100 pt-1.5">
          <span className="block py-0.5 text-[11px] font-medium text-slate-900">
            {result.matched_address}
          </span>
          <Row label="Census block" value={location.census_block_geoid ?? "—"} />
          <Row
            label="Lat / Lng"
            value={`${location.latitude.toFixed(5)}, ${location.longitude.toFixed(5)}`}
          />
        </span>
      </span>
    </span>
  );
}
