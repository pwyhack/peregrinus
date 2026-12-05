# TODO

## Search release deliverables

- [x] Carry confidence tiers and evidence fields from provider records into comparison rows, including FCC block counts and the source of reported speeds.
- [x] Add a 23-ISP curated catalog, provider-specific public pricing parsers and background pricing warmup. Preserve observation timestamps, parser versions and source URLs.
- [x] Add durable caching for geocoding, availability and pricing, plus browser stale-while-revalidate caching and per-stage timings.
- [x] Use Photon for autocomplete with Census fallback and expose a separate Census address resolve endpoint.
- [x] Supply the full-viewport results UI with row models, density modes, per-service counts, filters and sort orders.
- [x] Add a Denver smoke test for health, catalog, suggestions, address resolution and provider search.

## Integration checks

- [x] Verify all five routes against a running Saker build and exercise the full-viewport results table in Falco.

## Roadmap

- [ ] Integrate direct ISP checkout and qualification APIs for exact-address availability, plan eligibility and quotes.
- [ ] Ingest nationwide FCC BDC and Fabric data offline for location-level coverage and maximum advertised speeds.
- [ ] Add Playwright browser tests for autocomplete, keyboard navigation, table controls and stale-result refresh.
- [ ] Expand smoke coverage to known addresses served by national and regional providers.
