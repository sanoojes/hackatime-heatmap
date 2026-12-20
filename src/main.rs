mod palette;
mod snake;
mod time;
mod utils;
mod validation;

use axum::body::Bytes;
use axum::extract::{OriginalUri, Query, Request, State};
use axum::http::{HeaderMap as AxumHeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router, ServiceExt};

use chrono::{DateTime, Datelike, NaiveDate};
use chrono_tz::Tz;

use std::collections::HashMap;
use std::fmt::Write;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use tokio::sync::Semaphore;

use tower::Layer;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::compression::CompressionLayer;
use tower_http::cors::{Any, CorsLayer};
use tower_http::normalize_path::NormalizePathLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::timeout::TimeoutLayer;

use metrics::{counter, histogram};

use serde::Deserialize;

use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use utoipa_scalar::{Scalar, Servable};

use svg::Document;
use svg::node::element::{Group, Rectangle, Style, Text, Title};

use moka::future::Cache;

use crate::palette::{Color, Palette, level_index, resolve_theme_palettes};
use crate::time::{create_timezone_date, generate_date_range, process_span_into_buckets};
use crate::utils::{build_headers, format_cell_label, format_color, validate_ranges};
use crate::validation::{
    resolve_date_range, validate_heatmap_cell_size, validate_id, validate_padding,
    validate_rounding, validate_snake_cell_size, validate_snake_color, validate_snake_dot_size,
    validate_speed, validate_theme, validate_timezone,
};

const DEFAULT_ROWS: usize = 7;
const MONTH_LABEL_HEIGHT: usize = 15;
const WEEKDAY_LABEL_WIDTH: usize = 28;
const LEGEND_HEIGHT: usize = 20;
const MAX_LEGEND_BOX_SIZE: usize = 10;

const MONTH_LABELS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const WEEKDAY_LABELS: [(usize, &str); 3] = [(1, "Mon"), (3, "Wed"), (5, "Fri")];
const FONT_FAMILY: &str =
    "-apple-system,BlinkMacSystemFont,'Segoe UI','Noto Sans',Helvetica,Arial,sans-serif";

const RESPONSE_CACHE_DURATION_SECONDS: u64 = 60 * 15; // 15 minutes
const MAX_RESPONSE_CACHE_ENTRIES: u64 = 1000;
const MAX_PNG_CACHE_BYTES: u64 = 64 * 1024 * 1024; // 64 MiB
const REQUEST_CACHE_DURATION_SECONDS: u64 = 60 * 15; // 15 minutes
const MAX_REQUEST_CACHE_ENTRIES: u64 = 200;
const NEGATIVE_CACHE_DURATION_SECONDS: u64 = 60; // 1 minute
const MAX_NEGATIVE_CACHE_ENTRIES: u64 = 500;

const CACHE_HEADER: HeaderValue = HeaderValue::from_static("public, max-age=900");
const HTML_CACHE_HEADER: HeaderValue = HeaderValue::from_static("no-cache");
const IMMUTABLE_CACHE_HEADER: HeaderValue =
    HeaderValue::from_static("public, max-age=31536000, immutable");
const STATIC_CACHE_HEADER: HeaderValue = HeaderValue::from_static("public, max-age=3600");

const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_UPSTREAM_BODY_BYTES: u64 = 16 * 1024 * 1024;
const MAX_PNG_PIXELS: u64 = 16_000_000;
const STATIC_DIR_ENV: &str = "STATIC_DIR";

const TEMPLATE: &str = include_str!("template.html");

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Hackatime Heatmap",
        description = "Generate SVG/PNG heatmaps and animated snake SVGs from Hackatime coding activity.",
        license(name = "AGPL-3.0-only")
    ),
    tags(
        (name = "heatmap", description = "Heatmap image and standalone page endpoints"),
        (name = "snake", description = "Animated snake SVG endpoint"),
        (name = "meta", description = "Service metadata endpoints")
    )
)]
struct ApiDoc;

static SVG_OPTIONS: LazyLock<resvg::usvg::Options<'static>> = LazyLock::new(|| {
    let mut options = resvg::usvg::Options::default();
    options.fontdb_mut().load_system_fonts();
    options
});

#[derive(Clone)]
struct CachedIndex {
    body: Bytes,
    etag: HeaderValue,
}

impl CachedIndex {
    fn from_bytes(body: Bytes) -> Self {
        let mut hasher = DefaultHasher::new();
        body.hash(&mut hasher);
        let etag_str = format!("\"{:016x}\"", hasher.finish());
        let etag =
            HeaderValue::from_str(&etag_str).unwrap_or_else(|_| HeaderValue::from_static("\"0\""));
        Self { body, etag }
    }
}

fn color_hex(c: Color) -> String {
    format_color(c.0, c.1, c.2)
}

fn svg_to_png(svg_str: &str) -> Result<Bytes, String> {
    let tree = resvg::usvg::Tree::from_str(svg_str, &SVG_OPTIONS)
        .map_err(|e| format!("Failed to parse SVG: {}", e))?;
    let size = tree.size();
    let width = size.width().ceil() as u32;
    let height = size.height().ceil() as u32;
    if width == 0
        || height == 0
        || u64::from(width).saturating_mul(u64::from(height)) > MAX_PNG_PIXELS
    {
        return Err("Rendered image dimensions are out of range".to_string());
    }
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| "Failed to create pixmap".to_string())?;
    resvg::render(
        &tree,
        resvg::usvg::Transform::default(),
        &mut pixmap.as_mut(),
    );
    pixmap
        .encode_png()
        .map(Bytes::from)
        .map_err(|e| format!("Failed to encode PNG: {}", e))
}

