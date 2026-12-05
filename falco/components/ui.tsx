import type { ReactNode } from "react";
import { ArrowUpRight } from "lucide-react";
import type { Availability, PriceBasis, SpeedBasis } from "@/lib/types";
import { formatSpeedBasis } from "@/lib/format";

export function cn(...classes: (string | false | null | undefined)[]): string {
  return classes.filter(Boolean).join(" ");
}

export type Tone = "emerald" | "sky" | "amber" | "slate" | "red" | "ink";

const toneClasses: Record<Tone, string> = {
  emerald: "border-emerald-200 bg-emerald-50 text-emerald-700",
  sky: "border-sky-200 bg-sky-50 text-sky-700",
  amber: "border-amber-200 bg-amber-50 text-amber-700",
  slate: "border-zinc-200 bg-zinc-50 text-zinc-600",
  red: "border-red-200 bg-red-50 text-red-700",
  ink: "border-slate-900 bg-slate-900 text-white",
};

export function Pill({
  tone = "slate",
  children,
  className,
  title,
}: {
  tone?: Tone;
  children: ReactNode;
  className?: string;
  title?: string;
}) {
  return (
    <span
      title={title}
      className={cn(
        "inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-md border px-1.5 py-px text-[11px] font-medium leading-4",
        toneClasses[tone],
        className,
      )}
    >
      {children}
    </span>
  );
}

export const availabilityLabel: Record<Availability, string> = {
  confirmed: "Confirmed",
  likely: "Likely",
  unknown: "Unverified",
};
export const availabilityDot: Record<Availability, string> = {
  confirmed: "bg-emerald-500",
  likely: "bg-sky-500",
  unknown: "bg-zinc-300",
};
const priceBasisLabel: Record<PriceBasis, string> = {
  checkout_quote: "Checkout quote",
  live_public_scrape: "Live",
  public_catalog: "Public label",
  unknown: "Unpriced",
};

export function PriceBasisPill({ basis }: { basis: PriceBasis }) {
  const live = basis === "checkout_quote" || basis === "live_public_scrape";
  return (
    <Pill tone={live ? "emerald" : "slate"}>
      {live ? (
        <span
          aria-hidden
          className="h-1.5 w-1.5 animate-pulse rounded-full bg-emerald-500"
        />
      ) : null}
      {priceBasisLabel[basis]}
    </Pill>
  );
}

export function isFccFloor(basis: SpeedBasis): boolean {
  return basis === "fcc_served_minimum" || basis === "fcc_underserved_minimum";
}

export function SpeedBasisLabel({ basis }: { basis: SpeedBasis }) {
  return (
    <span
      className={cn(
        "text-[11px] font-medium",
        isFccFloor(basis) ? "text-amber-700" : "text-zinc-500",
      )}
    >
      {formatSpeedBasis(basis)}
    </span>
  );
}

// Deterministic per-provider hue so the same ISP keeps its colour everywhere.
function hue(name: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < name.length; i++) {
    hash ^= name.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return (hash >>> 0) % 360;
}

function initials(name: string): string {
  const words = name
    .replace(/[^\p{L}\p{N}&\s]/gu, " ")
    .split(/\s+/)
    .filter(Boolean);
  if (words.length === 0) return "?";
  if (words.length === 1) return words[0].slice(0, 2).toUpperCase();
  return (words[0][0] + words[1][0]).toUpperCase();
}

export function Monogram({
  name,
  size = "md",
}: {
  name: string;
  size?: "sm" | "md";
}) {
  const h = hue(name);
  return (
    <span
      aria-hidden
      className={cn(
        "inline-flex shrink-0 select-none items-center justify-center rounded-md border font-bold tracking-tight",
        size === "md" ? "h-8 w-8 text-[11px]" : "h-6 w-6 text-[10px]",
      )}
      style={{
        backgroundColor: `hsl(${h} 70% 96%)`,
        borderColor: `hsl(${h} 50% 85%)`,
        color: `hsl(${h} 55% 32%)`,
      }}
    >
      {initials(name)}
    </span>
  );
}

export function ExternalAnchor({
  href,
  children,
  className,
  onClick,
}: {
  href: string;
  children: ReactNode;
  className?: string;
  onClick?: (event: React.MouseEvent<HTMLAnchorElement>) => void;
}) {
  return (
    <a
      href={href}
      target="_blank"
      rel="noreferrer noopener"
      onClick={onClick}
      className={cn("inline-flex items-center gap-0.5", className)}
    >
      {children}
      <ArrowUpRight aria-hidden className="h-3.5 w-3.5 shrink-0" />
    </a>
  );
}

export function hostname(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return url;
  }
}


/**
 * Emerald badge with a white search lens holding a broadband signal arc —
 * flat, geometric, no container box.
 */
export function BrandMark({ className }: { className?: string }) {
  return (
    <svg
      aria-hidden
      viewBox="0 0 32 32"
      className={cn("h-8 w-8 shrink-0", className)}
    >
      <circle cx="16" cy="16" r="16" fill="#059669" />
      <circle
        cx="14.25"
        cy="14.25"
        r="6.75"
        fill="none"
        stroke="#fff"
        strokeWidth="2.6"
      />
      <path
        d="M19.3 19.3 24 24"
        stroke="#fff"
        strokeWidth="3.2"
        strokeLinecap="round"
      />
      <path
        d="M11.6 14.1a3.75 3.75 0 0 1 5.3 0"
        fill="none"
        stroke="#a7f3d0"
        strokeWidth="1.7"
        strokeLinecap="round"
      />
      <circle cx="14.25" cy="16.4" r="1.25" fill="#fff" />
    </svg>
  );
}

export function BrandLogo({
  size = "sm",
  wordmark = "always",
}: {
  size?: "sm" | "lg";
  /** "md-up" hides the wordmark on narrow screens (compact headers). */
  wordmark?: "always" | "md-up";
}) {
  const lg = size === "lg";
  return (
    <span
      className={cn(
        "inline-flex items-center",
        lg ? "gap-2.5 sm:gap-3" : "gap-2",
      )}
    >
      <BrandMark className={lg ? "h-9 w-9 sm:h-12 sm:w-12" : "h-7 w-7"} />
      <span
        className={cn(
          "whitespace-nowrap leading-none tracking-tight",
          lg ? "text-[26px] sm:text-[40px]" : "text-[17px]",
          wordmark === "md-up" && "hidden md:inline",
        )}
      >
        <span className="font-bold text-slate-950">instant</span>
        <span className="font-bold text-emerald-600">internet</span>
        <span className="font-medium text-slate-900">search</span>
      </span>
    </span>
  );
}
