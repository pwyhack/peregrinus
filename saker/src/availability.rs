use reqwest::{Client, RequestBuilder};
use serde::{Deserialize, de::DeserializeOwned};

use crate::model::{
    Availability, ConfidenceTier, GeocodedLocation, InternetPlan, InternetProvider, PriceBasis,
    ProviderEvidence, ProviderSource, SearchError, ServiceType, SpeedBasis, best_availability,
    best_service_type, format_mbps, normalize_display_provider_name, provider_names_match,
    service_label, upstream_error,
};

const BROADBAND_URL: &str = "https://broadbandmap.com/api/v1/location/internet";
const BROADBAND_SOURCE: &str = "BroadbandMap.com API";
const ARCGIS_URL: &str = "https://services8.arcgis.com/peDZJliSvYims39Q/arcgis/rest/services/FCC_Broadband_Data_Collection_December_2024_View/FeatureServer/7/query";
const ARCGIS_SOURCE: &str = "FCC BDC via ArcGIS Living Atlas";
const ARCGIS_FIELDS: &str =
    "ProviderName,Technology,TotalBSLs,ServedBSLs,UnderservedBSLs,UnservedBSLs";

async fn fetch_json<T: DeserializeOwned>(
    request: RequestBuilder,
    source: &str,
) -> Result<T, SearchError> {
    let response = request
        .send()
        .await
        .map_err(|e| upstream_error(source, &e))?;
    if !response.status().is_success() {
        return Err(SearchError::Upstream {
            source_name: source.into(),
            message: response.status().to_string(),
        });
    }
    response
        .json()
        .await
        .map_err(|e| upstream_error(source, &e))
}

#[derive(Debug, Deserialize)]
struct BroadbandMapResponse {
    providers: Vec<BroadbandMapProvider>,
}

#[derive(Debug, Deserialize)]
pub struct BroadbandMapProvider {
    name: String,
    technology: String,
    max_download_mbps: u32,
    max_upload_mbps: u32,
}

/// # Errors
/// Returns `SearchError::Upstream` if BroadbandMap.com fails, returns a non-success
/// status, or sends an invalid provider response.
pub async fn fetch_broadband_map_providers(
    client: &Client,
    api_key: &str,
    location: &GeocodedLocation,
) -> Result<Vec<InternetProvider>, SearchError> {
    if api_key.trim().is_empty() {
        return Err(SearchError::ProviderDataSourceMissing);
    }
    let request = client.get(BROADBAND_URL).bearer_auth(api_key).query(&[
        ("lat", location.latitude.to_string()),
        ("lng", location.longitude.to_string()),
        ("service_type", "residential".into()),
    ]);
    let response: BroadbandMapResponse = fetch_json(request, BROADBAND_SOURCE).await?;
    let mut providers = Vec::new();
    for record in response.providers {
        merge_provider(
            &mut providers,
            map_broadband_map_provider(&record, location),
        );
    }
    Ok(providers)
}

fn map_broadband_map_provider(
    record: &BroadbandMapProvider,
    location: &GeocodedLocation,
) -> InternetProvider {
    let service_type = match record.technology.trim().to_ascii_lowercase().as_str() {
        "fiber" => ServiceType::Fiber,
        "cable" => ServiceType::Cable,
        "dsl" => ServiceType::Dsl,
        "fixed wireless" => ServiceType::FixedWireless,
        "satellite" | "gso satellite" | "leo satellite" => ServiceType::Satellite,
        _ => ServiceType::Unknown,
    };
    let name = normalize_display_provider_name(&record.name);
    let label = service_label(&service_type);
    let plan = availability_plan(
        format!("Reported maximum {label} offering"),
        Some(record.max_download_mbps),
        Some(record.max_upload_mbps),
        SpeedBasis::ReportedMaximum,
        "Maximum advertised speeds reported for this location.".into(),
    );
    InternetProvider {
        headline: format!(
            "{name} reports residential {} service up to {} down / {} up.",
            record.technology,
            format_mbps(record.max_download_mbps),
            format_mbps(record.max_upload_mbps)
        ),
        name,
        service_type,
        availability: Availability::Likely,
        confidence_tier: ConfidenceTier::FccLocationDerived,
        availability_confidence: 90,
        availability_evidence: "BroadbandMap.com FCC-derived location lookup".into(),
        evidence: ProviderEvidence {
            source: BROADBAND_SOURCE.into(),
            technology_label: Some(record.technology.clone()),
            block_geoid: location.census_block_geoid.clone(),
            ..ProviderEvidence::default()
        },
        checkout_url: None,
        plans: vec![plan],
        source: ProviderSource {
            label: BROADBAND_SOURCE.into(),
            url: Some("https://broadbandmap.com/developers/".into()),
        },
        badges: vec!["FCC-derived".into(), label.into()],
        notes: vec!["Confirm service and pricing with the provider at the exact address.".into()],
    }
}

