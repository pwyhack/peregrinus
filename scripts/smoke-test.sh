#!/usr/bin/env bash
set -euo pipefail

SAKER_API_URL="${SAKER_API_URL:-http://127.0.0.1:1314}"
base="${SAKER_API_URL%/}"
address='{"address":"1437 Bannock St, Denver, CO 80202"}'

check() {
  local path="$1" assertions="$2" response
  shift 2
  echo "Checking ${path}"
  response=$(curl --fail --silent --show-error --connect-timeout 5 --max-time 90 "$@" "$base$path")
  python3 -E -c "import json, sys
from urllib.parse import urlsplit
data = json.load(sys.stdin)
$assertions" <<< "$response"
}

check /healthz 'assert isinstance(data, dict) and data.get("ok") is True, "expected a healthy API"'

check /v1/providers/catalog '
assert isinstance(data, list) and len({p["provider_key"] for p in data}) >= 20, "expected at least 20 distinct ISPs"'

check '/v1/search/address/suggest?q=1437%20Bannock%20St%20Denver' '
assert isinstance(data, list) and data and data[0]["address"].strip(), "expected an address suggestion"'

post=(--header 'Content-Type: application/json' --data "$address")
check /v1/search/address/resolve '
assert data["matched_address"].strip(), "missing matched address"
geoid = data["location"]["census_block_geoid"]
assert isinstance(geoid, str) and len(geoid) == 15 and geoid.isascii() and geoid.isdigit(), "expected a Census block GEOID"' "${post[@]}"

check /v1/search/address '
providers = data["providers"]
assert isinstance(providers, list) and len(providers) == data["summary"]["provider_count"] >= 1, "invalid provider count"
total_ms = data["timings"]["total_ms"]
assert type(total_ms) in (float, int) and total_ms >= 0, "invalid total_ms"
tiers = {"checkout_confirmed", "fcc_location_derived", "fcc_block_likely", "public_pricing_only", "unknown"}
for provider in providers:
    assert provider["confidence_tier"] in tiers, "invalid confidence tier"
    url = provider["checkout_url"]
    if url is not None:
        assert isinstance(url, str) and urlsplit(url).scheme in {"http", "https"} and urlsplit(url).hostname, "invalid checkout URL"' "${post[@]}"

echo "All five API checks passed."
