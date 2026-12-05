use std::collections::HashSet;
use std::time::Duration;

use reqwest::{Client, RequestBuilder};
use serde::{Deserialize, de::DeserializeOwned};

use crate::model::{AddressSuggestion, GeocodedLocation, SearchError, upstream_error};

const PHOTON_URL: &str = "https://photon.komoot.io/api/";
const CENSUS_LOCATIONS: &str = "https://geocoding.geo.census.gov/geocoder/locations/onelineaddress";
const CENSUS_GEOGRAPHIES: &str =
    "https://geocoding.geo.census.gov/geocoder/geographies/onelineaddress";
const CENSUS_COORDINATES_GEOGRAPHIES: &str =
    "https://geocoding.geo.census.gov/geocoder/geographies/coordinates";
const LIMIT: usize = 6;

#[derive(Debug, Clone, PartialEq)]
pub struct GeocodedAddress {
    pub matched_address: String,
    pub location: GeocodedLocation,
}

async fn request_json<T: DeserializeOwned>(
    request: RequestBuilder,
    source: &str,
) -> Result<T, SearchError> {
    let response = request
        .send()
        .await
        .map_err(|error| upstream_error(source, &error))?;
    if !response.status().is_success() {
        return Err(SearchError::Upstream {
            source_name: source.into(),
            message: response.status().to_string(),
        });
    }
    response
        .json()
        .await
        .map_err(|error| upstream_error(source, &error))
}

/// # Errors
/// Returns `SearchError::Upstream` if Photon fails or returns invalid data.
pub async fn suggest_addresses_photon(
    client: &Client,
    query: &str,
) -> Result<Vec<AddressSuggestion>, SearchError> {
    let request = client
        .get(PHOTON_URL)
        .query(&[
            ("q", query),
            ("limit", "6"),
            ("lang", "en"),
            ("bbox", "-125.0,24.0,-66.0,50.0"),
        ])
        .timeout(Duration::from_secs(3));
    let collection: PhotonCollection = request_json(request, "Photon").await?;
    collection.suggestions()
}

#[derive(Deserialize)]
struct PhotonCollection {
    features: Vec<PhotonFeature>,
}

#[derive(Deserialize)]
struct PhotonFeature {
    geometry: PhotonPoint,
    properties: PhotonAddress,
}

#[derive(Deserialize)]
struct PhotonPoint {
    coordinates: [f64; 2],
}

#[derive(Deserialize)]
struct PhotonAddress {
    housenumber: Option<String>,
    street: Option<String>,
    name: Option<String>,
    city: Option<String>,
    town: Option<String>,
    village: Option<String>,
    state: Option<String>,
    postcode: Option<String>,
    countrycode: Option<String>,
    country: Option<String>,
}

