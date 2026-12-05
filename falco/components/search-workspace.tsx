"use client";

import {
  useEffect,
  useEffectEvent,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { LoaderCircle, RotateCcw, TriangleAlert } from "lucide-react";
import {
  checkHealth,
  clearRecentAddresses,
  getRecentAddresses,
  readCachedSearch,
  SAMPLE_ADDRESSES,
  saveRecentAddress,
  searchProviders,
} from "@/lib/api";
import type { AddressSuggestion, ProviderSearchResult } from "@/lib/types";
import {
  LatencyPill,
  WARMING_RETRIES,
  type BackgroundState,
  type SearchMeta,
} from "./latency-pill";
import { ResultsView } from "./results-view";
import { SearchBar } from "./search-bar";
import { BrandLogo } from "./ui";

type View =
  | { phase: "idle" }
  | { phase: "loading"; address: string }
  | { phase: "error"; address: string; message: string }
  | {
      phase: "ready";
      address: string;
      result: ProviderSearchResult;
      meta: SearchMeta;
    };

type Health = "checking" | "up" | "down";

const IDLE_BACKGROUND: BackgroundState = {
  revalidating: false,
  warmingAttempt: 0,
  error: null,
};
const WARMING_DELAY_MS = 1_800;

// Recent addresses as an external store: SSR renders "none", the client
// hydrates from localStorage without a setState-in-effect round trip.
const recentListeners = new Set<() => void>();
function subscribeRecent(listener: () => void) {
  recentListeners.add(listener);
  window.addEventListener("storage", listener);
  return () => {
    recentListeners.delete(listener);
    window.removeEventListener("storage", listener);
  };
}
const notifyRecent = () => recentListeners.forEach((listener) => listener());
const recentSnapshot = () => JSON.stringify(getRecentAddresses());
const recentServerSnapshot = () => "[]";

function errorMessage(error: unknown): string {
  if (error instanceof TypeError)
    return "Couldn't reach the search service. Check your connection and try again.";
  if (!(error instanceof Error)) return "Search failed.";
  // lib/api names the backend in its errors; keep that out of the UI.
  const http = error.message.match(/^Saker returned HTTP (\d+)/);
  if (http) return `The search service returned an error (HTTP ${http[1]}).`;
  if (error.message.startsWith("Unexpected Saker response"))
    return "The search service sent an unexpected response.";
  return error.message;
}

function isAbort(error: unknown): boolean {
  return error instanceof DOMException && error.name === "AbortError";
}

function syncUrl(address: string | null) {
  const url = new URL(window.location.href);
  if (address) url.searchParams.set("q", address);
  else url.searchParams.delete("q");
  window.history.replaceState(null, "", url);
}

export default function SearchWorkspace() {
  const inputRef = useRef<HTMLInputElement | null>(null);
  const [query, setQuery] = useState("");
  const [view, setView] = useState<View>({ phase: "idle" });
  const [background, setBackground] = useState<BackgroundState>(IDLE_BACKGROUND);
  const [health, setHealth] = useState<Health>("checking");

  const sequence = useRef(0);
  const controller = useRef<AbortController | null>(null);
  const warmTimer = useRef<number | undefined>(undefined);

  const recentJson = useSyncExternalStore(
    subscribeRecent,
    recentSnapshot,
    recentServerSnapshot,
  );
  const recent = useMemo(
    () => JSON.parse(recentJson) as AddressSuggestion[],
    [recentJson],
  );

  function cancelInFlight() {
    sequence.current += 1;
    controller.current?.abort();
    controller.current = null;
    window.clearTimeout(warmTimer.current);
  }

  function remember(
    address: string,
    result: ProviderSearchResult,
    suggestion?: AddressSuggestion,
  ) {
    saveRecentAddress({
      address: suggestion?.address ?? address,
      latitude: suggestion?.latitude ?? result.location.latitude,
      longitude: suggestion?.longitude ?? result.location.longitude,
      source: suggestion?.source ?? "census",
    });
    notifyRecent();
  }

  function scheduleWarming(
    address: string,
    result: ProviderSearchResult,
    seq: number,
    attempt: number,
  ) {
    window.clearTimeout(warmTimer.current);
    if (result.summary.pricing_status !== "warming" || attempt >= WARMING_RETRIES)
      return;
    warmTimer.current = window.setTimeout(() => {
      void refresh(address, seq, attempt + 1);
    }, WARMING_DELAY_MS);
  }

  /** Background re-query that swaps the result in place (no loading state). */
  async function refresh(address: string, seq: number, attempt: number) {
    const signal = controller.current?.signal;
    if (seq !== sequence.current || !signal) return;
    setBackground((b) => ({ ...b, revalidating: attempt === 0, error: null }));
    try {
      const response = await searchProviders(address, {
        signal,
        bypassCache: true,
      });
      if (seq !== sequence.current) return;
      setView({
        phase: "ready",
        address,
        result: response.data,
        meta: {
          fromCache: false,
          stale: false,
          elapsedMs: response.elapsedMs,
        },
      });
      setBackground({ revalidating: false, warmingAttempt: attempt, error: null });
      scheduleWarming(address, response.data, seq, attempt);
    } catch (error) {
      if (seq !== sequence.current || isAbort(error)) return;
      setBackground((b) => ({
        ...b,
        revalidating: false,
        error: errorMessage(error),
      }));
    }
  }

  async function runSearch(raw: string, suggestion?: AddressSuggestion) {
    const address = raw.trim();
    if (!address) return;
    cancelInFlight();
    const seq = sequence.current;
    const abort = new AbortController();
    controller.current = abort;
    setQuery(address);
    setBackground(IDLE_BACKGROUND);
    syncUrl(address);

    // Stale-while-revalidate: paint any cached result synchronously.
    const cached = readCachedSearch(address);
    if (cached) {
      setView({
        phase: "ready",
        address,
        result: cached.data,
        meta: {
          fromCache: true,
          stale: cached.stale,
          elapsedMs: cached.elapsedMs,
        },
      });
      remember(address, cached.data, suggestion);
      if (cached.stale) void refresh(address, seq, 0);
      else scheduleWarming(address, cached.data, seq, 0);
      return;
    }

    setView({ phase: "loading", address });
    try {
      const response = await searchProviders(address, { signal: abort.signal });
      if (seq !== sequence.current) return;
      setView({
        phase: "ready",
        address,
        result: response.data,
        meta: {
          fromCache: response.fromCache,
          stale: response.stale,
          elapsedMs: response.elapsedMs,
        },
      });
      remember(address, response.data, suggestion);
      scheduleWarming(address, response.data, seq, 0);
    } catch (error) {
      if (seq !== sequence.current || isAbort(error)) return;
      setView({ phase: "error", address, message: errorMessage(error) });
    }
  }

  function reset() {
    cancelInFlight();
    setView({ phase: "idle" });
    setBackground(IDLE_BACKGROUND);
    setQuery("");
    syncUrl(null);
  }

  function retry() {
    if (view.phase === "ready") void refresh(view.address, sequence.current, 0);
    else if (view.phase === "error") void runSearch(view.address);
  }

  // Deep links: /?q=<address> runs the search on load.
  const searchFromUrl = useEffectEvent(() => {
    const q = new URLSearchParams(window.location.search).get("q");
    if (q?.trim()) void runSearch(q);
  });
  useEffect(() => {
    const timer = window.setTimeout(searchFromUrl, 0);
    return () => window.clearTimeout(timer);
  }, []);

  // Backend reachability: surfaced only as a quiet dot when it is down.
  useEffect(() => {
    const abort = new AbortController();
    const ping = () => {
      checkHealth(abort.signal)
        .then((ok) => setHealth(ok ? "up" : "down"))
        .catch(() => {});
    };
    ping();
    const interval = window.setInterval(ping, 30_000);
    return () => {
      abort.abort();
      window.clearInterval(interval);
    };
  }, []);

  // "/" focuses the address search from anywhere on the page.
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.key !== "/" || event.metaKey || event.ctrlKey || event.altKey)
        return;
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.isContentEditable ||
          ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName))
      )
        return;
      event.preventDefault();
      inputRef.current?.focus();
      inputRef.current?.select();
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  // Abort everything on unmount.
  useEffect(
    () => () => {
      controller.current?.abort();
      window.clearTimeout(warmTimer.current);
    },
    [],
  );

  const busy = view.phase === "loading" || background.revalidating;
  const offline = health === "down";

  if (view.phase === "idle") {
    return (
      <div className="relative flex min-h-screen flex-col">
        {offline ? (
          <div className="absolute right-4 top-4 sm:right-6">
            <OfflineIndicator />
          </div>
        ) : null}

        <main className="flex flex-1 flex-col items-center justify-center px-4 pb-[16vh] pt-16">
          <div className="flex w-full max-w-2xl flex-col items-center">
            <BrandLogo size="lg" />
            <h1 className="mt-4 text-center text-lg text-zinc-500 sm:text-xl">
              Internet availability at any address
            </h1>
            <div className="mt-9 w-full">
              <SearchBar
                inputRef={inputRef}
                variant="hero"
                value={query}
                onValueChange={setQuery}
                onSearch={(address, suggestion) =>
                  void runSearch(address, suggestion)
                }
                autoFocus
              />
            </div>

            <div className="mt-5 flex flex-wrap items-center justify-center gap-x-1 gap-y-1 text-sm">
              <span className="mr-1 text-zinc-400">Try:</span>
              {SAMPLE_ADDRESSES.map((sample) => (
                <QuietChip
                  key={sample.address}
                  title={sample.address}
                  onClick={() => void runSearch(sample.address)}
                >
                  {sample.label}
                </QuietChip>
              ))}
            </div>

            {recent.length > 0 ? (
              <div className="mt-1 flex max-w-full flex-wrap items-center justify-center gap-x-1 gap-y-1 text-sm">
                <span className="mr-1 text-zinc-400">Recent:</span>
                {recent.map((item) => (
                  <QuietChip
                    key={item.address}
                    title={item.address}
                    onClick={() => void runSearch(item.address, item)}
                  >
                    <span className="block max-w-56 truncate">{item.address}</span>
                  </QuietChip>
                ))}
                <button
                  type="button"
                  onClick={() => {
                    clearRecentAddresses();
                    notifyRecent();
                  }}
                  className="h-7 px-1.5 text-xs text-zinc-400 hover:text-slate-900"
                >
                  Clear
                </button>
              </div>
            ) : null}
          </div>
        </main>

        <footer className="px-4 pb-5 text-center text-[11px] text-zinc-400 sm:px-6">
          FCC Broadband Data Collection · provider broadband labels. Verify
          exact pricing at provider checkout.
        </footer>
      </div>
    );
  }

  const ready = view.phase === "ready" ? view : null;
  const warming =
    ready?.result.summary.pricing_status === "warming" &&
    !(background.warmingAttempt >= WARMING_RETRIES && !background.revalidating);

  return (
    <div className="flex min-h-screen flex-col">
      <header className="pg-slide-down sticky top-0 z-30 h-(--header-h) border-b border-zinc-200 bg-white/95 backdrop-blur">
        <div className="mx-auto flex h-full w-full max-w-[1400px] items-center gap-4 px-4 sm:px-6">
          <button
            type="button"
            onClick={reset}
            className="shrink-0 rounded-md hover:opacity-80"
            aria-label="InstantInternetSearch home — new search"
          >
            <BrandLogo size="sm" wordmark="md-up" />
          </button>
          <div className="flex min-w-0 flex-1 justify-center">
            <SearchBar
              inputRef={inputRef}
              variant="compact"
              value={query}
              onValueChange={setQuery}
              onSearch={(address, suggestion) =>
                void runSearch(address, suggestion)
              }
              busy={busy}
            />
          </div>
          <div className="hidden shrink-0 items-center gap-2 sm:flex">
            {offline ? <OfflineIndicator /> : null}
            {background.error ? (
              <button
                type="button"
                onClick={retry}
                title={background.error}
                className="inline-flex h-7 items-center gap-1 rounded-full px-2 text-xs font-medium text-amber-700 hover:bg-amber-50"
              >
                <RotateCcw aria-hidden className="h-3 w-3" />
                Refresh failed
              </button>
            ) : null}
            {warming ? (
              <span
                className="hidden h-7 items-center gap-1.5 rounded-full bg-zinc-50 px-2.5 text-xs text-zinc-500 md:inline-flex"
                title="Live ISP prices are still arriving; the table updates in place."
              >
                <LoaderCircle aria-hidden className="h-3 w-3 animate-spin" />
                Updating prices…
              </span>
            ) : null}
            {ready ? <LatencyPill meta={ready.meta} result={ready.result} /> : null}
          </div>
        </div>
      </header>

      <main className="mx-auto w-full max-w-[1400px] flex-1 px-4 py-5 sm:px-6">
        {view.phase === "loading" ? <LoadingState address={view.address} /> : null}
        {view.phase === "error" ? (
          <ErrorState
            message={view.message}
            address={view.address}
            onRetry={retry}
            onReset={reset}
          />
        ) : null}
        {ready ? (
          <ResultsView key={ready.address.toLowerCase()} result={ready.result} />
        ) : null}
      </main>
    </div>
  );
}

