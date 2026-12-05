"use client";

import { useMemo, useState } from "react";
import type { FilterState, ProviderSearchResult } from "@/lib/types";
import {
  buildProviderRows,
  countByServiceType,
  DEFAULT_FILTERS,
  filterAndSortRows,
} from "@/lib/format";
import { CompareDrawer } from "./compare-drawer";
import { FilterToolbar, hasActiveFilters } from "./filter-toolbar";
import { Methodology } from "./methodology";
import { MAX_COMPARE, ResultsTable } from "./results-table";

/**
 * Everything the user does to a result set (filters, sort, expanded rows,
 * compare picks) lives here. The workspace keys this component by address, so
 * a new address starts clean while background revalidation of the same
 * address swaps `result` in place and keeps all of it.
 */
export function ResultsView({ result }: { result: ProviderSearchResult }) {
  const [filters, setFilters] = useState<FilterState>(DEFAULT_FILTERS);
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const [compare, setCompare] = useState<string[]>([]);
  const [compareOpen, setCompareOpen] = useState(true);

  const allRows = useMemo(() => buildProviderRows(result), [result]);
  const counts = useMemo(() => countByServiceType(allRows), [allRows]);
  const rows = useMemo(
    () => filterAndSortRows(allRows, filters),
    [allRows, filters],
  );
  const compareRows = useMemo(
    () => compare.flatMap((id) => allRows.find((row) => row.id === id) ?? []),
    [allRows, compare],
  );

  function toggleExpand(id: string) {
    setExpanded((prev) => {
      const next = new Set(prev);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }

  function toggleCompare(id: string) {
    setCompare((prev) =>
      prev.includes(id)
        ? prev.filter((item) => item !== id)
        : prev.length >= MAX_COMPARE
          ? prev
          : [...prev, id],
    );
  }

  const clearFilters = () =>
    setFilters({ ...DEFAULT_FILTERS, sort: filters.sort });
  const gridShown = compareRows.length >= 2 && compareOpen;

  return (
    <>
      <div className="pg-fade-up flex flex-col gap-4">
        <FilterToolbar
          filters={filters}
          onChange={setFilters}
          counts={counts}
          total={allRows.length}
          shown={rows.length}
          summary={result.summary}
          address={result.matched_address}
        />
        <ResultsTable
          rows={rows}
          expanded={expanded}
          onToggleExpand={toggleExpand}
          compare={compare}
          onToggleCompare={toggleCompare}
          filtered={hasActiveFilters(filters)}
          onClearFilters={clearFilters}
        />
        <Methodology result={result} />
        {compareRows.length > 0 ? (
          <div
            aria-hidden
            className={gridShown ? "h-[calc(45vh+4rem)]" : "h-16"}
          />
        ) : null}
      </div>
      <CompareDrawer
        rows={compareRows}
        onRemove={toggleCompare}
        onClear={() => setCompare([])}
        expanded={compareOpen}
        onExpandedChange={setCompareOpen}
      />
    </>
  );
}
