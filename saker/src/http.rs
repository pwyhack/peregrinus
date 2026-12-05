use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header::CACHE_CONTROL},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use tower_http::{cors::CorsLayer, trace::TraceLayer};

use crate::{
    pricing_catalog::CatalogSummaryEntry,
    saker_core::{
        AddressQuery, AddressSuggestion, ProviderAggregator, ProviderSearchResult, ResolvedAddress,
        SearchError,
    },
};

#[derive(Debug, Clone, Default)]
pub struct AppState {
    aggregator: ProviderAggregator,
}

impl AppState {
    #[cfg(test)]
    #[must_use]
    pub fn with_aggregator(aggregator: ProviderAggregator) -> Self {
        Self { aggregator }
    }
}

pub fn router() -> Router {
    router_with_state(AppState::default())
}

pub fn router_with_state(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/v1/providers/catalog", get(list_catalog))
        .route("/v1/search/address/suggest", get(suggest_address))
        .route("/v1/search/address/resolve", post(resolve_address))
        .route("/v1/search/address", post(search_address))
        .layer(TraceLayer::new_for_http())
        .layer(CorsLayer::permissive())
        .with_state(state)
}

async fn healthz() -> Json<HealthResponse> {
    Json(HealthResponse { ok: true })
}

async fn list_catalog(
    State(state): State<AppState>,
) -> (HeaderMap, Json<Vec<CatalogSummaryEntry>>) {
    let mut headers = HeaderMap::new();
    headers.insert(
        CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=300"),
    );
    (headers, Json(state.aggregator.catalog_summary()))
}

async fn suggest_address(
    State(state): State<AppState>,
    Query(query): Query<SuggestQuery>,
) -> Result<(HeaderMap, Json<Vec<AddressSuggestion>>), ApiError> {
    let suggestions = state
        .aggregator
        .suggest_addresses(&AddressQuery { address: query.q })
        .await
        .map_err(ApiError::from)?;
    let mut headers = HeaderMap::new();
    headers.insert(
        CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=60, stale-while-revalidate=300"),
    );

    Ok((headers, Json(suggestions)))
}

async fn resolve_address(
    State(state): State<AppState>,
    Json(query): Json<AddressQuery>,
) -> Result<Json<ResolvedAddress>, ApiError> {
    let resolved = state
        .aggregator
        .resolve_address(&query)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(resolved))
}

async fn search_address(
    State(state): State<AppState>,
    Json(query): Json<AddressQuery>,
) -> Result<(HeaderMap, Json<ProviderSearchResult>), ApiError> {
    let result = state
        .aggregator
        .search(&query)
        .await
        .map_err(ApiError::from)?;

    if !result.caveats.is_empty() {
        tracing::info!(address = %result.address, caveats = ?result.caveats, "search caveats");
    }

    let mut headers = HeaderMap::new();
    headers.insert(
        CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=30, stale-while-revalidate=300"),
    );

    Ok((headers, Json(result)))
}

#[derive(Debug, Serialize)]
struct HealthResponse {
    ok: bool,
}

#[derive(Debug, Deserialize)]
struct SuggestQuery {
    q: String,
}

#[derive(Debug, Serialize)]
struct ErrorResponse {
    error: String,
}

#[derive(Debug)]
enum ApiError {
    BadRequest(String),
    NotFound(String),
    Unavailable(String),
    BadGateway(String),
}

impl From<SearchError> for ApiError {
    fn from(value: SearchError) -> Self {
        match value {
            SearchError::EmptyAddress => Self::BadRequest(value.to_string()),
            SearchError::AddressNotFound => Self::NotFound(value.to_string()),
            SearchError::ProviderDataSourceMissing => Self::Unavailable(value.to_string()),
            SearchError::Upstream { .. } => Self::BadGateway(value.to_string()),
        }
    }
}

impl axum::response::IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        match self {
            Self::BadRequest(error) => (StatusCode::BAD_REQUEST, Json(ErrorResponse { error })),
            Self::NotFound(error) => (StatusCode::NOT_FOUND, Json(ErrorResponse { error })),
            Self::Unavailable(error) => (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(ErrorResponse { error }),
            ),
            Self::BadGateway(error) => (StatusCode::BAD_GATEWAY, Json(ErrorResponse { error })),
        }
        .into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    async fn spawn_test_server() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let state = AppState::with_aggregator(ProviderAggregator::new_in_memory(None, vec![]));
        tokio::spawn(async move {
            axum::serve(listener, router_with_state(state))
                .await
                .unwrap();
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn health_and_catalog_routes_respond_ok() {
        let base = spawn_test_server().await;
        let client = reqwest::Client::new();

        let health = client.get(format!("{base}/healthz")).send().await.unwrap();
        assert_eq!(health.status(), StatusCode::OK);
        let body: serde_json::Value = health.json().await.unwrap();
        assert_eq!(body["ok"], serde_json::json!(true));

        let catalog = client
            .get(format!("{base}/v1/providers/catalog"))
            .send()
            .await
            .unwrap();
        assert_eq!(catalog.status(), StatusCode::OK);
        let entries: Vec<CatalogSummaryEntry> = catalog.json().await.unwrap();
        assert_eq!(entries.len(), 23);
    }

    #[tokio::test]
    async fn empty_address_returns_bad_request() {
        let base = spawn_test_server().await;
        let client = reqwest::Client::new();

        let search_resp = client
            .post(format!("{base}/v1/search/address"))
            .json(&serde_json::json!({"address": "   "}))
            .send()
            .await
            .unwrap();
        assert_eq!(search_resp.status(), StatusCode::BAD_REQUEST);

        let resolve_resp = client
            .post(format!("{base}/v1/search/address/resolve"))
            .json(&serde_json::json!({"address": ""}))
            .send()
            .await
            .unwrap();
        assert_eq!(resolve_resp.status(), StatusCode::BAD_REQUEST);

        let suggest_resp = client
            .get(format!("{base}/v1/search/address/suggest?q=%20%20"))
            .send()
            .await
            .unwrap();
        assert_eq!(suggest_resp.status(), StatusCode::BAD_REQUEST);
    }
}