#[derive(Clone)]
struct AppState {
    http_client: reqwest::Client,
    index_html: Option<CachedIndex>,
    render_semaphore: Arc<Semaphore>,
    response_cache: Cache<SvgParams, Arc<String>>,
    png_cache: Cache<SvgParams, Bytes>,
    request_cache: Cache<UserDateRange, Arc<DayBuckets>>,
    negative_cache: Cache<UserDateRange, FetchUserSpansError>,
    snake_response_cache: Cache<snake::SnakeParams, Arc<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct UserDateRange {
    id: String,
    start: DateTime<Tz>,
    end: DateTime<Tz>,
}

#[derive(Debug, Deserialize, Clone, Default, utoipa::IntoParams)]
#[serde(default)]
#[into_params(parameter_in = Query)]
struct ExtraParams {
    /// Embed the output in a standalone HTML page (`text/html`). Overrides `format=png`.
    standalone: bool,
    /// Output format for the heatmap endpoint. Slack user agents force PNG (unless `standalone=true`).
    #[param(inline)]
    format: OutputFormat,
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq, Default, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
enum OutputFormat {
    #[default]
    Svg,
    Png,
}

/// Query parameters for the `/` heatmap endpoint.
#[derive(Debug, Deserialize, PartialEq, Eq, Hash, Clone, utoipa::IntoParams)]
#[serde(default)]
#[into_params(parameter_in = Query)]
struct SvgParams {
    /// Hackatime ID, username, or Slack ID.
    #[param(required = true)]
    id: Option<String>,
    /// IANA timezone identifier (for example `America/Los_Angeles`).
    timezone: String,
    /// Cell size in pixels, 1-50.
    #[param(minimum = 1, maximum = 50, default = 10)]
    cell_size: usize,
    /// Padding between cells in pixels, 0-20.
    #[param(minimum = 0, maximum = 20, default = 3)]
    padding: usize,
    /// Cell corner rounding percentage, 0-100.
    #[param(minimum = 0, maximum = 100, default = 20)]
    rounding: u8,
    /// Palette name: `dark`, `light`, `catppuccin_dark`, `catppuccin_light`, `auto`, or `catppuccin`.
    theme: String,
    /// Three descending percentage thresholds, for example `70,30,10`.
    ranges: String,
    /// Show month, weekday, and legend labels.
    labels: bool,
    /// Calendar year (2010-2100), or `current`.
    year: Option<String>,
}

impl Default for SvgParams {
    fn default() -> Self {
        Self {
            id: None,
            timezone: "Europe/London".to_string(),
            cell_size: 10,
            padding: 3,
            rounding: 20,
            theme: "dark".to_string(),
            ranges: "70,30,10".to_string(),
            labels: false,
            year: None,
        }
    }
}

#[derive(Debug, Deserialize, Clone)]
struct RequestData {
    #[serde(default)]
    spans: Vec<Span>,
    #[serde(default)]
    error: String,
}

#[derive(Debug, Deserialize, Clone)]
struct Span {
    start_time: f64,
    end_time: f64,
    duration: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FetchUserSpansError {
    DisabledPublicStats,
    Fetch,
    Parse,
    Api,
}

impl FetchUserSpansError {
    fn message(self) -> &'static str {
        match self {
            Self::DisabledPublicStats => "User has disabled public stats",
            Self::Fetch => "Failed to fetch data",
            Self::Parse => "Failed to parse response",
            Self::Api => "Upstream API error",
        }
    }

    fn http_meta(self) -> (StatusCode, &'static str, &'static str) {
        match self {
            Self::DisabledPublicStats => (StatusCode::FORBIDDEN, "403", "disabled_public_stats"),
            Self::Fetch | Self::Parse | Self::Api => {
                (StatusCode::INTERNAL_SERVER_ERROR, "500", "upstream_failure")
            }
        }
    }
}

type DayBuckets = HashMap<NaiveDate, u32>;

#[inline(always)]
fn embed_page(svg: &str, standalone: bool) -> String {
    if !standalone {
        return svg.to_string();
    }

    TEMPLATE.replace("{{SVG_CONTENT}}", svg)
}

fn serve_index_html(index: &CachedIndex, req_headers: &AxumHeaderMap) -> Response {
    let mut headers = AxumHeaderMap::new();
    headers.insert(header::ETAG, index.etag.clone());
    headers.insert(header::CACHE_CONTROL, HTML_CACHE_HEADER);
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));

    let if_none_match = req_headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok());
    if let Some(etag_list) = if_none_match
        && let Ok(current) = index.etag.to_str()
        && etag_list
            .split(',')
            .any(|tag| tag.trim() == current || tag.trim() == "*")
    {
        return (StatusCode::NOT_MODIFIED, headers).into_response();
    }

    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    (StatusCode::OK, headers, index.body.clone()).into_response()
}

async fn static_cache_headers(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_owned();
    let mut resp = next.run(req).await;

    if !resp.status().is_success() && resp.status() != StatusCode::NOT_MODIFIED {
        return resp;
    }

    let is_html = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.starts_with("text/html"));

    let headers = resp.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );

    if is_html || path.ends_with(".html") {
        headers.insert(header::CACHE_CONTROL, HTML_CACHE_HEADER);
        headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    } else if path.starts_with("/_app/immutable/") {
        headers.insert(header::CACHE_CONTROL, IMMUTABLE_CACHE_HEADER);
    } else {
        headers.insert(header::CACHE_CONTROL, STATIC_CACHE_HEADER);
    }

    resp
}

