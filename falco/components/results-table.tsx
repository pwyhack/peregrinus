"use client";

import { Fragment, type MouseEvent } from "react";
import { ChevronDown, SearchX } from "lucide-react";
import type { ConfidenceTier, ProviderRow } from "@/lib/types";
import {
  formatMbps,
  formatPrice,
  formatPriceRange,
  formatServiceType,
} from "@/lib/format";
import { PlanDrawer } from "./plan-drawer";
import {
  availabilityDot,
  availabilityLabel,
  cn,
  ExternalAnchor,
  isFccFloor,
} from "./ui";

export const MAX_COMPARE = 3;

type Props = {
  rows: ProviderRow[];
  expanded: ReadonlySet<string>;
  onToggleExpand: (id: string) => void;
  compare: readonly string[];
  onToggleCompare: (id: string) => void;
  onClearFilters: () => void;
  filtered: boolean;
};

const stop = (event: MouseEvent) => event.stopPropagation();
const count = new Intl.NumberFormat("en-US");

/* ---------- cell content ---------- */

function ProviderCell({ row }: { row: ProviderRow }) {
  return (
    <div className="min-w-0">
      <p className="truncate font-semibold text-slate-950">{row.providerName}</p>
      <p className="mt-0.5 flex items-center gap-1.5 text-xs">
        <span
          className={
            row.serviceType === "fiber"
              ? "font-medium text-emerald-600"
              : "text-zinc-500"
          }
        >
          {formatServiceType(row.serviceType)}
        </span>
        {row.symmetrical ? (
          <span
            className="rounded bg-emerald-50 px-1 text-[10px] font-medium text-emerald-700"
            title="Upload matches download"
          >
            Symmetrical
          </span>
        ) : null}
      </p>
    </div>
  );
}

function PriceCell({ row }: { row: ProviderRow }) {
  const priced = row.lowestPriceUsd !== null;
  const hasRange =
    row.lowestPriceUsd !== null &&
    row.highestPriceUsd !== null &&
    row.lowestPriceUsd !== row.highestPriceUsd;
  const priceLabel = !priced
    ? "Check provider"
    : hasRange
      ? `From ${formatPrice(row.lowestPriceUsd)}/mo`
      : `${formatPrice(row.lowestPriceUsd)}/mo`;
  return (
    <>
      <p
        title={
          hasRange
            ? formatPriceRange(row.lowestPriceUsd, row.highestPriceUsd)
            : undefined
        }
        className={cn(
          "whitespace-nowrap tabular-nums",
          priced ? "text-base font-semibold text-slate-950" : "text-sm text-zinc-400",
        )}
      >
        {priceLabel}
      </p>
      {row.plans.length > 0 ? (
        <p className="mt-0.5 flex items-center gap-1.5 text-xs text-zinc-500">
          {row.plans.length} {row.plans.length === 1 ? "plan" : "plans"}
          {row.hasLivePrice ? (
            <span
              className="inline-flex items-center gap-1 font-medium text-emerald-600"
              title="Price observed live from the provider"
            >
              <span aria-hidden className="h-1.5 w-1.5 rounded-full bg-emerald-500" />
              Live
            </span>
          ) : null}
        </p>
      ) : null}
    </>
  );
}

function SpeedCell({ row }: { row: ProviderRow }) {
  const floor = isFccFloor(row.bestSpeedBasis);
  return (
    <>
      <p className="whitespace-nowrap text-base font-semibold tabular-nums text-slate-950">
        {floor && row.maxDownstreamMbps !== null ? "≥ " : ""}
        {formatMbps(row.maxDownstreamMbps)}
      </p>
      <p className="mt-0.5 flex items-center gap-1.5 whitespace-nowrap text-xs tabular-nums text-zinc-500">
        {row.maxUpstreamMbps !== null ? (
          <span>↑ {formatMbps(row.maxUpstreamMbps)}</span>
        ) : null}
        {floor ? (
          <span
            className="font-medium text-amber-700"
            title="FCC reporting minimum for this block, not an advertised plan speed"
          >
            FCC min
          </span>
        ) : null}
      </p>
    </>
  );
}

const tierDetail: Record<ConfidenceTier, string | null> = {
  checkout_confirmed: "Provider checkout",
  fcc_location_derived: "FCC address data",
  fcc_block_likely: "FCC block data",
  public_pricing_only: "Pricing only",
  unknown: null,
};