fn trimmed(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

impl PhotonAddress {
    fn is_us(&self, lon: f64, lat: f64) -> bool {
        let code = trimmed(self.countrycode.as_deref());
        let country = trimmed(self.country.as_deref());
        code.is_some_and(|s| s.eq_ignore_ascii_case("US"))
            || country.is_some_and(|s| s.to_ascii_lowercase().contains("united states"))
            || (code.is_none() && (-125.0..=-66.0).contains(&lon) && (24.0..=50.0).contains(&lat))
    }

    fn address_line(&self) -> String {
        let street = trimmed(self.street.as_deref()).or_else(|| trimmed(self.name.as_deref()));
        let street = [trimmed(self.housenumber.as_deref()), street]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        let city = trimmed(self.city.as_deref())
            .or_else(|| trimmed(self.town.as_deref()))
            .or_else(|| trimmed(self.village.as_deref()));
        let region = [
            trimmed(self.state.as_deref()),
            trimmed(self.postcode.as_deref()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
        let mut parts: Vec<_> = [Some(street.as_str()), city, Some(region.as_str())]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect();
        parts.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        parts.join(", ")
    }
}

impl PhotonCollection {
    fn suggestions(self) -> Result<Vec<AddressSuggestion>, SearchError> {
        let mut seen = HashSet::new();
        let mut suggestions = Vec::new();
        for feature in self.features {
            let [longitude, latitude] = feature.geometry.coordinates;
            if !(-180.0..=180.0).contains(&longitude) || !(-90.0..=90.0).contains(&latitude) {
                return Err(SearchError::Upstream {
                    source_name: "Photon".into(),
                    message: "Invalid point coordinates".into(),
                });
            }
            if !feature.properties.is_us(longitude, latitude) {
                continue;
            }
            let address = feature.properties.address_line();
            if !address.is_empty() && seen.insert(address.to_lowercase()) {
                suggestions.push(AddressSuggestion {
                    address,
                    latitude,
                    longitude,
                    source: "photon".into(),
                });
                if suggestions.len() == LIMIT {
                    break;
                }
            }
        }
        Ok(suggestions)
    }
}

fn census_request(client: &Client, endpoint: &str, address: &str) -> RequestBuilder {
    client.get(endpoint).query(&[
        ("address", address),
        ("benchmark", "Public_AR_Current"),
        ("format", "json"),
    ])
}

/// # Errors
/// Returns `SearchError::Upstream` if the Census location geocoder fails.
pub async fn suggest_addresses_census(
    client: &Client,
    query: &str,
) -> Result<Vec<AddressSuggestion>, SearchError> {
    let response: CensusResponse = request_json(
        census_request(client, CENSUS_LOCATIONS, query),
        "Census Location Geocoder",
    )
    .await?;
    Ok(response
        .result
        .address_matches
        .into_iter()
        .take(LIMIT)
        .map(|item| AddressSuggestion {
            address: item.matched_address,
            latitude: item.coordinates.y,
            longitude: item.coordinates.x,
            source: "census".into(),
        })
        .collect())
}

/// # Errors
/// Returns `SearchError::AddressNotFound` for an empty match list or `SearchError::Upstream`
/// if the Census geographies request fails.
pub async fn geocode_census_authoritative(
    client: &Client,
    address: &str,
) -> Result<GeocodedAddress, SearchError> {
    let request = census_request(client, CENSUS_GEOGRAPHIES, address)
        .query(&[("vintage", "Current_Current")]);
    let response: CensusResponse = request_json(request, "Census Geocoder").await?;
    response.first_match()
}

/// Look up the 2020 Census block GEOID for an exact latitude/longitude coordinate pair.
///
/// # Errors
/// Returns `SearchError::Upstream` if the Census coordinates geocoder request fails.
pub async fn census_block_for_coordinates(
    client: &Client,
    latitude: f64,
    longitude: f64,
) -> Result<Option<String>, SearchError> {
    let x = longitude.to_string();
    let y = latitude.to_string();
    let request = client.get(CENSUS_COORDINATES_GEOGRAPHIES).query(&[
        ("x", x.as_str()),
        ("y", y.as_str()),
        ("benchmark", "Public_AR_Current"),
        ("vintage", "Current_Current"),
        ("format", "json"),
    ]);
    let response: CensusCoordinatesGeoResponse =
        request_json(request, "Census Coordinates Geocoder").await?;
    Ok(extract_block_geoid(response.result.geographies))
}

/// Geocode a U.S. address via Census `onelineaddress` with Photon + Census coordinates fallback
/// for rural, unincorporated, or newly built addresses missing from Census TIGER address ranges.
///
/// # Errors
/// Returns `SearchError::AddressNotFound` if neither Census nor Photon finds a U.S. match, or
/// `SearchError::Upstream` when upstream lookups fail.
pub async fn geocode_address(
    client: &Client,
    address: &str,
) -> Result<GeocodedAddress, SearchError> {
    match geocode_census_authoritative(client, address).await {
        Ok(mut geocoded) => {
            if geocoded.location.census_block_geoid.is_none() {
                geocoded.location.census_block_geoid = census_block_for_coordinates(
                    client,
                    geocoded.location.latitude,
                    geocoded.location.longitude,
                )
                .await
                .ok()
                .flatten();
            }
            Ok(geocoded)
        }
        Err(census_error) => {
            if let Ok(suggestions) = suggest_addresses_photon(client, address).await
                && let Some(best) = suggestions.into_iter().next()
            {
                let census_block_geoid =
                    census_block_for_coordinates(client, best.latitude, best.longitude)
                        .await
                        .ok()
                        .flatten();
                return Ok(GeocodedAddress {
                    matched_address: best.address,
                    location: GeocodedLocation {
                        latitude: best.latitude,
                        longitude: best.longitude,
                        census_block_geoid,
                    },
                });
            }
            Err(census_error)
        }
    }
}

#[derive(Deserialize)]
struct CensusResponse {
    result: CensusResult,
}

#[derive(Deserialize)]
struct CensusCoordinatesGeoResponse {
    result: CensusCoordinatesGeoResult,
}

#[derive(Deserialize)]
struct CensusCoordinatesGeoResult {
    geographies: Option<CensusGeographies>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CensusResult {
    address_matches: Vec<CensusMatch>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CensusMatch {
    matched_address: String,
    coordinates: CensusCoordinates,
    geographies: Option<CensusGeographies>,
}

#[derive(Deserialize)]
struct CensusCoordinates {
    x: f64,
    y: f64,
}

#[derive(Deserialize, Default)]
struct CensusGeographies {
    #[serde(default, rename = "2020 Census Blocks")]
    blocks_2020: Vec<CensusBlock>,
    #[serde(default, rename = "Census Blocks")]
    blocks: Vec<CensusBlock>,
}

#[derive(Deserialize)]
struct CensusBlock {
    #[serde(rename = "GEOID")]
    geoid: String,
}

fn extract_block_geoid(geographies: Option<CensusGeographies>) -> Option<String> {
    geographies
        .and_then(|geo| {
            geo.blocks_2020
                .into_iter()
                .chain(geo.blocks)
                .find(|block| !block.geoid.trim().is_empty())
        })
        .map(|block| block.geoid)
}

impl CensusResponse {
    fn first_match(self) -> Result<GeocodedAddress, SearchError> {
        let item = self
            .result
            .address_matches
            .into_iter()
            .next()
            .ok_or(SearchError::AddressNotFound)?;
        let census_block_geoid = extract_block_geoid(item.geographies);
        Ok(GeocodedAddress {
            matched_address: item.matched_address,
            location: GeocodedLocation {
                latitude: item.coordinates.y,
                longitude: item.coordinates.x,
                census_block_geoid,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn photon_formats_filters_and_deduplicates() {
        let point = |coords: [f64; 2], props| json!({"type":"Feature", "geometry":{"type":"Point", "coordinates":coords}, "properties":props});
        let coords = [-105.0, 39.75];
        let data = json!({"type":"FeatureCollection", "features":[
            point(coords, json!({"countrycode":"us","housenumber":"123","street":" Main St ","city":"Denver","state":"CO","postcode":"80202"})),
            point(coords, json!({"country":"United States of America","housenumber":"123","street":"MAIN ST","town":"Denver","state":"CO","postcode":"80202"})),
            point([-79.0, 44.0], json!({"countrycode":"CA","name":"Canadian road"})),
            point([-1.0, 52.0], json!({"name":"Outside bounds"})),
            point(coords, json!({"countrycode":"US"})),
            point(coords, json!({"name":"Depot","village":"Franktown"}))
        ]});
        let collection: PhotonCollection = serde_json::from_value(data).unwrap();
        let suggestions = collection.suggestions().unwrap();
        assert_eq!(suggestions.len(), 2);
        assert_eq!(
            suggestions[0],
            AddressSuggestion {
                address: "123 Main St, Denver, CO 80202".into(),
                latitude: coords[1],
                longitude: coords[0],
                source: "photon".into()
            }
        );
        assert_eq!(suggestions[1].address, "Depot, Franktown");
    }

    #[test]
    fn census_extracts_coordinates_and_block() {
        for geographies in [
            json!({"2020 Census Blocks":[{"GEOID":"080310001001001"}], "Census Blocks":[{"GEOID":"other"}]}),
            json!({"2020 Census Blocks":[], "Census Blocks":[{"GEOID":"080310001001001"}]}),
        ] {
            let response: CensusResponse = serde_json::from_value(json!({"result":{"addressMatches":[{
                "matchedAddress":"123 MAIN ST, DENVER, CO", "coordinates":{"x":-105.0,"y":39.75}, "geographies":geographies
            }]}})).unwrap();
            assert_eq!(
                response.first_match().unwrap(),
                GeocodedAddress {
                    matched_address: "123 MAIN ST, DENVER, CO".into(),
                    location: GeocodedLocation {
                        latitude: 39.75,
                        longitude: -105.0,
                        census_block_geoid: Some("080310001001001".into())
                    }
                }
            );
        }
    }

    #[test]
    fn census_empty_matches_are_address_not_found() {
        let response: CensusResponse =
            serde_json::from_value(json!({"result":{"addressMatches":[]}})).unwrap();
        assert_eq!(response.first_match(), Err(SearchError::AddressNotFound));
    }

    #[test]
    fn census_coordinates_extracts_block_geoid_and_handles_empty() {
        let response: CensusCoordinatesGeoResponse = serde_json::from_value(json!({
            "result": {
                "geographies": {
                    "2020 Census Blocks": [{"GEOID": "080459518021028"}],
                    "Census Blocks": []
                }
            }
        }))
        .unwrap();
        assert_eq!(
            extract_block_geoid(response.result.geographies),
            Some("080459518021028".into())
        );

        let fallback: CensusCoordinatesGeoResponse = serde_json::from_value(json!({
            "result": {
                "geographies": {
                    "2020 Census Blocks": [],
                    "Census Blocks": [{"GEOID": "080459518021028"}]
                }
            }
        }))
        .unwrap();
        assert_eq!(
            extract_block_geoid(fallback.result.geographies),
            Some("080459518021028".into())
        );

        let empty: CensusCoordinatesGeoResponse =
            serde_json::from_value(json!({"result": {"geographies": {}}})).unwrap();
        assert_eq!(extract_block_geoid(empty.result.geographies), None);
    }
}