fn bad_request(
    request_start: Instant,
    error_label: &'static str,
    message: impl Into<String>,
) -> Response {
    counter!("heatmap_http_requests_errors_total", "error" => error_label).increment(1);
    histogram!("heatmap_http_request_duration_seconds", "status" => "400")
        .record(request_start.elapsed().as_secs_f64());
    (StatusCode::BAD_REQUEST, message.into()).into_response()
}

fn internal_error(
    request_start: Instant,
    error_label: &'static str,
    message: impl Into<String>,
) -> Response {
    counter!("heatmap_http_requests_errors_total", "error" => error_label).increment(1);
    histogram!("heatmap_http_request_duration_seconds", "status" => "500")
        .record(request_start.elapsed().as_secs_f64());
    (StatusCode::INTERNAL_SERVER_ERROR, message.into()).into_response()
}

async fn fetch_user_spans(
    client: &reqwest::Client,
    user_range: &UserDateRange,
) -> Result<Vec<Span>, FetchUserSpansError> {
    counter!("heatmap_cache_misses_total", "cache" => "request").increment(1);

    let fetch_start = Instant::now();
    let mut url = reqwest::Url::parse("https://hackatime.hackclub.com").map_err(|err| {
        tracing::error!("Error building upstream URL: {:?}", err);
        counter!("heatmap_upstream_errors_total", "type" => "fetch").increment(1);
        FetchUserSpansError::Fetch
    })?;
    {
        let mut segments = url.path_segments_mut().map_err(|()| {
            tracing::error!("Error building upstream URL path");
            counter!("heatmap_upstream_errors_total", "type" => "fetch").increment(1);
            FetchUserSpansError::Fetch
        })?;
        segments
            .push("api")
            .push("v1")
            .push("users")
            .push(&user_range.id)
            .push("heartbeats")
            .push("spans");
    }
    url.query_pairs_mut()
        .append_pair("start_date", &user_range.start.to_string())
        .append_pair("end_date", &user_range.end.to_string());

    let resp = client.get(url).send().await.map_err(|err| {
        tracing::error!("Error fetching data: {:?}", err);
        counter!("heatmap_upstream_errors_total", "type" => "fetch").increment(1);
        FetchUserSpansError::Fetch
    })?;

    if resp
        .content_length()
        .is_some_and(|len| len > MAX_UPSTREAM_BODY_BYTES)
    {
        tracing::error!("Upstream response exceeds maximum size");
        counter!("heatmap_upstream_errors_total", "type" => "fetch").increment(1);
        return Err(FetchUserSpansError::Fetch);
    }

    let mut resp = resp.error_for_status().map_err(|err| {
        tracing::error!("Upstream returned an error status: {:?}", err);
        counter!("heatmap_upstream_errors_total", "type" => "fetch").increment(1);
        FetchUserSpansError::Fetch
    })?;

    // Stream chunks to enforce cap even when Transfer-Encoding: chunked omits Content-Length.
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|err| {
        tracing::error!("Error reading upstream body: {:?}", err);
        counter!("heatmap_upstream_errors_total", "type" => "fetch").increment(1);
        FetchUserSpansError::Fetch
    })? {
        if (body.len() as u64).saturating_add(chunk.len() as u64) > MAX_UPSTREAM_BODY_BYTES {
            tracing::error!("Upstream chunked response exceeds maximum size");
            counter!("heatmap_upstream_errors_total", "type" => "fetch").increment(1);
            return Err(FetchUserSpansError::Fetch);
        }
        body.extend_from_slice(&chunk);
    }

    let json_resp: RequestData = serde_json::from_slice(&body).map_err(|err| {
        tracing::error!("Error parsing JSON: {:?}", err);
        counter!("heatmap_upstream_errors_total", "type" => "parse").increment(1);
        FetchUserSpansError::Parse
    })?;

    match json_resp.error.as_str() {
        "user has disabled public stats" => {
            tracing::warn!(id = %user_range.id, "User has disabled public stats");
            counter!("heatmap_upstream_errors_total", "type" => "privacy").increment(1);
            return Err(FetchUserSpansError::DisabledPublicStats);
        }
        "" => {}
        other => {
            tracing::error!("Upstream API error: {}", other);
            counter!("heatmap_upstream_errors_total", "type" => "api").increment(1);
            return Err(FetchUserSpansError::Api);
        }
    }

    histogram!("heatmap_upstream_request_duration_seconds")
        .record(fetch_start.elapsed().as_secs_f64());
    Ok(json_resp.spans)
}

async fn get_day_buckets(
    state: &AppState,
    user_range: UserDateRange,
    tz: Tz,
) -> Result<Arc<DayBuckets>, FetchUserSpansError> {
    if let Some(err) = state.negative_cache.get(&user_range).await {
        counter!("heatmap_cache_hits_total", "cache" => "negative").increment(1);
        return Err(err);
    }

    if state.request_cache.contains_key(&user_range) {
        counter!("heatmap_cache_hits_total", "cache" => "request").increment(1);
    }

    let client = state.http_client.clone();
    let negative_cache = state.negative_cache.clone();
    let range_for_fetch = user_range.clone();

    state
        .request_cache
        .try_get_with(user_range, async move {
            let spans = match fetch_user_spans(&client, &range_for_fetch).await {
                Ok(spans) => spans,
                Err(err) => {
                    negative_cache.insert(range_for_fetch, err).await;
                    return Err(err);
                }
            };

            let mut day_buckets: DayBuckets = HashMap::new();
            for span in &spans {
                process_span_into_buckets(span, &tz, &mut day_buckets);
            }
            Ok(Arc::new(day_buckets))
        })
        .await
        .map_err(|err| *err)
}

