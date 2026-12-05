"use client";

import {
  useEffect,
  useId,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent,
  type RefObject,
} from "react";
import { CornerDownLeft, LoaderCircle, MapPin, Search, X } from "lucide-react";
import {
  readCachedSuggestions,
  shouldFetchSuggestions,
  suggestAddresses,
} from "@/lib/api";
import type { AddressSuggestion } from "@/lib/types";
import { cn } from "./ui";

type Props = {
  inputRef: RefObject<HTMLInputElement | null>;
  value: string;
  onValueChange: (value: string) => void;
  onSearch: (address: string, suggestion?: AddressSuggestion) => void;
  variant: "hero" | "compact";
  busy?: boolean;
  autoFocus?: boolean;
};

const DEBOUNCE_MS = 110;

export function SearchBar({
  inputRef,
  value,
  onValueChange,
  onSearch,
  variant,
  busy = false,
  autoFocus = false,
}: Props) {
  const listboxId = useId();
  const [suggestions, setSuggestions] = useState<AddressSuggestion[]>([]);
  const [open, setOpen] = useState(false);
  const [activeIndex, setActiveIndex] = useState(-1);
  const [fetching, setFetching] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  const controller = useRef<AbortController | null>(null);
  const sequence = useRef(0);

  // Teardown only: never set state here.
  useEffect(
    () => () => {
      window.clearTimeout(timer.current);
      controller.current?.abort();
    },
    [],
  );

  function cancelPending() {
    sequence.current += 1;
    window.clearTimeout(timer.current);
    controller.current?.abort();
    controller.current = null;
  }

  function showSuggestions(next: AddressSuggestion[]) {
    setSuggestions(next);
    setOpen(next.length > 0);
    setActiveIndex(-1);
  }

  function requestSuggestions(query: string) {
    cancelPending();
    if (!shouldFetchSuggestions(query)) {
      setFetching(false);
      showSuggestions([]);
      return;
    }
    const cached = readCachedSuggestions(query);
    if (cached) showSuggestions(cached.data);
    if (cached && !cached.stale) {
      setFetching(false);
      return;
    }
    const id = sequence.current;
    setFetching(true);
    timer.current = window.setTimeout(() => {
      const abort = new AbortController();
      controller.current = abort;
      suggestAddresses(query, abort.signal)
        .then((next) => {
          if (sequence.current === id) showSuggestions(next);
        })
        .catch(() => {
          /* Autocomplete is best effort; the search button still works. */
        })
        .finally(() => {
          if (sequence.current === id) setFetching(false);
        });
    }, DEBOUNCE_MS);
  }

  function handleChange(next: string) {
    onValueChange(next);
    requestSuggestions(next);
  }

  function close() {
    setOpen(false);
    setActiveIndex(-1);
  }

  function choose(suggestion: AddressSuggestion) {
    cancelPending();
    setFetching(false);
    close();
    onValueChange(suggestion.address);
    onSearch(suggestion.address, suggestion);
    inputRef.current?.blur();
  }

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const address = value.trim();
    if (!address) {
      inputRef.current?.focus();
      return;
    }
    cancelPending();
    setFetching(false);
    close();
    onSearch(address);
    inputRef.current?.blur();
  }

  function handleKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === "Escape") {
      if (open) {
        event.preventDefault();
        close();
      } else if (value) {
        event.preventDefault();
        handleChange("");
      } else {
        inputRef.current?.blur();
      }
      return;
    }
    if (suggestions.length === 0) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setOpen(true);
      setActiveIndex((i) => (i >= suggestions.length - 1 ? 0 : i + 1));
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      setOpen(true);
      setActiveIndex((i) => (i <= 0 ? suggestions.length - 1 : i - 1));
    } else if (event.key === "Enter" && open && activeIndex >= 0) {
      event.preventDefault();
      choose(suggestions[activeIndex]);
    }
  }

  const hero = variant === "hero";
  const optionId = (index: number) => `${listboxId}-option-${index}`;

  return (
    <form
      role="search"
      onSubmit={handleSubmit}
      className={cn("relative w-full", hero ? "" : "max-w-3xl")}
    >
      <div
        className={cn(
          "group flex items-center rounded-xl border bg-white transition-shadow",
          "border-zinc-300 focus-within:border-emerald-600 focus-within:ring-4 focus-within:ring-emerald-500/15",
          hero
            ? "h-16 pl-5 pr-2 shadow-[0_1px_2px_rgba(15,23,42,0.05),0_10px_30px_-14px_rgba(15,23,42,0.2)]"
            : "h-10 pl-3 pr-1",
        )}
      >
        {fetching ? (
          <LoaderCircle
            aria-hidden
            className={cn(
              "shrink-0 animate-spin text-zinc-400",
              hero ? "h-5 w-5" : "h-4 w-4",
            )}
          />
        ) : (
          <Search
            aria-hidden
            className={cn("shrink-0 text-zinc-400", hero ? "h-5 w-5" : "h-4 w-4")}
          />
        )}
        <label htmlFor={`${listboxId}-input`} className="sr-only">
          Street address
        </label>
        <input
          ref={inputRef}
          id={`${listboxId}-input`}
          role="combobox"
          type="text"
          inputMode="search"
          enterKeyHint="search"
          autoComplete="off"
          autoCorrect="off"
          spellCheck={false}
          autoFocus={autoFocus}
          aria-autocomplete="list"
          aria-expanded={open}
          aria-controls={listboxId}
          aria-activedescendant={
            open && activeIndex >= 0 ? optionId(activeIndex) : undefined
          }
          value={value}
          placeholder={
            hero ? "Enter a U.S. street address…" : "Search another address…"
          }
          onChange={(event) => handleChange(event.target.value)}
          onFocus={() => setOpen(suggestions.length > 0)}
          onBlur={close}
          onKeyDown={handleKeyDown}
          className={cn(
            "h-full min-w-0 flex-1 bg-transparent text-slate-900 outline-none placeholder:text-zinc-400",
            hero ? "px-3 text-lg" : "px-2 text-sm",
          )}
        />
        {value ? (
          <button
            type="button"
            aria-label="Clear address"
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => {
              handleChange("");
              inputRef.current?.focus();
            }}
            className={cn(
              "mr-1 inline-flex shrink-0 items-center justify-center rounded-md text-zinc-400 hover:bg-zinc-100 hover:text-zinc-700",
              hero ? "h-8 w-8" : "h-7 w-7",
            )}
          >
            <X aria-hidden className="h-4 w-4" />
          </button>
        ) : (
          <kbd
            aria-hidden
            className="mr-2 hidden h-5 min-w-5 items-center justify-center rounded border border-zinc-200 bg-zinc-50 px-1 font-mono text-[11px] text-zinc-500 sm:inline-flex"
          >
            /
          </kbd>
        )}
        <button
          type="submit"
          disabled={busy && !value.trim()}
          className={cn(
            "inline-flex shrink-0 items-center gap-2 rounded-lg bg-emerald-600 font-semibold text-white transition-colors hover:bg-emerald-700 disabled:bg-zinc-300",
            hero ? "h-12 px-6 text-base" : "h-8 px-3 text-sm",
          )}
        >
          {busy ? (
            <LoaderCircle aria-hidden className="h-4 w-4 animate-spin" />
          ) : null}
          Search
        </button>
      </div>

      {open ? (
        <ul
          id={listboxId}
          role="listbox"
          aria-label="Address suggestions"
          className={cn(
            "absolute inset-x-0 z-50 mt-2 max-h-80 overflow-auto rounded-xl border border-zinc-200 bg-white py-1 shadow-xl shadow-slate-900/10",
            hero ? "top-16" : "top-10",
          )}
        >
          {suggestions.map((suggestion, index) => {
            const active = index === activeIndex;
            return (
              <li
                key={`${suggestion.address}:${suggestion.latitude}:${suggestion.longitude}`}
                id={optionId(index)}
                role="option"
                aria-selected={active}
                onMouseDown={(event) => event.preventDefault()}
                onMouseEnter={() => setActiveIndex(index)}
                onClick={() => choose(suggestion)}
                className={cn(
                  "flex cursor-pointer items-center gap-3 px-3 py-2.5",
                  active ? "bg-emerald-50/60" : "",
                )}
              >
                <MapPin
                  aria-hidden
                  className={cn(
                    "h-4 w-4 shrink-0",
                    active ? "text-emerald-600" : "text-zinc-400",
                  )}
                />
                <span className="min-w-0 flex-1 truncate text-sm font-medium text-slate-900">
                  {suggestion.address}
                </span>
                {active ? (
                  <CornerDownLeft
                    aria-hidden
                    className="h-3.5 w-3.5 shrink-0 text-zinc-400"
                  />
                ) : null}
              </li>
            );
          })}
        </ul>
      ) : null}
    </form>
  );
}
