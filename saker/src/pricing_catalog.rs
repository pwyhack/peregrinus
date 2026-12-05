use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::model::{
    InternetPlan, InternetProvider, PriceBasis, ServiceType, SpeedBasis, provider_key,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogSummaryEntry {
    pub provider_key: String,
    pub display_name: String,
    pub service_types: Vec<ServiceType>,
    pub checkout_url: String,
    pub plan_count: usize,
    pub last_verified: String,
}

#[derive(Deserialize)]
struct CatalogProvider {
    provider_key: String,
    display_name: String,
    checkout_url: String,
    last_verified: String,
    plans: Vec<CatalogPlan>,
}

#[derive(Deserialize)]
struct CatalogPlan {
    name: String,
    service_type: ServiceType,
    downstream_mbps: u32,
    upstream_mbps: u32,
    monthly_price_usd: f32,
    promo_months: Option<u8>,
    equipment_fee_usd: Option<f32>,
    install_fee_usd: Option<f32>,
    data_cap_gb: Option<u32>,
    unlimited_data: Option<bool>,
    contract_required: Option<bool>,
    source_url: String,
    notes: Vec<String>,
}

impl CatalogPlan {
    fn internet_plan(&self) -> InternetPlan {
        let mut notes = self.notes.clone();
        notes.push(
            "Public broadband label reference; verify exact address pricing at provider checkout."
                .into(),
        );
        InternetPlan {
            name: self.name.clone(),
            downstream_mbps: Some(self.downstream_mbps),
            upstream_mbps: Some(self.upstream_mbps),
            speed_basis: SpeedBasis::PublicPlan,
            monthly_price_usd: Some(self.monthly_price_usd),
            price_basis: PriceBasis::PublicCatalog,
            promo_months: self.promo_months,
            equipment_fee_usd: self.equipment_fee_usd,
            install_fee_usd: self.install_fee_usd,
            data_cap_gb: self.data_cap_gb,
            unlimited_data: self.unlimited_data,
            contract_required: self.contract_required,
            observed_at: None,
            parser_version: Some("catalog-v1".into()),
            source_url: Some(self.source_url.clone()),
            notes,
        }
    }
}

fn catalog() -> &'static [CatalogProvider] {
    static CATALOG: OnceLock<Vec<CatalogProvider>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("../data/provider_plans.json"))
            .expect("embedded provider catalog must match the catalog schema")
    })
}

fn entry_for(name: &str) -> Option<&'static CatalogProvider> {
    let key = provider_key(name);
    catalog().iter().find(|entry| entry.provider_key == key)
}

#[must_use]
pub fn catalog_summary() -> Vec<CatalogSummaryEntry> {
    catalog()
        .iter()
        .map(|entry| {
            let mut service_types = Vec::new();
            for plan in &entry.plans {
                if !service_types.contains(&plan.service_type) {
                    service_types.push(plan.service_type.clone());
                }
            }
            CatalogSummaryEntry {
                provider_key: entry.provider_key.clone(),
                display_name: entry.display_name.clone(),
                service_types,
                checkout_url: entry.checkout_url.clone(),
                plan_count: entry.plans.len(),
                last_verified: entry.last_verified.clone(),
            }
        })
        .collect()
}

#[cfg(test)]
#[must_use]
pub fn checkout_url_for_provider(provider_name: &str) -> Option<String> {
    entry_for(provider_name).map(|entry| entry.checkout_url.clone())
}

pub fn enrich_providers_with_catalog(providers: &mut [InternetProvider]) {
    for provider in providers {
        let Some(entry) = entry_for(&provider.name) else {
            continue;
        };
        provider
            .checkout_url
            .get_or_insert_with(|| entry.checkout_url.clone());
        let exact = entry
            .plans
            .iter()
            .any(|plan| plan.service_type == provider.service_type);
        for plan in &entry.plans {
            if exact && plan.service_type != provider.service_type {
                continue;
            }
            let plan = plan.internet_plan();
            if !provider.plans.contains(&plan) {
                provider.plans.push(plan);
            }
        }
        provider.badges.push("public plan catalog".into());
        provider.badges.sort_unstable();
        provider.badges.dedup();
    }
}