function CoverageCell({ row }: { row: ProviderRow }) {
  const { evidence } = row;
  const label =
    row.availability === "likely"
      ? `Likely · ${Math.round(row.confidenceScore)}%`
      : availabilityLabel[row.availability];
  const detail =
    evidence.served_bsls !== null && evidence.total_bsls !== null
      ? evidence.served_bsls === 0 && evidence.total_bsls > 0
        ? `0 of ${count.format(evidence.total_bsls)} homes served`
        : `${count.format(evidence.served_bsls)} of ${count.format(evidence.total_bsls)} homes in block`
      : tierDetail[row.confidenceTier];
  return (
    <div
      title={[
        row.availabilityEvidence,
        evidence.block_geoid ? `Census block ${evidence.block_geoid}` : null,
        `${Math.round(row.confidenceScore)}% confidence`,
      ]
        .filter(Boolean)
        .join(" · ")}
    >
      <p className="flex items-center gap-1.5 whitespace-nowrap text-sm font-medium text-slate-900">
        <span
          aria-hidden
          className={cn("h-2 w-2 shrink-0 rounded-full", availabilityDot[row.availability])}
        />
        {label}
      </p>
      {detail ? (
        <p className="mt-0.5 pl-3.5 text-xs md:whitespace-nowrap tabular-nums text-zinc-500">
          {detail}
        </p>
      ) : null}
    </div>
  );
}

function feeLine(row: ProviderRow): string | null {
  const fee = (usd: number) => (usd === 0 ? "$0" : formatPrice(usd));
  const parts: string[] = [];
  if (row.installFeeUsd !== null) parts.push(`${fee(row.installFeeUsd)} install`);
  if (row.equipmentFeeUsd !== null)
    parts.push(
      row.equipmentFeeUsd === 0
        ? "$0 equip"
        : `${fee(row.equipmentFeeUsd)}/mo equip`,
    );
  return parts.length ? parts.join(" · ") : null;
}

function TermsCell({ row }: { row: ProviderRow }) {
  const terms = [row.dataCapSummary, row.contractSummary].filter(
    (part) => part !== "Check provider",
  );
  const best =
    row.dataCapSummary === "Unlimited" && row.contractSummary === "No contract";
  const fees = feeLine(row);
  return (
    <>
      <p
        className={cn(
          "text-sm md:whitespace-nowrap",
          terms.length === 0
            ? "text-zinc-400"
            : best
              ? "font-medium text-emerald-700"
              : "font-medium text-slate-800",
        )}
      >
        {terms.length ? terms.join(" · ") : "Check provider"}
      </p>
      {fees ? (
        <p className="mt-0.5 text-xs tabular-nums text-zinc-500 md:whitespace-nowrap">
          {fees}
        </p>
      ) : null}
    </>
  );
}

/* ---------- controls ---------- */

function CompareBox({
  row,
  compare,
  onToggleCompare,
}: Pick<Props, "compare" | "onToggleCompare"> & { row: ProviderRow }) {
  const checked = compare.includes(row.id);
  const full = !checked && compare.length >= MAX_COMPARE;
  return (
    <label
      onClick={stop}
      className={cn(
        "inline-flex h-8 w-6 shrink-0 items-center justify-center rounded",
        full ? "cursor-not-allowed" : "cursor-pointer",
      )}
      title={full ? `Compare up to ${MAX_COMPARE} providers` : "Compare"}
    >
      <input
        type="checkbox"
        checked={checked}
        disabled={full}
        onChange={() => onToggleCompare(row.id)}
        aria-label={`Compare ${row.providerName}`}
        className="h-3.5 w-3.5 cursor-[inherit] rounded border-zinc-300 accent-emerald-600"
      />
    </label>
  );
}

function PlansButton({
  row,
  open,
  onToggle,
}: {
  row: ProviderRow;
  open: boolean;
  onToggle: () => void;
}) {
  return (
    <button
      type="button"
      aria-expanded={open}
      onClick={(event) => {
        event.stopPropagation();
        onToggle();
      }}
      className={cn(
        "inline-flex h-8 items-center gap-1 whitespace-nowrap rounded-md px-2 text-xs font-medium tabular-nums transition-colors",
        open
          ? "bg-zinc-100 text-slate-900"
          : "text-zinc-600 hover:bg-zinc-100 hover:text-slate-900",
      )}
    >
      {row.plans.length > 0 ? `Plans (${row.plans.length})` : "Details"}
      <ChevronDown
        aria-hidden
        className={cn("h-3.5 w-3.5 transition-transform", open && "rotate-180")}
      />
    </button>
  );
}

function CheckoutLink({ row }: { row: ProviderRow }) {
  const highConfidence =
    row.availability !== "unknown" && row.confidenceScore >= 80;
  if (row.checkoutUrl)
    return (
      <ExternalAnchor
        href={row.checkoutUrl}
        onClick={stop}
        className={cn(
          "h-8 gap-1 whitespace-nowrap rounded-md px-3 text-xs font-semibold transition-colors",
          highConfidence
            ? "bg-emerald-600 text-white hover:bg-emerald-700"
            : "border border-zinc-200 bg-white text-slate-700 hover:border-emerald-300 hover:bg-emerald-50 hover:text-emerald-700",
        )}
      >
        Check address
      </ExternalAnchor>
    );
  if (row.sourceUrl)
    return (
      <ExternalAnchor
        href={row.sourceUrl}
        onClick={stop}
        className="h-8 whitespace-nowrap px-2 text-xs font-medium text-zinc-600 hover:text-slate-900 hover:underline"
      >
        Source
      </ExternalAnchor>
    );
  return null;
}