async fn get_or_render_png(
    state: &AppState,
    params: &SvgParams,
    svg: Arc<String>,
) -> Result<Bytes, String> {
    if let Some(cached) = state.png_cache.get(params).await {
        counter!("heatmap_cache_hits_total", "cache" => "png").increment(1);
        return Ok(cached);
    }

    counter!("heatmap_cache_misses_total", "cache" => "png").increment(1);
    let semaphore = state.render_semaphore.clone();

    state
        .png_cache
        .try_get_with(params.clone(), async move {
            let _permit = semaphore
                .acquire_owned()
                .await
                .map_err(|_| "Render queue closed".to_string())?;
            tokio::task::spawn_blocking(move || svg_to_png(&svg))
                .await
                .map_err(|e| format!("PNG render task failed: {}", e))?
        })
        .await
        .map_err(|err| err.to_string())
}

fn create_svg_document(
    all_dates: &[NaiveDate],
    day_buckets: &DayBuckets,
    ranges: &[u32],
    params: &SvgParams,
) -> String {
    let cell_size = params.cell_size;
    let padding = params.padding;
    let show_labels = params.labels;

    let start_offset = all_dates
        .first()
        .map_or(0, |d| d.weekday().num_days_from_sunday() as usize);
    let cols = (all_dates.len() + start_offset).div_ceil(DEFAULT_ROWS);

    let weekday_width = if show_labels { WEEKDAY_LABEL_WIDTH } else { 0 };
    let month_height = if show_labels { MONTH_LABEL_HEIGHT } else { 0 };
    let legend_box_size = cell_size.min(MAX_LEGEND_BOX_SIZE);
    let legend_width = 28 + 5 * (legend_box_size + 2) + 28;
    let legend_height = if show_labels { LEGEND_HEIGHT } else { 0 };

    let grid_width = cols * (cell_size + padding);
    let grid_height = DEFAULT_ROWS * (cell_size + padding);
    let total_width = (weekday_width + grid_width + if show_labels { 3 } else { 0 })
        .max(if show_labels { legend_width } else { 0 });
    let total_height = month_height + grid_height + legend_height;

    let mut document = Document::new()
        .set("width", total_width)
        .set("height", total_height)
        .set("viewBox", format!("0 0 {} {}", total_width, total_height));

    let max_duration = all_dates
        .iter()
        .map(|date| *day_buckets.get(date).unwrap_or(&0))
        .max()
        .unwrap_or(0);

    let (palette, dark_palette) = resolve_theme_palettes(&params.theme);
    let text_color_str = color_hex(palette.text_color());
    let has_dynamic_theme = dark_palette.is_some();

    if let Some(dp) = dark_palette {
        let mut css = format!(
            "@media(prefers-color-scheme:dark){{.t{{fill:{}}}",
            color_hex(dp.text_color())
        );
        for (i, c) in dp.all_colors().iter().enumerate() {
            let _ = write!(css, ".l{i}{{fill:{}}}", color_hex(*c));
        }
        css.push('}');
        document = document.add(Style::new(css));
    }

    if show_labels {
        let month_group = create_month_labels(
            all_dates,
            start_offset,
            &text_color_str,
            has_dynamic_theme,
            cell_size,
            padding,
            weekday_width,
        );
        document = document.add(month_group);

        let weekday_group = create_weekday_labels(
            &text_color_str,
            has_dynamic_theme,
            cell_size,
            padding,
            month_height,
        );
        document = document.add(weekday_group);
    }

    for (i, date) in all_dates.iter().enumerate() {
        let rect = create_cell_rectangle(
            i + start_offset,
            date,
            day_buckets,
            max_duration,
            ranges,
            palette,
            has_dynamic_theme,
            params,
            weekday_width,
            month_height,
        );
        document = document.add(rect);
    }

    if show_labels {
        let legend_group = create_legend(
            palette,
            &text_color_str,
            has_dynamic_theme,
            cell_size,
            padding,
            legend_box_size,
            legend_width,
            total_width,
            month_height,
        );
        document = document.add(legend_group);
    }

    document.to_string()
}

fn create_month_labels(
    all_dates: &[NaiveDate],
    start_offset: usize,
    text_color: &str,
    has_dynamic_theme: bool,
    cell_size: usize,
    padding: usize,
    weekday_width: usize,
) -> Group {
    let mut group = Group::new();
    let mut last_month: Option<u32> = None;

    for (i, date) in all_dates.iter().enumerate() {
        let slot = i + start_offset;
        let col = slot / DEFAULT_ROWS;
        let row = slot % DEFAULT_ROWS;

        if row == 0 {
            let month = date.month();
            if last_month != Some(month) {
                last_month = Some(month);
                let x = weekday_width + col * (cell_size + padding);
                let label = MONTH_LABELS[(month - 1) as usize];
                let mut text = Text::new(label)
                    .set("x", x)
                    .set("y", 10)
                    .set("fill", text_color)
                    .set("font-size", "10px")
                    .set("font-family", FONT_FAMILY);
                if has_dynamic_theme {
                    text = text.set("class", "t");
                }
                group = group.add(text);
            }
        }
    }
    group
}