fn availability_plan(
    name: String,
    downstream_mbps: Option<u32>,
    upstream_mbps: Option<u32>,
    speed_basis: SpeedBasis,
    note: String,
) -> InternetPlan {
    InternetPlan {
        name,
        downstream_mbps,
        upstream_mbps,
        speed_basis,
        monthly_price_usd: None,
        price_basis: PriceBasis::Unknown,
        promo_months: None,
        equipment_fee_usd: None,
        install_fee_usd: None,
        data_cap_gb: None,
        unlimited_data: None,
        contract_required: None,
        observed_at: None,
        parser_version: None,
        source_url: None,
        notes: vec![note],
    }
}

#[derive(Debug, Deserialize)]
struct ArcgisResponse {
    features: Vec<ArcgisFeature>,
    #[serde(default, rename = "exceededTransferLimit")]
    exceeded_transfer_limit: bool,
}

#[derive(Debug, Deserialize)]
pub struct ArcgisFeature {
    attributes: ArcgisBdcRecord,
}

#[derive(Debug, Deserialize)]
pub struct ArcgisBdcRecord {
    #[serde(rename = "ProviderName")]
    provider_name: String,
    #[serde(rename = "Technology")]
    technology: u16,
    #[serde(rename = "TotalBSLs")]
    total_bsls: u32,
    #[serde(rename = "ServedBSLs")]
    served_bsls: u32,
    #[serde(rename = "UnderservedBSLs")]
    underserved_bsls: u32,
    #[serde(rename = "UnservedBSLs")]
    unserved_bsls: u32,
}

fn block_filter(geoid: &str) -> Result<String, SearchError> {
    if geoid.is_empty() || !geoid.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(SearchError::Upstream {
            source_name: ARCGIS_SOURCE.into(),
            message: "Invalid Census block GEOID".into(),
        });
    }
    Ok(format!("GEOID = '{geoid}'"))
}

/// # Errors
/// Returns `SearchError::Upstream` for an invalid GEOID, a failed request, or an
/// invalid `ArcGIS` FCC BDC response.
pub async fn fetch_arcgis_bdc_block_providers(
    client: &Client,
    census_block_geoid: &str,
) -> Result<Vec<InternetProvider>, SearchError> {
    let filter = block_filter(census_block_geoid)?;
    let mut features = Vec::new();
    loop {
        let offset = features.len().to_string();
        let request = client.get(ARCGIS_URL).query(&[
            ("f", "json"),
            ("where", &filter),
            ("outFields", ARCGIS_FIELDS),
            ("returnGeometry", "false"),
            ("resultOffset", &offset),
            ("resultRecordCount", "1000"),
        ]);
        let page: ArcgisResponse = fetch_json(request, ARCGIS_SOURCE).await?;
        if page.exceeded_transfer_limit && page.features.is_empty() {
            return Err(SearchError::Upstream {
                source_name: ARCGIS_SOURCE.into(),
                message: "Empty ArcGIS page before end of results".into(),
            });
        }
        features.extend(page.features);
        if !page.exceeded_transfer_limit {
            break;
        }
    }
    Ok(map_arcgis_bdc_records(&features, census_block_geoid))
}

fn arcgis_technology(code: u16) -> (ServiceType, &'static str) {
    match code {
        10 => (ServiceType::Dsl, "copper wire"),
        40 => (ServiceType::Cable, "cable"),
        50 => (ServiceType::Fiber, "fiber"),
        60 => (ServiceType::Satellite, "geostationary satellite"),
        61 => (ServiceType::Satellite, "low earth orbit satellite"),
        70 => (ServiceType::FixedWireless, "unlicensed fixed wireless"),
        71 => (ServiceType::FixedWireless, "licensed fixed wireless"),
        72 => (
            ServiceType::FixedWireless,
            "licensed-by-rule fixed wireless",
        ),
        _ => (ServiceType::Unknown, "internet"),
    }
}

#[must_use]
pub fn map_arcgis_bdc_records(
    features: &[ArcgisFeature],
    block_geoid: &str,
) -> Vec<InternetProvider> {
    let mut providers = Vec::new();
    for feature in features {
        merge_provider(
            &mut providers,
            map_arcgis_record(&feature.attributes, block_geoid),
        );
    }
    providers
}

