"use client";

import type { ReactNode } from "react";
import { ChevronDown } from "lucide-react";
import type {
  FilterState,
  SearchSummary,
  ServiceType,
  SortField,
} from "@/lib/types";
import {
  DEFAULT_FILTERS,
  formatMbps,
  formatPrice,
  formatServiceType,
} from "@/lib/format";
import { cn } from "./ui";

const SERVICE_ORDER: ServiceType[] = [
  "fiber",
  "cable",
  "fixed_wireless",
  "dsl",
  "satellite",
  "unknown",
];

const SORT_OPTIONS: { value: SortField; label: string }[] = [
  { value: "recommended", label: "Best match" },
  { value: "price_asc", label: "Lowest price" },
  { value: "download_desc", label: "Fastest down" },
  { value: "upload_desc", label: "Fastest up" },
];

export function hasActiveFilters(filters: FilterState): boolean {
  return (
    filters.serviceTypes.length > 0 ||
    filters.minConfidence > 0 ||
    filters.noContractOnly ||
    filters.unlimitedDataOnly ||
    filters.gigabitOnly ||
    filters.query.trim() !== ""
  );
}

function Toggle({
  active,
  onClick,
  children,
}: {
  active: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      aria-pressed={active}
      onClick={onClick}
      className={cn(
        "inline-flex h-7 shrink-0 items-center gap-1 whitespace-nowrap rounded-full border px-2.5 text-xs font-medium tabular-nums transition-colors",
        active
          ? "border-emerald-200 bg-emerald-50 text-emerald-700"
          : "border-transparent text-zinc-600 hover:bg-zinc-100 hover:text-slate-900",
      )}
    >
      {children}
    </button>
  );
}

function Sentence({
  summary,
  address,
  shown,
  total,
}: {
  summary: SearchSummary;
  address: string;
  shown: number;
  total: number;
}) {
  const sep = <span className="text-zinc-300"> · </span>;
  return (
    <p
      className="min-w-0 text-sm text-zinc-600"
      aria-live="polite"
      title={address}
    >
      <strong className="font-semibold tabular-nums text-slate-950">
        {shown === total ? total : `${shown} of ${total}`}{" "}
        {total === 1 ? "provider" : "providers"}
      </strong>
      {summary.cheapest_monthly_price_usd !== null ? (
        <>
          {sep}from{" "}
          <strong className="font-semibold tabular-nums text-slate-950">
            {formatPrice(summary.cheapest_monthly_price_usd)}/mo
          </strong>
        </>
      ) : null}
      {summary.fastest_downstream_mbps !== null ? (
        <>
          {sep}up to{" "}
          <strong className="font-semibold tabular-nums text-slate-950">
            {formatMbps(summary.fastest_downstream_mbps)}
          </strong>
        </>
      ) : null}
      {summary.fiber_available ? (
        <>
          {sep}
          <strong className="font-semibold text-emerald-600">
            Fiber
          </strong>
        </>
      ) : null}
    </p>
  );
}

/** One unboxed bar: high-signal summary sentence + the few filters that matter. */
export function FilterToolbar({
  filters,
  onChange,
  counts,
  total,
  shown,
  summary,
  address,
}: {
  filters: FilterState;
  onChange: (next: FilterState) => void;
  counts: Record<ServiceType, number>;
  total: number;
  shown: number;
  summary: SearchSummary;
  address: string;
}) {
  const set = (patch: Partial<FilterState>) => onChange({ ...filters, ...patch });
  const selected = filters.serviceTypes.length === 1 ? filters.serviceTypes[0] : null;
  const types = SERVICE_ORDER.filter((type) => counts[type] > 0);

  return (
    <div className="flex flex-wrap items-center gap-x-6 gap-y-2 border-b border-zinc-200 pb-3">
      <Sentence summary={summary} address={address} shown={shown} total={total} />

      <div className="ml-auto -my-1 flex max-w-full flex-wrap items-center gap-1 px-0.5 py-1">
        {types.length > 1 ? (
          <>
            <Toggle
              active={filters.serviceTypes.length === 0}
              onClick={() => set({ serviceTypes: [] })}
            >
              All <span className="opacity-60">{total}</span>
            </Toggle>
            {types.map((type) => (
              <Toggle
                key={type}
                active={selected === type}
                onClick={() =>
                  set({ serviceTypes: selected === type ? [] : [type] })
                }
              >
                {formatServiceType(type)}{" "}
                <span className="opacity-60">{counts[type]}</span>
              </Toggle>
            ))}
            <span aria-hidden className="mx-1.5 h-4 w-px shrink-0 bg-zinc-200" />
          </>
        ) : null}
        <Toggle
          active={filters.noContractOnly}
          onClick={() => set({ noContractOnly: !filters.noContractOnly })}
        >
          No contract
        </Toggle>
        <Toggle
          active={filters.unlimitedDataOnly}
          onClick={() => set({ unlimitedDataOnly: !filters.unlimitedDataOnly })}
        >
          Unlimited
        </Toggle>
        {hasActiveFilters(filters) ? (
          <button
            type="button"
            onClick={() => onChange({ ...DEFAULT_FILTERS, sort: filters.sort })}
            className="h-7 shrink-0 px-1.5 text-xs font-medium text-zinc-500 underline-offset-2 hover:text-slate-900 hover:underline"
          >
            Clear
          </button>
        ) : null}
        <span aria-hidden className="mx-1.5 h-4 w-px shrink-0 bg-zinc-200" />
        <label className="relative inline-flex shrink-0 items-center">
          <span className="sr-only">Sort by</span>
          <select
            value={filters.sort}
            onChange={(event) => set({ sort: event.target.value as SortField })}
            className="h-7 cursor-pointer appearance-none rounded-full bg-transparent pl-2.5 pr-6 text-xs font-medium text-slate-900 outline-none hover:bg-zinc-100 focus-visible:ring-2 focus-visible:ring-emerald-500/30"
          >
            {SORT_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
          <ChevronDown
            aria-hidden
            className="pointer-events-none absolute right-2 h-3.5 w-3.5 text-zinc-400"
          />
        </label>
      </div>
    </div>
  );
}