fn create_weekday_labels(
    text_color: &str,
    has_dynamic_theme: bool,
    cell_size: usize,
    padding: usize,
    month_height: usize,
) -> Group {
    let mut group = Group::new();

    for (row, label) in WEEKDAY_LABELS {
        let y = month_height + row * (cell_size + padding) + cell_size;
        let mut text = Text::new(label)
            .set("x", 0)
            .set("y", y)
            .set("fill", text_color)
            .set("font-size", "10px")
            .set("font-family", FONT_FAMILY);
        if has_dynamic_theme {
            text = text.set("class", "t");
        }
        group = group.add(text);
    }
    group
}

#[allow(clippy::too_many_arguments)]
fn create_legend(
    palette: &Palette,
    text_color: &str,
    has_dynamic_theme: bool,
    cell_size: usize,
    padding: usize,
    legend_box_size: usize,
    legend_width: usize,
    total_width: usize,
    month_height: usize,
) -> Group {
    let mut group = Group::new();
    let legend_y = month_height + DEFAULT_ROWS * (cell_size + padding) + 6;
    let legend_start_x = total_width.saturating_sub(legend_width);

    let mut less_text = Text::new("Less")
        .set("x", legend_start_x)
        .set("y", legend_y + legend_box_size.saturating_sub(1))
        .set("fill", text_color)
        .set("font-size", "10px")
        .set("font-family", FONT_FAMILY);
    if has_dynamic_theme {
        less_text = less_text.set("class", "t");
    }
    group = group.add(less_text);

    let colors = palette.all_colors();
    let box_start_x = legend_start_x + 28;
    for (i, color) in colors.iter().enumerate() {
        let mut rect = Rectangle::new()
            .set("x", box_start_x + i * (legend_box_size + 2))
            .set("y", legend_y)
            .set("width", legend_box_size)
            .set("height", legend_box_size)
            .set("fill", color_hex(*color))
            .set("rx", 2)
            .set("ry", 2);
        if has_dynamic_theme {
            rect = rect.set("class", format!("l{i}"));
        }
        group = group.add(rect);
    }

    let mut more_text = Text::new("More")
        .set("x", box_start_x + 5 * (legend_box_size + 2) + 2)
        .set("y", legend_y + legend_box_size.saturating_sub(1))
        .set("fill", text_color)
        .set("font-size", "10px")
        .set("font-family", FONT_FAMILY);
    if has_dynamic_theme {
        more_text = more_text.set("class", "t");
    }
    group = group.add(more_text);

    group
}

#[allow(clippy::too_many_arguments)]
fn create_cell_rectangle(
    slot: usize,
    date: &NaiveDate,
    day_buckets: &DayBuckets,
    max_duration: u32,
    ranges: &[u32],
    palette: &Palette,
    has_dynamic_theme: bool,
    params: &SvgParams,
    weekday_width: usize,
    month_height: usize,
) -> Rectangle {
    let cell_size = params.cell_size;
    let padding = params.padding;
    let radius = (params.rounding.min(100) as f32 / 200.0) * cell_size as f32;

    let seconds = *day_buckets.get(date).unwrap_or(&0);
    let col = slot / DEFAULT_ROWS;
    let row = slot % DEFAULT_ROWS;
    let x = weekday_width + col * (cell_size + padding);
    let y = month_height + row * (cell_size + padding);

    let level = level_index(seconds, max_duration, ranges);
    let color_str = color_hex(palette.all_colors()[level]);
    let label = format_cell_label(date, seconds);

    let mut rect = Rectangle::new()
        .set("x", x)
        .set("y", y)
        .set("width", cell_size)
        .set("height", cell_size)
        .set("fill", color_str)
        .set("rx", radius)
        .set("ry", radius);
    if has_dynamic_theme {
        rect = rect.set("class", format!("l{level}"));
    }

    rect.add(Title::new(&label))
}

fn is_slack_user_agent(headers: &AxumHeaderMap) -> bool {
    headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ua| ua.contains("Slackbot") || ua.contains("Slack-ImgProxy"))
}

/// Root endpoint.
///
/// Serves the static frontend when called without query parameters. When `id`
/// and other query parameters are supplied, renders the requested heatmap.
#[utoipa::path(
    get,
    path = "/",
    tag = "heatmap",
    params(SvgParams, ExtraParams),
    responses(
        (status = 200, description = "Frontend page or rendered SVG, PNG, or standalone HTML heatmap", content(
            (String = "image/svg+xml"),
            (String = "image/png"),
            (String = "text/html")
        )),
        (status = 400, description = "Invalid query parameter", body = String),
        (status = 403, description = "User has disabled public stats", body = String),
        (status = 404, description = "Static frontend not found", body = String),
        (status = 500, description = "Upstream failure or rendering error", body = String)
    )
)]
async fn root_handler(
    State(state): State<AppState>,
    headers: AxumHeaderMap,
    Query(params): Query<SvgParams>,
    Query(extra): Query<ExtraParams>,
    OriginalUri(uri): OriginalUri,
) -> Response {
    if uri.query().is_none_or(|query| query.trim().is_empty()) {
        if let Some(index) = &state.index_html {
            return serve_index_html(index, &headers);
        }
        return (StatusCode::NOT_FOUND, "Frontend not found").into_response();
    }

    make_heatmap_svg(state, headers, params, extra, uri.path()).await
}

