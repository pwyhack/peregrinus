"use client";

import type { ReactNode } from "react";
import { ChevronUp, GitCompareArrows, X } from "lucide-react";
import type { ProviderRow } from "@/lib/types";
import {
  formatMbps,
  formatPrice,
  formatPriceRange,
  formatServiceType,
} from "@/lib/format";
import { MAX_COMPARE } from "./results-table";
import { cn, ExternalAnchor, Monogram } from "./ui";

type Metric = {
  label: string;
  render: (row: ProviderRow) => ReactNode;
  // Returns a comparable score; the highest wins. null = not comparable.
  score?: (row: ProviderRow) => number | null;
};

const fees = (row: ProviderRow) =>
  `${row.equipmentFeeUsd === null ? "—" : formatPrice(row.equipmentFeeUsd)} / ${
    row.installFeeUsd === null ? "—" : formatPrice(row.installFeeUsd)
  }`;

const METRICS: Metric[] = [
  {
    label: "Monthly price",
    render: (r) => formatPriceRange(r.lowestPriceUsd, r.highestPriceUsd),
    score: (r) => (r.lowestPriceUsd === null ? null : -r.lowestPriceUsd),
  },
  {
    label: "Max download",
    render: (r) => formatMbps(r.maxDownstreamMbps),
    score: (r) => r.maxDownstreamMbps,
  },
  {
    label: "Max upload",
    render: (r) => formatMbps(r.maxUpstreamMbps),
    score: (r) => r.maxUpstreamMbps,
  },
  {
    label: "Confidence",
    render: (r) => `${Math.round(r.confidenceScore)}%`,
    score: (r) => r.confidenceScore,
  },
  { label: "Service type", render: (r) => formatServiceType(r.serviceType) },
  { label: "Data cap", render: (r) => r.dataCapSummary },
  { label: "Equipment / install", render: fees },
  { label: "Contract", render: (r) => r.contractSummary },
  {
    label: "Checkout",
    render: (r) =>
      r.checkoutUrl ? (
        <ExternalAnchor
          href={r.checkoutUrl}
          className="font-semibold text-emerald-700 hover:underline"
        >
          Check address
        </ExternalAnchor>
      ) : (
        <span className="text-zinc-400">—</span>
      ),
  },
];

function winners(rows: ProviderRow[], score: Metric["score"]): Set<string> {
  if (!score || rows.length < 2) return new Set();
  const scored = rows
    .map((row) => [row.id, score(row)] as const)
    .filter((entry): entry is readonly [string, number] => entry[1] !== null);
  if (scored.length < 2) return new Set();
  const best = Math.max(...scored.map(([, s]) => s));
  if (scored.every(([, s]) => s === best)) return new Set();
  return new Set(scored.filter(([, s]) => s === best).map(([id]) => id));
}

export function CompareDrawer({
  rows,
  onRemove,
  onClear,
  expanded,
  onExpandedChange,
}: {
  rows: ProviderRow[];
  onRemove: (id: string) => void;
  onClear: () => void;
  expanded: boolean;
  onExpandedChange: (expanded: boolean) => void;
}) {
  if (rows.length === 0) return null;
  const ready = rows.length >= 2;
  const showGrid = ready && expanded;

  return (
    <aside
      aria-label="Compare providers"
      className="pg-slide-down fixed inset-x-0 bottom-0 z-40 border-t border-zinc-200 bg-white/95 shadow-[0_-12px_32px_-16px_rgba(15,23,42,0.25)] backdrop-blur"
    >
      <div className="flex w-full flex-wrap items-center gap-2 px-4 py-2.5 sm:px-6">
        <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-slate-900">
          <GitCompareArrows aria-hidden className="h-4 w-4" />
          Compare
          <span className="tabular-nums text-zinc-500">
            {rows.length}/{MAX_COMPARE}
          </span>
        </span>
        <ul className="flex min-w-0 flex-1 flex-wrap items-center gap-1.5">
          {rows.map((row) => (
            <li
              key={row.id}
              className="inline-flex items-center gap-1.5 rounded-md border border-zinc-200 bg-white py-0.5 pl-1 pr-0.5 text-xs font-medium text-slate-900"
            >
              <Monogram name={row.providerName} size="sm" />
              <span className="max-w-40 truncate">{row.providerName}</span>
              <button
                type="button"
                aria-label={`Remove ${row.providerName} from compare`}
                onClick={() => onRemove(row.id)}
                className="inline-flex h-5 w-5 items-center justify-center rounded text-zinc-400 hover:bg-zinc-100 hover:text-slate-900"
              >
                <X aria-hidden className="h-3 w-3" />
              </button>
            </li>
          ))}
          {!ready ? (
            <li className="text-xs text-zinc-500">
              Select another provider to compare side by side
            </li>
          ) : null}
        </ul>
        <button
          type="button"
          onClick={onClear}
          className="h-8 rounded-md px-2 text-xs font-medium text-zinc-600 hover:bg-zinc-100 hover:text-slate-900"
        >
          Clear
        </button>
        <button
          type="button"
          disabled={!ready}
          aria-expanded={showGrid}
          onClick={() => onExpandedChange(!expanded)}
          className="inline-flex h-8 items-center gap-1 rounded-md bg-emerald-600 px-3 text-xs font-semibold text-white hover:bg-emerald-700 disabled:bg-zinc-300"
        >
          {showGrid ? "Hide" : "Compare"}
          <ChevronUp
            aria-hidden
            className={cn("h-3.5 w-3.5 transition-transform", showGrid && "rotate-180")}
          />
        </button>
      </div>
      {showGrid ? (
        <div className="max-h-[45vh] overflow-auto border-t border-zinc-100 px-4 pb-3 sm:px-6">
          <table className="w-full min-w-[560px] table-fixed border-separate border-spacing-0 text-sm">
            <thead>
              <tr>
                <th className="w-36 py-2 text-left text-[11px] font-semibold uppercase tracking-wide text-zinc-500">
                  <span className="sr-only">Metric</span>
                </th>
                {rows.map((row) => (
                  <th
                    key={row.id}
                    scope="col"
                    className="py-2 pr-3 text-left text-sm font-semibold text-slate-900"
                  >
                    <span className="flex items-center gap-2">
                      <Monogram name={row.providerName} size="sm" />
                      <span className="truncate">{row.providerName}</span>
                    </span>
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {METRICS.map((metric) => {
                const best = winners(rows, metric.score);
                return (
                  <tr key={metric.label}>
                    <th
                      scope="row"
                      className="border-t border-zinc-100 py-1.5 pr-3 text-left text-xs font-medium text-zinc-500"
                    >
                      {metric.label}
                    </th>
                    {rows.map((row) => (
                      <td
                        key={row.id}
                        className={cn(
                          "border-t border-zinc-100 py-1.5 pr-3 text-xs tabular-nums",
                          best.has(row.id)
                            ? "font-semibold text-emerald-700"
                            : "text-slate-800",
                        )}
                      >
                        {metric.render(row)}
                      </td>
                    ))}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      ) : null}
    </aside>
  );
}