fn map_arcgis_record(record: &ArcgisBdcRecord, block_geoid: &str) -> InternetProvider {
    let (service_type, technology) = arcgis_technology(record.technology);
    let label = service_label(&service_type);
    let name = normalize_display_provider_name(&record.provider_name);
    let (down, up, basis) = if record.served_bsls > 0 {
        (Some(100), Some(20), SpeedBasis::FccServedMinimum)
    } else if record.underserved_bsls > 0 {
        (Some(25), Some(3), SpeedBasis::FccUnderservedMinimum)
    } else {
        (None, None, SpeedBasis::Unknown)
    };
    let (availability, confidence_tier, availability_confidence) = if basis == SpeedBasis::Unknown {
        (Availability::Unknown, ConfidenceTier::Unknown, 45)
    } else {
        let confidence = if record.total_bsls > 0 && record.served_bsls == record.total_bsls {
            92
        } else {
            84
        };
        (
            Availability::Likely,
            ConfidenceTier::FccBlockLikely,
            confidence,
        )
    };
    let plan = availability_plan(
        format!("FCC block-level {label} availability record"),
        down,
        up,
        basis,
        format!(
            "FCC block summary reports {} served, {} underserved and {} unserved out of {} broadband-serviceable locations.",
            record.served_bsls, record.underserved_bsls, record.unserved_bsls, record.total_bsls
        ),
    );
    InternetProvider {
        headline: format!("{name} has FCC block-level {technology} records in this Census block."),
        name,
        service_type,
        availability,
        confidence_tier,
        availability_confidence,
        availability_evidence: "FCC BDC block-level provider report".into(),
        evidence: ProviderEvidence {
            source: ARCGIS_SOURCE.into(),
            technology_label: Some(technology.into()),
            total_bsls: Some(record.total_bsls),
            served_bsls: Some(record.served_bsls),
            underserved_bsls: Some(record.underserved_bsls),
            unserved_bsls: Some(record.unserved_bsls),
            block_geoid: Some(block_geoid.into()),
        },
        checkout_url: None,
        plans: vec![plan],
        source: ProviderSource {
            label: ARCGIS_SOURCE.into(),
            url: Some(
                "https://www.arcgis.com/home/item.html?id=e1343efcefc344709057260ee57290a0".into(),
            ),
        },
        badges: vec!["FCC BDC".into(), technology.into()],
        notes: vec!["Confirm service and pricing with the provider at the exact address.".into()],
    }
}