async fn make_heatmap_svg(
    state: AppState,
    headers: AxumHeaderMap,
    mut params: SvgParams,
    extra: ExtraParams,
    path: &str,
) -> Response {
    let request_start = Instant::now();
    counter!("heatmap_http_requests_total").increment(1);

    let Some(raw_id) = params.id.as_deref() else {
        return bad_request(request_start, "missing_id", "Missing required parameter: id");
    };
    let id = match validate_id(raw_id) {
        Ok(id) => id.to_string(),
        Err(message) => return bad_request(request_start, "invalid_id", message),
    };
    params.id = Some(id.clone());

    counter!("heatmap_user_requests_total").increment(1);

    let output_format = if is_slack_user_agent(&headers) {
        OutputFormat::Png
    } else {
        extra.format
    };

    let content_type = if extra.standalone {
        "text/html"
    } else if output_format == OutputFormat::Png {
        "image/png"
    } else {
        "image/svg+xml"
    };

    tracing::info!(path, id = %id, format = ?output_format, standalone = extra.standalone, "Heatmap request");

    let ranges = match validate_ranges(&params.ranges) {
        Ok(r) => r,
        Err(err) => return bad_request(request_start, "invalid_ranges", err),
    };
    params.ranges = format!("{},{},{}", ranges[0], ranges[1], ranges[2]);

    let tz = match validate_timezone(&params.timezone) {
        Ok(tz) => tz,
        Err(err) => {
            tracing::warn!("Unsupported timezone");
            return bad_request(request_start, "invalid_timezone", err);
        }
    };
    params.timezone = tz.name().to_string();

    let theme = match validate_theme(&params.theme) {
        Ok(theme) => theme.to_string(),
        Err(err) => return bad_request(request_start, "invalid_theme", err),
    };
    params.theme = theme;

    let cell_size = match validate_heatmap_cell_size(params.cell_size) {
        Ok(cell_size) => cell_size,
        Err(err) => return bad_request(request_start, "invalid_cell_size", err),
    };
    params.cell_size = cell_size;

    let padding = match validate_padding(params.padding) {
        Ok(padding) => padding,
        Err(err) => return bad_request(request_start, "invalid_padding", err),
    };
    params.padding = padding;

    if let Err(err) = validate_rounding(params.rounding) {
        return bad_request(request_start, "invalid_rounding", err);
    }

    let now_local = chrono::Utc::now().with_timezone(&tz);
    let today = now_local.date_naive();
    let (start_date, end_date) = match resolve_date_range(params.year.as_deref(), today) {
        Ok(range) => range,
        Err(err) => return bad_request(request_start, "invalid_year", err),
    };
    if params.year.is_some() {
        params.year = Some(start_date.year().to_string());
    }

    let start_time = match create_timezone_date(&tz, &start_date, 0, 0, 0) {
        Ok(ts) => ts,
        Err(err) => {
            tracing::error!("Invalid start date: {}", err);
            return internal_error(request_start, "invalid_start_date", err);
        }
    };
    let end_time = match create_timezone_date(&tz, &end_date, 23, 59, 59) {
        Ok(ts) => ts,
        Err(err) => {
            tracing::error!("Invalid end date: {}", err);
            return internal_error(request_start, "invalid_end_date", err);
        }
    };

    let wants_png = output_format == OutputFormat::Png && !extra.standalone;
    if wants_png && let Some(png) = state.png_cache.get(&params).await {
        counter!("heatmap_cache_hits_total", "cache" => "png").increment(1);
        histogram!("heatmap_http_request_duration_seconds", "status" => "200")
            .record(request_start.elapsed().as_secs_f64());
        return (StatusCode::OK, build_headers(content_type), png).into_response();
    }

    let svg_content = if let Some(cached) = state.response_cache.get(&params).await {
        counter!("heatmap_cache_hits_total", "cache" => "response").increment(1);
        cached
    } else {
        counter!("heatmap_cache_misses_total", "cache" => "response").increment(1);
        let user_range = UserDateRange {
            id,
            start: start_time,
            end: end_time,
        };

        let day_buckets = match get_day_buckets(&state, user_range, tz).await {
            Ok(buckets) => buckets,
            Err(err) => {
                let (status, status_label, error_label) = err.http_meta();
                counter!("heatmap_http_requests_errors_total", "error" => error_label).increment(1);
                histogram!("heatmap_http_request_duration_seconds", "status" => status_label)
                    .record(request_start.elapsed().as_secs_f64());
                return (status, err.message()).into_response();
            }
        };

        let params_for_build = params.clone();
        state
            .response_cache
            .get_with(params.clone(), async move {
                let all_dates = generate_date_range(start_date, end_date);
                Arc::new(create_svg_document(
                    &all_dates,
                    &day_buckets,
                    &ranges,
                    &params_for_build,
                ))
            })
            .await
    };

    if wants_png {
        return match get_or_render_png(&state, &params, svg_content).await {
            Ok(png) => {
                histogram!("heatmap_http_request_duration_seconds", "status" => "200")
                    .record(request_start.elapsed().as_secs_f64());
                (StatusCode::OK, build_headers(content_type), png).into_response()
            }
            Err(e) => internal_error(request_start, "png_render_error", e),
        };
    }

    histogram!("heatmap_http_request_duration_seconds", "status" => "200")
        .record(request_start.elapsed().as_secs_f64());
    let body = embed_page(&svg_content, extra.standalone);
    (StatusCode::OK, build_headers(content_type), body).into_response()
}