function EmptyState({
  filtered,
  onClearFilters,
}: Pick<Props, "filtered" | "onClearFilters">) {
  return (
    <div className="flex flex-col items-center gap-2 px-6 py-16 text-center">
      <SearchX aria-hidden className="h-6 w-6 text-zinc-400" />
      <p className="text-sm font-medium text-slate-900">
        {filtered
          ? "No providers match these filters"
          : "No providers reported at this address"}
      </p>
      <p className="max-w-md text-xs text-zinc-500">
        {filtered
          ? "Loosen a filter to see every provider we found."
          : "FCC data lists no residential broadband providers for this Census block. Try a nearby address or check providers directly."}
      </p>
      {filtered ? (
        <button
          type="button"
          onClick={onClearFilters}
          className="mt-1 h-8 rounded-md bg-emerald-600 px-3 text-xs font-semibold text-white hover:bg-emerald-700"
        >
          Clear filters
        </button>
      ) : null}
    </div>
  );
}

/* ---------- table ---------- */

export function ResultsTable(props: Props) {
  const { rows, expanded, onToggleExpand } = props;
  if (rows.length === 0)
    return (
      <EmptyState
        filtered={props.filtered}
        onClearFilters={props.onClearFilters}
      />
    );

  const th =
    "sticky top-0 z-20 lg:top-(--header-h) whitespace-nowrap border-b border-zinc-200 bg-white/95 px-3 py-2.5 text-left text-xs font-medium text-zinc-500 backdrop-blur";
  const td = "border-b border-zinc-100 px-3 py-3 align-top";

  return (
    <>
      {/* Desktop / tablet table */}
      <div className="hidden overflow-x-auto md:block lg:overflow-visible">
        <table className="w-full min-w-[920px] border-separate border-spacing-0 text-sm">
          <thead>
            <tr>
              <th className={cn(th, "left-0 z-30 pl-1")}>Provider</th>
              <th className={th}>Monthly price</th>
              <th className={th}>Speed</th>
              <th className={th}>Coverage</th>
              <th className={th}>Terms &amp; fees</th>
              <th className={cn(th, "text-right")}>
                <span className="sr-only">Actions</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => {
              const open = expanded.has(row.id);
              return (
                <Fragment key={row.id}>
                  <tr
                    onClick={() => onToggleExpand(row.id)}
                    className={cn(
                      "group cursor-pointer",
                      open ? "bg-zinc-50" : "hover:bg-zinc-50/70",
                    )}
                  >
                    <td
                      className={cn(
                        td,
                        "sticky left-0 z-10 w-[240px] pl-1",
                        open ? "bg-zinc-50" : "bg-white group-hover:bg-zinc-50",
                      )}
                    >
                      <div className="flex items-start gap-2">
                        <CompareBox {...props} row={row} />
                        <ProviderCell row={row} />
                      </div>
                    </td>
                    <td className={td}>
                      <PriceCell row={row} />
                    </td>
                    <td className={td}>
                      <SpeedCell row={row} />
                    </td>
                    <td className={td}>
                      <CoverageCell row={row} />
                    </td>
                    <td className={td}>
                      <TermsCell row={row} />
                    </td>
                    <td className={cn(td, "text-right")}>
                      <div className="flex items-center justify-end gap-1.5">
                        <PlansButton
                          row={row}
                          open={open}
                          onToggle={() => onToggleExpand(row.id)}
                        />
                        <CheckoutLink row={row} />
                      </div>
                    </td>
                  </tr>
                  {open ? (
                    <tr>
                      <td colSpan={6} className="border-b border-zinc-200 p-0">
                        <PlanDrawer row={row} />
                      </td>
                    </tr>
                  ) : null}
                </Fragment>
              );
            })}
          </tbody>
        </table>
      </div>

      {/* Mobile cards */}
      <ul className="-mx-4 -mt-4 flex flex-col divide-y divide-zinc-100 border-b border-zinc-100 md:hidden">
        {rows.map((row) => {
          const open = expanded.has(row.id);
          return (
            <li key={row.id}>
              <div className="px-4 py-3">
                <div className="flex items-start gap-2">
                  <div className="min-w-0 flex-1">
                    <ProviderCell row={row} />
                  </div>
                  <CompareBox {...props} row={row} />
                </div>
                <div className="mt-3 grid grid-cols-2 gap-x-4 gap-y-3">
                  <div>
                    <PriceCell row={row} />
                  </div>
                  <div>
                    <SpeedCell row={row} />
                  </div>
                  <CoverageCell row={row} />
                  <div>
                    <TermsCell row={row} />
                  </div>
                </div>
                <div className="mt-3 flex items-center gap-2">
                  <PlansButton
                    row={row}
                    open={open}
                    onToggle={() => onToggleExpand(row.id)}
                  />
                  <span className="ml-auto">
                    <CheckoutLink row={row} />
                  </span>
                </div>
              </div>
              {open ? (
                <div className="border-t border-zinc-100">
                  <PlanDrawer row={row} />
                </div>
              ) : null}
            </li>
          );
        })}
      </ul>
    </>
  );
}