pub fn merge_provider(providers: &mut Vec<InternetProvider>, incoming_provider: InternetProvider) {
    let Some(existing) = providers
        .iter_mut()
        .find(|p| provider_names_match(&p.name, &incoming_provider.name))
    else {
        providers.push(incoming_provider);
        return;
    };
    existing.service_type =
        best_service_type(&existing.service_type, &incoming_provider.service_type);
    existing.availability =
        best_availability(&existing.availability, &incoming_provider.availability);
    if incoming_provider.availability_confidence > existing.availability_confidence {
        existing.availability_confidence = incoming_provider.availability_confidence;
        existing.confidence_tier = incoming_provider.confidence_tier;
        existing.availability_evidence = incoming_provider.availability_evidence;
        existing.evidence = incoming_provider.evidence;
        existing.source = incoming_provider.source;
        existing.headline = incoming_provider.headline;
    }
    if existing.checkout_url.is_none() {
        existing.checkout_url = incoming_provider.checkout_url;
    }
    for plan in incoming_provider.plans {
        if !existing.plans.contains(&plan) {
            existing.plans.push(plan);
        }
    }
    existing.badges.extend(incoming_provider.badges);
    existing.badges.sort();
    existing.badges.dedup();
    existing.notes.extend(incoming_provider.notes);
    existing.notes.sort();
    existing.notes.dedup();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const BLOCK: &str = "080310001001001";

    fn feature(name: &str, code: u16, served: u32, underserved: u32) -> Value {
        json!({"attributes":{"ProviderName":name,"Technology":code,"TotalBSLs":12,
            "ServedBSLs":served,"UnderservedBSLs":underserved,"UnservedBSLs":12-served-underserved}})
    }

    #[test]
    fn block_fixture_preserves_provider_evidence_and_speed_floors() {
        let records = [
            ("Charter Communications", "Spectrum", 40, 12, 0),
            ("Comcast Cable", "Xfinity", 40, 9, 3),
            ("Verizon", "Verizon", 71, 0, 3),
            ("T-Mobile USA", "T-Mobile", 70, 2, 2),
            ("AT&T", "AT&T", 10, 0, 0),
            ("Local Fiber", "Local Fiber", 50, 11, 0),
        ];
        let fixture =
            json!({"features":records.map(|(name, _, code, s, u)| feature(name, code, s, u))});
        let response: ArcgisResponse = serde_json::from_value(fixture).unwrap();
        let providers = map_arcgis_bdc_records(&response.features, BLOCK);
        assert_eq!(providers.len(), records.len());
        for (p, (_, expected, _, served, underserved)) in providers.iter().zip(records) {
            assert_eq!(p.name, expected);
            assert_eq!(p.evidence.source, ARCGIS_SOURCE);
            assert_eq!(p.evidence.block_geoid.as_deref(), Some(BLOCK));
            assert_eq!(p.evidence.total_bsls, Some(12));
            assert_eq!(p.evidence.served_bsls, Some(served));
            assert_eq!(p.evidence.underserved_bsls, Some(underserved));
            assert_eq!(p.evidence.unserved_bsls, Some(12 - served - underserved));
            let plan = &p.plans[0];
            let speed = (plan.downstream_mbps, plan.upstream_mbps, plan.speed_basis);
            if served + underserved == 0 {
                assert_eq!(p.confidence_tier, ConfidenceTier::Unknown);
                assert_eq!(p.availability, Availability::Unknown);
                assert_eq!(p.availability_confidence, 45);
                assert_eq!(speed, (None, None, SpeedBasis::Unknown));
            } else {
                assert_eq!(p.confidence_tier, ConfidenceTier::FccBlockLikely);
                assert_eq!(p.availability, Availability::Likely);
                assert_eq!(
                    p.availability_confidence,
                    if served == 12 { 92 } else { 84 }
                );
                assert_eq!(
                    speed,
                    if served > 0 {
                        (Some(100), Some(20), SpeedBasis::FccServedMinimum)
                    } else {
                        (Some(25), Some(3), SpeedBasis::FccUnderservedMinimum)
                    }
                );
            }
            assert_eq!(plan.price_basis, PriceBasis::Unknown);
        }
    }

    #[test]
    fn provider_merge_preserves_technologies_and_strongest_evidence() {
        let dsl = feature("BellSouth", 10, 0, 0);
        let fiber = feature("AT&T", 50, 12, 0);
        for rows in [json!([dsl, fiber, fiber]), json!([fiber, dsl, fiber])] {
            let features: Vec<ArcgisFeature> = serde_json::from_value(rows).unwrap();
            let providers = map_arcgis_bdc_records(&features, BLOCK);
            assert_eq!(providers.len(), 1);
            let p = &providers[0];
            assert_eq!(p.name, "AT&T");
            assert_eq!(p.service_type, ServiceType::Fiber);
            assert_eq!(p.confidence_tier, ConfidenceTier::FccBlockLikely);
            assert_eq!(p.evidence.technology_label.as_deref(), Some("fiber"));
            assert_eq!(p.evidence.served_bsls, Some(12));
            assert_eq!(p.plans.len(), 2);
            assert!(p.plans.iter().any(|plan| plan.name.contains("DSL")));
            assert!(p.plans.iter().any(|plan| plan.name.contains("fiber")));
            assert_eq!(p.badges.len(), 3);
            assert_eq!(p.notes.len(), 1);
        }
    }

    #[test]
    fn location_lookup_maps_maximum_and_confidence() {
        let record = BroadbandMapProvider {
            name: "Comcast Cable".into(),
            technology: "Cable".into(),
            max_download_mbps: 1200,
            max_upload_mbps: 100,
        };
        let point = GeocodedLocation {
            latitude: 39.75,
            longitude: -105.0,
            census_block_geoid: Some(BLOCK.into()),
        };
        let provider = map_broadband_map_provider(&record, &point);
        assert_eq!(provider.name, "Xfinity");
        assert_eq!(provider.confidence_tier, ConfidenceTier::FccLocationDerived);
        assert_eq!(provider.availability_confidence, 90);
        assert_eq!(provider.availability, Availability::Likely);
        assert_eq!(
            provider.evidence,
            ProviderEvidence {
                source: BROADBAND_SOURCE.into(),
                technology_label: Some("Cable".into()),
                block_geoid: Some(BLOCK.into()),
                ..ProviderEvidence::default()
            }
        );
        let plan = &provider.plans[0];
        assert_eq!(plan.speed_basis, SpeedBasis::ReportedMaximum);
        assert_eq!(plan.downstream_mbps, Some(1200));
        assert_eq!(plan.upstream_mbps, Some(100));
        assert_eq!(plan.price_basis, PriceBasis::Unknown);
    }

    #[test]
    fn block_filter_accepts_only_alphanumeric_ids() {
        assert_eq!(block_filter(BLOCK).unwrap(), format!("GEOID = '{BLOCK}'"));
        for invalid in ["", "08'031", "08 031"] {
            assert!(matches!(
                block_filter(invalid),
                Err(SearchError::Upstream { .. })
            ));
        }
    }
}
