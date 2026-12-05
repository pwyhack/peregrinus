import type { ReactNode } from "react";
import { Info } from "lucide-react";
import type { InternetPlan, ProviderRow } from "@/lib/types";
import {
  formatEvidenceSummary,
  formatMbps,
  formatPrice,
  formatRelativeTime,
} from "@/lib/format";
import {
  cn,
  ExternalAnchor,
  hostname,
  isFccFloor,
  PriceBasisPill,
  SpeedBasisLabel,
} from "./ui";

function dataCap(plan: InternetPlan): string {
  if (plan.unlimited_data) return "Unlimited";
  if (plan.data_cap_gb !== null) return `${plan.data_cap_gb.toLocaleString("en-US")} GB`;
  return "Check provider";
}

function contract(plan: InternetPlan): string {
  if (plan.contract_required === true) return "Required";
  if (plan.contract_required === false) return "None";
  return "Check provider";
}

function fee(value: number | null): string {
  if (value === null) return "Check provider";
  return value === 0 ? "$0" : formatPrice(value);
}

function Line({
  label,
  children,
  good = false,
}: {
  label: string;
  children: ReactNode;
  good?: boolean;
}) {
  return (
    <div className="flex items-baseline justify-between gap-3 border-t border-zinc-200 py-1 text-xs">
      <dt className="text-zinc-600">{label}</dt>
      <dd
        className={cn(
          "text-right font-medium tabular-nums",
          good ? "text-emerald-700" : "text-slate-900",
        )}
      >
        {children}
      </dd>
    </div>
  );
}

function PlanLabel({ plan }: { plan: InternetPlan }) {
  const floor = isFccFloor(plan.speed_basis);
  return (
    <article className="flex flex-col rounded-lg border border-zinc-200 bg-white p-3 shadow-xs">
      <p className="text-[10px] font-bold uppercase tracking-[0.12em] text-zinc-500">
        Broadband facts
      </p>
      <h4 className="mt-0.5 border-b-2 border-slate-900 pb-1.5 text-sm font-bold leading-snug text-slate-900">
        {plan.name}
      </h4>
      <div className="flex items-end justify-between gap-2 border-b border-slate-900 py-2">
        <div>
          <p className="text-[11px] font-medium text-zinc-500">Monthly price</p>
          <p className="text-2xl font-bold tabular-nums tracking-tight text-slate-900">
            {plan.monthly_price_usd === null ? (
              <span className="text-base text-zinc-500">Check provider</span>
            ) : (
              <>
                {formatPrice(plan.monthly_price_usd)}
                <span className="text-sm font-medium text-zinc-500">/mo</span>
              </>
            )}
          </p>
        </div>
        <div className="flex flex-col items-end gap-1">
          <PriceBasisPill basis={plan.price_basis} />
          {plan.promo_months ? (
            <span className="text-[11px] font-medium text-amber-700">
              {plan.promo_months} mo promo
            </span>
          ) : null}
        </div>
      </div>
      <dl className="mt-1">
        <Line label="Download">
          {floor ? "≥ " : ""}
          {formatMbps(plan.downstream_mbps)}
        </Line>
        <Line label="Upload">
          {floor ? "≥ " : ""}
          {formatMbps(plan.upstream_mbps)}
        </Line>
        <Line label="Speed basis">
          <SpeedBasisLabel basis={plan.speed_basis} />
        </Line>
        <Line label="Equipment fee" good={plan.equipment_fee_usd === 0}>
          {fee(plan.equipment_fee_usd)}
        </Line>
        <Line label="Install fee" good={plan.install_fee_usd === 0}>
          {fee(plan.install_fee_usd)}
        </Line>
        <Line label="Data cap" good={plan.unlimited_data === true}>
          {dataCap(plan)}
        </Line>
        <Line label="Contract" good={plan.contract_required === false}>
          {contract(plan)}
        </Line>
        {plan.observed_at !== null ? (
          <Line label="Observed">{formatRelativeTime(plan.observed_at)}</Line>
        ) : null}
      </dl>
      {plan.notes.length > 0 ? (
        <ul className="mt-2 space-y-1 border-t border-zinc-200 pt-2 text-[11px] leading-snug text-zinc-600">
          {plan.notes.map((note) => (
            <li key={note}>{note}</li>
          ))}
        </ul>
      ) : null}
      {plan.source_url ? (
        <div className="mt-auto flex items-center justify-between gap-2 pt-2 text-[11px] text-zinc-500">
          <ExternalAnchor
            href={plan.source_url}
            className="min-w-0 truncate font-medium text-sky-700 hover:underline"
          >
            {hostname(plan.source_url)}
          </ExternalAnchor>
        </div>
      ) : null}
    </article>
  );
}

export function PlanDrawer({ row }: { row: ProviderRow }) {
  return (
    <div className="pg-fade-up bg-slate-50/70 px-4 py-4">
      <div className="mb-3 flex flex-col gap-1.5 lg:flex-row lg:items-start lg:justify-between lg:gap-8">
        <div className="min-w-0 max-w-3xl">
          <p className="text-sm font-medium text-slate-900">{row.headline}</p>
          <p className="mt-0.5 text-xs text-zinc-600">
            {row.availabilityEvidence}
            <span className="text-zinc-400"> · </span>
            <span className="tabular-nums">{formatEvidenceSummary(row.evidence)}</span>
            {row.evidence.technology_label ? (
              <>
                <span className="text-zinc-400"> · </span>
                {row.evidence.technology_label}
              </>
            ) : null}
          </p>
          {row.notes.length > 0 ? (
            <ul className="mt-1.5 space-y-0.5 text-xs text-zinc-600">
              {row.notes.map((note) => (
                <li key={note} className="flex gap-1.5">
                  <Info aria-hidden className="mt-0.5 h-3 w-3 shrink-0 text-zinc-400" />
                  {note}
                </li>
              ))}
            </ul>
          ) : null}
        </div>
        <p className="shrink-0 text-xs text-zinc-500">
          Source:{" "}
          {row.sourceUrl ? (
            <ExternalAnchor
              href={row.sourceUrl}
              className="font-medium text-sky-700 hover:underline"
            >
              {row.sourceLabel}
            </ExternalAnchor>
          ) : (
            <span className="font-medium text-slate-700">{row.sourceLabel}</span>
          )}
        </p>
      </div>
      {row.plans.length > 0 ? (
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 2xl:grid-cols-5">
          {row.plans.map((plan, index) => (
            <PlanLabel key={`${plan.name}:${index}`} plan={plan} />
          ))}
        </div>
      ) : (
        <p className="rounded-lg border border-dashed border-zinc-300 bg-white p-4 text-sm text-zinc-500">
          No plan details published for this provider yet — check the provider
          for exact plans at this address.
        </p>
      )}
    </div>
  );
}