/// Animated snake SVG endpoint.
///
/// Renders a snake animation that eats the activity dots for the requested user and date range.
#[utoipa::path(
    get,
    path = "/snake",
    tag = "snake",
    params(snake::SnakeParams),
    responses(
        (status = 200, description = "Animated snake SVG", body = String, content_type = "image/svg+xml"),
        (status = 400, description = "Invalid query parameter", body = String),
        (status = 403, description = "User has disabled public stats", body = String),
        (status = 500, description = "Upstream failure or rendering error", body = String)
    )
)]
async fn make_snake_svg(
    State(state): State<AppState>,
    Query(mut params): Query<snake::SnakeParams>,
    OriginalUri(uri): OriginalUri,
) -> Response {
    let request_start = Instant::now();
    counter!("heatmap_http_requests_total", "type" => "snake").increment(1);

    let Some(raw_id) = params.id.as_deref() else {
        return bad_request(request_start, "missing_id", "Missing required parameter: id");
    };
    let id = match validate_id(raw_id) {
        Ok(id) => id.to_string(),
        Err(message) => return bad_request(request_start, "invalid_id", message),
    };
    params.id = Some(id.clone());

    tracing::info!(path = uri.path(), id = %id, "Snake request");
    counter!("heatmap_user_requests_total").increment(1);

    let speed = match validate_speed(params.speed) {
        Ok(speed) => speed,
        Err(message) => return bad_request(request_start, "invalid_speed", message),
    };
    params.speed = speed;

    let ranges = match validate_ranges(&params.ranges) {
        Ok(r) => r,
        Err(err) => return bad_request(request_start, "invalid_ranges", err),
    };
    params.ranges = format!("{},{},{}", ranges[0], ranges[1], ranges[2]);

    let tz = match validate_timezone(&params.timezone) {
        Ok(tz) => tz,
        Err(err) => {
            tracing::warn!("Unsupported timezone");
            return bad_request(request_start, "invalid_timezone", err);
        }
    };
    params.timezone = tz.name().to_string();

    let theme = match validate_theme(&params.theme) {
        Ok(theme) => theme.to_string(),
        Err(err) => return bad_request(request_start, "invalid_theme", err),
    };
    params.theme = theme;

    let cell_size = match validate_snake_cell_size(params.cell_size) {
        Ok(cell_size) => cell_size,
        Err(err) => return bad_request(request_start, "invalid_cell_size", err),
    };
    params.cell_size = cell_size;

    let dot_size = match validate_snake_dot_size(params.dot_size) {
        Ok(dot_size) => dot_size,
        Err(err) => return bad_request(request_start, "invalid_dot_size", err),
    };
    params.dot_size = dot_size;

    let snake_color = match params.snake_color.as_deref() {
        Some(raw_color) => match validate_snake_color(raw_color) {
            Ok(color) => Some(color),
            Err(err) => return bad_request(request_start, "invalid_snake_color", err),
        },
        None => None,
    };
    params.snake_color = snake_color;

    let now_local = chrono::Utc::now().with_timezone(&tz);
    let today = now_local.date_naive();
    let (start_date, end_date) = match resolve_date_range(params.year.as_deref(), today) {
        Ok(range) => range,
        Err(err) => return bad_request(request_start, "invalid_year", err),
    };
    if params.year.is_some() {
        params.year = Some(start_date.year().to_string());
    }

    let start_time = match create_timezone_date(&tz, &start_date, 0, 0, 0) {
        Ok(ts) => ts,
        Err(err) => {
            tracing::error!("Invalid start date: {}", err);
            return internal_error(request_start, "invalid_start_date", err);
        }
    };
    let end_time = match create_timezone_date(&tz, &end_date, 23, 59, 59) {
        Ok(ts) => ts,
        Err(err) => {
            tracing::error!("Invalid end date: {}", err);
            return internal_error(request_start, "invalid_end_date", err);
        }
    };

    if let Some(svg_content) = state.snake_response_cache.get(&params).await {
        counter!("heatmap_cache_hits_total", "cache" => "snake_response").increment(1);
        histogram!("heatmap_http_request_duration_seconds", "status" => "200")
            .record(request_start.elapsed().as_secs_f64());
        return (
            StatusCode::OK,
            build_headers("image/svg+xml"),
            (*svg_content).clone(),
        )
            .into_response();
    }

    counter!("heatmap_cache_misses_total", "cache" => "snake_response").increment(1);

    let user_range = UserDateRange {
        id,
        start: start_time,
        end: end_time,
    };

    let day_buckets = match get_day_buckets(&state, user_range, tz).await {
        Ok(buckets) => buckets,
        Err(err) => {
            let (status, status_label, error_label) = err.http_meta();
            counter!("heatmap_http_requests_errors_total", "error" => error_label).increment(1);
            histogram!("heatmap_http_request_duration_seconds", "status" => status_label)
                .record(request_start.elapsed().as_secs_f64());
            return (status, err.message()).into_response();
        }
    };

    let semaphore = state.render_semaphore.clone();
    let params_for_build = params.clone();

    let svg_content = match state
        .snake_response_cache
        .try_get_with(params, async move {
            let _permit = semaphore
                .acquire_owned()
                .await
                .map_err(|_| "Render queue closed".to_string())?;
            tokio::task::spawn_blocking(move || {
                let all_dates = generate_date_range(start_date, end_date);
                Arc::new(snake::generate_snake_animation_svg(
                    &all_dates,
                    &day_buckets,
                    &ranges,
                    &params_for_build,
                ))
            })
            .await
            .map_err(|e| format!("Snake render task failed: {}", e))
        })
        .await
    {
        Ok(svg) => svg,
        Err(err) => return internal_error(request_start, "snake_render_error", err.to_string()),
    };

    histogram!("heatmap_http_request_duration_seconds", "status" => "200")
        .record(request_start.elapsed().as_secs_f64());

    (
        StatusCode::OK,
        build_headers("image/svg+xml"),
        (*svg_content).clone(),
    )
        .into_response()
}

