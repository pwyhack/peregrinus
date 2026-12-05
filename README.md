# Peregrinus

Peregrinus compares residential internet providers at a U.S. address. Saker is the Rust HTTP service. Falco is the Next.js search interface.

## Run locally

From the repository root, start Saker in one terminal and Falco in another.

```sh
(cd saker && cargo run)
```

```sh
(cd falco && bun install --frozen-lockfile && bun run dev)
```

Open `http://localhost:1313`. The browser calls Saker at `http://127.0.0.1:1314` by default. Export backend settings in the shell that starts Saker. Set `NEXT_PUBLIC_SAKER_API_URL` before starting or building Falco to change the browser’s API origin. [Environment variables](.env.example)

## HTTP API contract

| Method | Path | Result |
| --- | --- | --- |
| GET | `/healthz` | Server health as `{"ok":true}` |
| GET | `/v1/search/address/suggest?q=…` | Address suggestions with coordinates and geocoder source |
| POST | `/v1/search/address/resolve` | Census-matched address, coordinates and Census block GEOID when available |
| POST | `/v1/search/address` | Providers, plans, local evidence, summary, cache hits and timings |
| GET | `/v1/providers/catalog` | Curated providers, service types, checkout links and plan counts |

Both POST routes accept JSON of the form `{"address":"1437 Bannock St, Denver, CO 80202"}`. Errors return an HTTP error status and a JSON `error` message.

## Search data and freshness

The five-route contract above describes the integrated release. Run the smoke test below to check which routes your Saker build serves.

Photon supplies autocomplete suggestions with Census as a fallback. Census resolves the final U.S. address. Saker uses FCC Broadband Data Collection records from ArcGIS to report service within the matched block. With `BROADBANDMAP_API_KEY` configured, BroadbandMap supplies location evidence and maximum advertised speeds. Each result identifies the basis for its speed and availability. Only address qualification at checkout warrants the checkout-confirmed tier.

The curated catalog covers 23 ISPs. Provider-specific parsers warm live public pricing in the background. Plan records distinguish catalog prices, live public observations and checkout quotes. Extra pricing sources use semicolon-separated `Provider|service_type|https://…` entries in `PEREGRINUS_PRICING_SOURCES`.

Saker caches geocoding, availability and pricing under `SAKER_CACHE_DIR`. Falco’s stale-while-revalidate client uses memory and session storage. A search is fresh for two minutes and can be displayed for up to 30 minutes while a background request refreshes it. Recent addresses use local storage.

## Verification

Run the repository checks from the root. [Agent guide](AGENTS.md) · [Cloud setup](docs/agent-environment.md)

```sh
(cd saker && cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test --all-targets)
(cd falco && bun install --frozen-lockfile && bun run lint && bun run build)
```

With Saker running, execute `./scripts/smoke-test.sh` to exercise all five routes using Denver City Hall. The address checks need access to the upstream geocoding and availability services. Set `SAKER_API_URL` to check a different running instance.