function QuietChip({
  title,
  onClick,
  children,
}: {
  title: string;
  onClick: () => void;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      title={title}
      onClick={onClick}
      className="h-7 rounded-full px-2.5 text-slate-600 transition-colors hover:bg-emerald-50 hover:text-emerald-700"
    >
      {children}
    </button>
  );
}

function OfflineIndicator() {
  return (
    <span
      className="inline-flex items-center gap-1.5 text-xs text-red-600"
      title="The search service is unreachable right now"
    >
      <span aria-hidden className="h-2 w-2 rounded-full bg-red-500" />
      Offline
    </span>
  );
}

function LoadingState({ address }: { address: string }) {
  return (
    <div className="flex flex-col gap-4" aria-busy="true" aria-live="polite">
      <div className="flex items-center gap-2 border-b border-zinc-200 pb-3 text-sm text-zinc-500">
        <LoaderCircle aria-hidden className="h-4 w-4 animate-spin text-emerald-600" />
        <span>
          Checking providers at{" "}
          <span className="font-medium text-slate-900">{address}</span>…
        </span>
      </div>
      <div>
        {Array.from({ length: 6 }, (_, i) => (
          <div
            key={i}
            className="flex items-center gap-4 border-b border-zinc-100 px-1 py-4"
          >
            <div className="pg-skeleton h-8 w-8 rounded-md" />
            <div className="pg-skeleton h-4 w-40 rounded" />
            <div className="pg-skeleton hidden h-4 w-24 rounded md:block" />
            <div className="pg-skeleton hidden h-4 w-20 rounded md:block" />
            <div className="pg-skeleton hidden h-4 w-28 rounded lg:block" />
            <div className="pg-skeleton ml-auto h-8 w-28 rounded-md" />
          </div>
        ))}
      </div>
    </div>
  );
}

function ErrorState({
  message,
  address,
  onRetry,
  onReset,
}: {
  message: string;
  address: string;
  onRetry: () => void;
  onReset: () => void;
}) {
  return (
    <div
      role="alert"
      className="mx-auto mt-12 flex max-w-xl flex-col items-center gap-2 px-6 py-10 text-center"
    >
      <TriangleAlert aria-hidden className="h-6 w-6 text-red-600" />
      <p className="text-sm font-semibold text-slate-900">
        Couldn&apos;t search {address}
      </p>
      <p className="text-sm text-zinc-600">{message}</p>
      <div className="mt-2 flex gap-2">
        <button
          type="button"
          onClick={onRetry}
          className="inline-flex h-8 items-center gap-1.5 rounded-md bg-emerald-600 px-3 text-xs font-semibold text-white hover:bg-emerald-700"
        >
          <RotateCcw aria-hidden className="h-3.5 w-3.5" />
          Try again
        </button>
        <button
          type="button"
          onClick={onReset}
          className="h-8 rounded-md border border-zinc-200 px-3 text-xs font-medium text-slate-700 hover:bg-zinc-50"
        >
          New search
        </button>
      </div>
    </div>
  );
}