#[cfg(test)]
pub(super) fn sample_provider(name: &str, service_type: ServiceType) -> InternetProvider {
    use crate::model::{Availability, ConfidenceTier, ProviderEvidence, ProviderSource};
    InternetProvider {
        name: name.into(),
        service_type,
        availability: Availability::Likely,
        confidence_tier: ConfidenceTier::FccBlockLikely,
        availability_confidence: 75,
        availability_evidence: String::new(),
        evidence: ProviderEvidence::default(),
        headline: String::new(),
        checkout_url: None,
        plans: vec![],
        source: ProviderSource {
            label: "Availability fixture".into(),
            url: None,
        },
        badges: vec![],
        notes: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn all_providers_have_valid_residential_plans() {
        let expected = "xfinity spectrum att verizon tmobile cox frontier optimum astound googlefiber quantum centurylink brightspeed earthlink kinetic mediacom metronet sparklight wow ziply starlink hughesnet viasat";
        let summaries = catalog_summary();
        assert_eq!(summaries.len(), 23);
        let keys: BTreeSet<_> = summaries
            .iter()
            .map(|entry| entry.provider_key.as_str())
            .collect();
        assert_eq!(keys, expected.split_whitespace().collect());
        for entry in catalog() {
            assert_eq!(provider_key(&entry.display_name), entry.provider_key);
            assert!((2..=4).contains(&entry.plans.len()));
            assert!(
                reqwest::Url::parse(&entry.checkout_url)
                    .is_ok_and(|url| url.scheme() == "https" && url.has_host())
            );
            for plan in &entry.plans {
                assert!(
                    reqwest::Url::parse(&plan.source_url)
                        .is_ok_and(|url| url.scheme() == "https" && url.has_host())
                );
                assert!(
                    plan.downstream_mbps > 0
                        && plan.upstream_mbps > 0
                        && plan.monthly_price_usd > 0.0
                );
            }
        }
    }

    #[test]
    fn aliases_resolve_plans_and_checkout() {
        for (alias, key) in [
            ("Charter Communications", "spectrum"),
            ("Comcast Cable", "xfinity"),
            ("Space Exploration Technologies", "starlink"),
            ("Windstream", "kinetic"),
            ("Altice USA", "optimum"),
        ] {
            let mut providers = [sample_provider(alias, ServiceType::Unknown)];
            enrich_providers_with_catalog(&mut providers);
            assert_eq!(providers[0].checkout_url, checkout_url_for_provider(key));
            assert_eq!(checkout_url_for_provider(alias), providers[0].checkout_url);
            assert_eq!(
                providers[0].plans.len(),
                entry_for(key).unwrap().plans.len()
            );
        }
    }

    #[test]
    fn enrichment_is_scoped_by_availability_and_technology() {
        let unknown = sample_provider("Unlisted ISP", ServiceType::Cable);
        let mut providers = [
            sample_provider("CenturyLink", ServiceType::Dsl),
            unknown.clone(),
        ];
        enrich_providers_with_catalog(&mut providers);
        let p = &providers[0];
        assert!(p.checkout_url.is_some());
        assert_eq!(p.plans.len(), 1);
        assert_eq!(p.plans[0].price_basis, PriceBasis::PublicCatalog);
        assert_eq!(p.plans[0].speed_basis, SpeedBasis::PublicPlan);
        assert_eq!(p.plans[0].observed_at, None);
        assert_eq!(p.plans[0].parser_version.as_deref(), Some("catalog-v1"));
        providers[0].checkout_url = Some("https://example.org/order".into());
        let prior = providers.clone();
        enrich_providers_with_catalog(&mut providers);
        assert_eq!(providers, prior);
        assert_eq!(providers[1], unknown);
    }
}