/// Health check endpoint.
#[utoipa::path(
    get,
    path = "/health",
    tag = "meta",
    responses((status = 200, description = "Service is healthy", body = String, content_type = "text/plain"))
)]
async fn health() -> &'static str {
    "OK"
}

fn resolve_static_dir() -> Option<PathBuf> {
    if let Ok(raw) = std::env::var(STATIC_DIR_ENV) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let path = PathBuf::from(trimmed);
        if path.join("index.html").is_file() {
            return Some(path);
        }
        tracing::warn!(
            path = %path.display(),
            "{} does not contain index.html",
            STATIC_DIR_ENV
        );
        return None;
    }

    ["static", "frontend/build"]
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.join("index.html").is_file())
}

fn load_index_html(static_dir: &Path) -> Option<CachedIndex> {
    let index_path = static_dir.join("index.html");
    match std::fs::read(&index_path) {
        Ok(bytes) => Some(CachedIndex::from_bytes(Bytes::from(bytes))),
        Err(err) => {
            tracing::warn!(path = %index_path.display(), error = %err, "Failed to read index.html");
            None
        }
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    tracing::info!("Shutdown signal received");
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    let metrics_enabled = std::env::var("METRICS")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    if metrics_enabled {
        let prometheus_builder = metrics_exporter_prometheus::PrometheusBuilder::new();
        if let Err(err) = prometheus_builder
            .with_http_listener(([127, 0, 0, 1], 9292))
            .install()
        {
            tracing::error!("Failed to install Prometheus exporter: {}", err);
            return;
        }

        tracing::info!("Prometheus metrics available at http://127.0.0.1:9292/metrics");
    }

    let http_client = match reqwest::Client::builder()
        .timeout(DEFAULT_REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
    {
        Ok(client) => client,
        Err(e) => {
            tracing::error!("Failed to build HTTP client: {}", e);
            return;
        }
    };

    let static_dir = resolve_static_dir();
    let index_html = static_dir.as_deref().and_then(load_index_html);
    if let Some(dir) = &static_dir {
        tracing::info!(dir = %dir.display(), "Serving static frontend");
    } else {
        tracing::warn!("No static frontend found; bare / will return 404");
    }

    let render_permits = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .clamp(2, 8);

    let state = AppState {
        http_client,
        index_html,
        render_semaphore: Arc::new(Semaphore::new(render_permits)),
        response_cache: Cache::builder()
            .max_capacity(MAX_RESPONSE_CACHE_ENTRIES)
            .time_to_live(Duration::from_secs(RESPONSE_CACHE_DURATION_SECONDS))
            .build(),
        png_cache: Cache::builder()
            .max_capacity(MAX_PNG_CACHE_BYTES)
            .weigher(|_k, v: &Bytes| v.len().min(u32::MAX as usize) as u32)
            .time_to_live(Duration::from_secs(RESPONSE_CACHE_DURATION_SECONDS))
            .build(),
        request_cache: Cache::builder()
            .max_capacity(MAX_REQUEST_CACHE_ENTRIES)
            .time_to_live(Duration::from_secs(REQUEST_CACHE_DURATION_SECONDS))
            .build(),
        negative_cache: Cache::builder()
            .max_capacity(MAX_NEGATIVE_CACHE_ENTRIES)
            .time_to_live(Duration::from_secs(NEGATIVE_CACHE_DURATION_SECONDS))
            .build(),
        snake_response_cache: Cache::builder()
            .max_capacity(MAX_RESPONSE_CACHE_ENTRIES)
            .time_to_live(Duration::from_secs(RESPONSE_CACHE_DURATION_SECONDS))
            .build(),
    };

    let (router, openapi) = OpenApiRouter::<AppState>::with_openapi(ApiDoc::openapi())
        .routes(routes!(root_handler))
        .routes(routes!(health))
        .routes(routes!(make_snake_svg))
        .split_for_parts();

    let openapi_json = Arc::new(openapi.clone());
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods([Method::GET, Method::HEAD, Method::OPTIONS]);

    let mut app = router
        .merge(Scalar::with_url("/docs", openapi).title("Hackatime Heatmap API"))
        .route(
            "/api-docs/openapi.json",
            get(move || {
                let openapi_json = openapi_json.clone();
                async move { Json((*openapi_json).clone()) }
            }),
        )
        .with_state(state);

    if let Some(dir) = static_dir {
        let index_path = dir.join("index.html");
        let serve_dir = ServeDir::new(&dir)
            .precompressed_gzip()
            .precompressed_br()
            .fallback(ServeFile::new(&index_path));
        let static_router = Router::new()
            .fallback_service(serve_dir)
            .layer(middleware::from_fn(static_cache_headers));
        app = app.fallback_service(static_router);
    }

    let app = app
        .layer(CompressionLayer::new().gzip(true))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            DEFAULT_REQUEST_TIMEOUT,
        ))
        .layer(CatchPanicLayer::new())
        .layer(cors);

    // Must wrap the outer Router so trailing slashes are stripped before route matching.
    let app = NormalizePathLayer::trim_trailing_slash().layer(app);

    let listener = match tokio::net::TcpListener::bind("0.0.0.0:8282").await {
        Ok(listener) => listener,
        Err(e) => {
            tracing::error!("Failed to bind to port 8282: {}", e);
            return;
        }
    };
    tracing::info!("Listening on http://localhost:8282");
    if let Err(e) = axum::serve(listener, ServiceExt::<Request>::into_make_service(app))
        .with_graceful_shutdown(shutdown_signal())
        .await
    {
        tracing::error!("Server error: {}", e);
    }
}