mod palette;
mod snake;
mod time;
mod utils;
mod validation;

use axum::extract::{OriginalUri, Query, State};
use axum::http::{HeaderMap as AxumHeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::Json;

use chrono::{DateTime, Datelike, NaiveDate};
use chrono_tz::Tz;

use tower_http::compression::CompressionLayer;
use tower_http::normalize_path::NormalizePathLayer;
use tower_http::timeout::TimeoutLayer;

use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use tower_http::catch_panic::CatchPanicLayer;
use tower_http::cors::CorsLayer;

use metrics::{counter, histogram};

use serde::Deserialize;

use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use utoipa_scalar::{Scalar, Servable};

use svg::Document;
use svg::node::element::{Group, Rectangle, Text, Title};

use moka::sync::Cache;

use crate::palette::{PALETTES, get_palette};
use crate::time::{create_timezone_date, generate_date_range, process_span_into_buckets};
use crate::utils::{build_headers, format_cell_label, format_color, validate_ranges};
use crate::validation::{
    resolve_date_range, validate_heatmap_cell_size, validate_id, validate_padding,
    validate_rounding, validate_snake_cell_size, validate_snake_color, validate_snake_dot_size,
    validate_speed, validate_theme, validate_timezone,
};

const DEFAULT_ROWS: usize = 7;
const DEFAULT_COLS: usize = 53;
const MONTH_LABEL_HEIGHT: usize = 15;
const WEEKDAY_LABEL_WIDTH: usize = 28;
const LEGEND_HEIGHT: usize = 20;

const MONTH_LABELS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const WEEKDAY_LABELS: [(usize, &str); 3] = [(1, "Mon"), (3, "Wed"), (5, "Fri")];
const RESPONSE_CACHE_DURATION_SECONDS: u64 = 60 * 15; // (15 minutes)
const MAX_RESPONSE_CACHE_ENTRIES: u64 = 1000;
const REQUEST_CACHE_DURATION_SECONDS: u64 = 60 * 15; // (15 minutes)
const MAX_REQUEST_CACHE_ENTRIES: u64 = 200;
const CACHE_HEADER: HeaderValue = HeaderValue::from_static("public, max-age=900"); // 15 minutes
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_UPSTREAM_BODY_BYTES: u64 = 16 * 1024 * 1024;
const MAX_PNG_PIXELS: u64 = 16_000_000;
const DEFAULT_FRONTEND_URL: &str = "https://hackatime-heatmap-preview.sanooj.uk";
const FRONTEND_URL_ENV: &str = "FRONTEND_URL";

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

fn svg_to_png(svg_str: &str) -> Result<Vec<u8>, String> {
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
        .map_err(|e| format!("Failed to encode PNG: {}", e))
}

#[derive(Clone)]
struct AppState {
    http_client: reqwest::Client,
    frontend_url: String,
    response_cache: Cache<SvgParams, String>,
    request_cache: Cache<UserDateRange, DayBuckets>,
    snake_response_cache: Cache<snake::SnakeParams, String>,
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
    /// Embed the output in a standalone HTML page (`text/html`).
    standalone: bool,
    /// Output format for the heatmap endpoint. Slack user agents force PNG.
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

#[derive(Debug, Clone, Copy)]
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
}

type DayBuckets = HashMap<NaiveDate, u32>;

#[inline(always)]
fn embed_page(svg: &str, standalone: bool) -> String {
    if !standalone {
        return svg.to_string();
    }

    TEMPLATE.replace("{{SVG_CONTENT}}", svg)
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

    let resp = resp.error_for_status().map_err(|err| {
        tracing::error!("Upstream returned an error status: {:?}", err);
        counter!("heatmap_upstream_errors_total", "type" => "fetch").increment(1);
        FetchUserSpansError::Fetch
    })?;

    let json_resp = resp.json::<RequestData>().await.map_err(|err| {
        tracing::error!("Error parsing JSON: {:?}", err);
        counter!("heatmap_upstream_errors_total", "type" => "parse").increment(1);
        FetchUserSpansError::Parse
    })?;

    match json_resp.error.as_str() {
        "user has disabled public stats" => {
            tracing::warn!("User {} has disabled public stats", user_range.id);
            counter!("heatmap_upstream_errors_total", "type" => "privacy").increment(1);
            return Err(FetchUserSpansError::DisabledPublicStats);
        }
        "" => {} // no error, continue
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

fn create_svg_document(
    all_dates: &[NaiveDate],
    day_buckets: &DayBuckets,
    ranges: &[u32],
    params: &SvgParams,
) -> String {
    let cell_size = params.cell_size;
    let padding = params.padding;
    let show_labels = params.labels;

    let weekday_width = if show_labels { WEEKDAY_LABEL_WIDTH } else { 0 };
    let month_height = if show_labels { MONTH_LABEL_HEIGHT } else { 0 };
    let legend_height = if show_labels { LEGEND_HEIGHT } else { 0 };

    let grid_width = DEFAULT_COLS * (cell_size + padding);
    let grid_height = DEFAULT_ROWS * (cell_size + padding);
    let total_width = weekday_width + grid_width + if show_labels { 3 } else { 0 };
    let total_height = month_height + grid_height + legend_height;

    let mut document = Document::new()
        .set("width", total_width)
        .set("height", total_height)
        .set("viewBox", format!("0 0 {} {}", total_width, total_height));

    let mut values: Vec<u32> = all_dates
        .iter()
        .map(|date| *day_buckets.get(date).unwrap_or(&0))
        .collect();
    values.sort_unstable();
    let max_duration = *values.last().unwrap_or(&0);

    let selected_palette = get_palette(PALETTES, &params.theme);
    let text_color = selected_palette.text_color();
    let text_color_str = format_color(text_color.0, text_color.1, text_color.2);

    if show_labels {
        let month_group = create_month_labels(
            all_dates,
            &text_color_str,
            cell_size,
            padding,
            weekday_width,
        );
        document = document.add(month_group);

        let weekday_group =
            create_weekday_labels(&text_color_str, cell_size, padding, month_height);
        document = document.add(weekday_group);
    }

    for (i, date) in all_dates.iter().enumerate() {
        let rect = create_cell_rectangle(
            i,
            date,
            day_buckets,
            max_duration,
            ranges,
            selected_palette,
            params,
            weekday_width,
            month_height,
        );
        document = document.add(rect);
    }

    if show_labels {
        let legend_group = create_legend(
            selected_palette,
            &text_color_str,
            cell_size,
            padding,
            weekday_width,
            month_height,
        );
        document = document.add(legend_group);
    }

    document.to_string()
}

fn create_month_labels(
    all_dates: &[NaiveDate],
    text_color: &str,
    cell_size: usize,
    padding: usize,
    weekday_width: usize,
) -> Group {
    let mut group = Group::new();
    let mut last_month: Option<u32> = None;

    for (i, date) in all_dates.iter().enumerate() {
        let col = i / DEFAULT_ROWS;
        let row = i % DEFAULT_ROWS;

        if row == 0 {
            let month = date.month();
            if last_month != Some(month) {
                last_month = Some(month);
                let x = weekday_width + col * (cell_size + padding);
                let label = MONTH_LABELS[(month - 1) as usize];
                let text = Text::new(label)
                    .set("x", x)
                    .set("y", 10)
                    .set("fill", text_color)
                    .set("font-size", "10px")
                    .set("font-family", "-apple-system,BlinkMacSystemFont,'Segoe UI','Noto Sans',Helvetica,Arial,sans-serif");
                group = group.add(text);
            }
        }
    }
    group
}

fn create_weekday_labels(
    text_color: &str,
    cell_size: usize,
    padding: usize,
    month_height: usize,
) -> Group {
    let mut group = Group::new();

    for (row, label) in WEEKDAY_LABELS {
        let y = month_height + row * (cell_size + padding) + cell_size;
        let text = Text::new(label)
            .set("x", 0)
            .set("y", y)
            .set("fill", text_color)
            .set("font-size", "10px")
            .set("font-family", "-apple-system,BlinkMacSystemFont,'Segoe UI','Noto Sans',Helvetica,Arial,sans-serif");
        group = group.add(text);
    }
    group
}

fn create_legend(
    palette: &palette::Palette,
    text_color: &str,
    cell_size: usize,
    padding: usize,
    weekday_width: usize,
    month_height: usize,
) -> Group {
    let mut group = Group::new();
    let legend_y = month_height + DEFAULT_ROWS * (cell_size + padding) + 8;
    let legend_start_x =
        (weekday_width + DEFAULT_COLS * (cell_size + padding)).saturating_sub(120);

    let less_text = Text::new("Less")
        .set("x", legend_start_x)
        .set("y", legend_y + 9)
        .set("fill", text_color)
        .set("font-size", "10px")
        .set(
            "font-family",
            "-apple-system,BlinkMacSystemFont,'Segoe UI','Noto Sans',Helvetica,Arial,sans-serif",
        );
    group = group.add(less_text);

    let colors = palette.all_colors();
    let box_start_x = legend_start_x + 28;
    for (i, color) in colors.iter().enumerate() {
        let color_str = format_color(color.0, color.1, color.2);
        let rect = Rectangle::new()
            .set("x", box_start_x + i * (cell_size + 2))
            .set("y", legend_y)
            .set("width", cell_size)
            .set("height", cell_size)
            .set("fill", color_str)
            .set("rx", 2)
            .set("ry", 2);
        group = group.add(rect);
    }

    let more_text = Text::new("More")
        .set("x", box_start_x + 5 * (cell_size + 2) + 2)
        .set("y", legend_y + 9)
        .set("fill", text_color)
        .set("font-size", "10px")
        .set(
            "font-family",
            "-apple-system,BlinkMacSystemFont,'Segoe UI','Noto Sans',Helvetica,Arial,sans-serif",
        );
    group = group.add(more_text);

    group
}

#[allow(clippy::too_many_arguments)]
fn create_cell_rectangle(
    index: usize,
    date: &NaiveDate,
    day_buckets: &DayBuckets,
    max_duration: u32,
    ranges: &[u32],
    palette: &palette::Palette,
    params: &SvgParams,
    weekday_width: usize,
    month_height: usize,
) -> Rectangle {
    let cell_size = params.cell_size;
    let padding = params.padding;
    let radius = (params.rounding.min(100) as f32 / 200.0) * cell_size as f32;

    let seconds = *day_buckets.get(date).unwrap_or(&0);
    let col = index / DEFAULT_ROWS;
    let row = index % DEFAULT_ROWS;
    let x = weekday_width + col * (cell_size + padding);
    let y = month_height + row * (cell_size + padding);

    let color = palette.calculate_color(seconds, max_duration, ranges);
    let color_str = format_color(color.0, color.1, color.2);

    let label = format_cell_label(date, seconds);

    let rect = Rectangle::new()
        .set("x", x)
        .set("y", y)
        .set("width", cell_size)
        .set("height", cell_size)
        .set("fill", color_str)
        .set("rx", radius)
        .set("ry", radius);

    let title = Title::new(&label);
    rect.add(title)
}

fn is_slack_user_agent(headers: &AxumHeaderMap) -> bool {
    headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ua| ua.contains("Slackbot") || ua.contains("Slack-ImgProxy"))
}

/// Root endpoint.
///
/// Redirects to the frontend when called without query parameters. When `id`
/// and other query parameters are supplied, renders the requested heatmap.
#[utoipa::path(
    get,
    path = "/",
    tag = "heatmap",
    params(SvgParams, ExtraParams),
    responses(
        (status = 307, description = "Redirects to the frontend when no query parameters are supplied"),
        (status = 200, description = "Rendered SVG, PNG, or standalone HTML heatmap", content(
            (String = "image/svg+xml"),
            (String = "image/png"),
            (String = "text/html")
        )),
        (status = 400, description = "Invalid query parameter", body = String),
        (status = 403, description = "User has disabled public stats", body = String),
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
        return Redirect::temporary(state.frontend_url.as_str()).into_response();
    }

    make_heatmap_svg(State(state), headers, Query(params), Query(extra), OriginalUri(uri)).await
}

async fn make_heatmap_svg(
    State(state): State<AppState>,
    headers: AxumHeaderMap,
    Query(params): Query<SvgParams>,
    Query(extra): Query<ExtraParams>,
    OriginalUri(uri): OriginalUri,
) -> Response {
    let mut params = params;
    let request_start = Instant::now();
    counter!("heatmap_http_requests_total").increment(1);

    tracing::info!("Request: {}", uri);

    let Some(raw_id) = params.id.as_deref() else {
        return bad_request(
            request_start,
            "missing_id",
            "Missing required parameter: id",
        );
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

    let ranges = match validate_ranges(&params.ranges) {
        Ok(r) => r,
        Err(err) => return bad_request(request_start, "invalid_ranges", err),
    };
    params.ranges = format!("{},{},{}", ranges[0], ranges[1], ranges[2]);

    let tz = match validate_timezone(&params.timezone) {
        Ok(tz) => tz,
        Err(err) => {
            tracing::warn!("Unsupported timezone: {}", params.timezone);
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

    let now_utc = chrono::Utc::now();
    let now_local = now_utc.with_timezone(&tz);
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
            counter!("heatmap_http_requests_errors_total", "error" => "invalid_start_date")
                .increment(1);
            histogram!("heatmap_http_request_duration_seconds", "status" => "500")
                .record(request_start.elapsed().as_secs_f64());
            return (StatusCode::INTERNAL_SERVER_ERROR, err).into_response();
        }
    };
    let end_time = match create_timezone_date(&tz, &end_date, 23, 59, 59) {
        Ok(ts) => ts,
        Err(err) => {
            tracing::error!("Invalid end date: {}", err);
            counter!("heatmap_http_requests_errors_total", "error" => "invalid_end_date")
                .increment(1);
            histogram!("heatmap_http_request_duration_seconds", "status" => "500")
                .record(request_start.elapsed().as_secs_f64());
            return (StatusCode::INTERNAL_SERVER_ERROR, err).into_response();
        }
    };

    if let Some(svg_content) = state.response_cache.get(&params) {
        counter!("heatmap_cache_hits_total", "cache" => "response").increment(1);
        histogram!("heatmap_http_request_duration_seconds", "status" => "200")
            .record(request_start.elapsed().as_secs_f64());
        if output_format == OutputFormat::Png && !extra.standalone {
            return match svg_to_png(&svg_content) {
                Ok(png) => (StatusCode::OK, build_headers(content_type), png).into_response(),
                Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
            };
        }
        let svg_buf = embed_page(&svg_content, extra.standalone);
        return (StatusCode::OK, build_headers(content_type), svg_buf).into_response();
    }

    counter!("heatmap_cache_misses_total", "cache" => "response").increment(1);

    let user_range = UserDateRange {
        id: id.clone(),
        start: start_time,
        end: end_time,
    };

    let day_buckets = if let Some(cached) = state.request_cache.get(&user_range) {
        counter!("heatmap_cache_hits_total", "cache" => "request").increment(1);
        cached
    } else {
        let spans = match fetch_user_spans(&state.http_client, &user_range).await {
            Ok(s) => s,
            Err(err) => {
                let (status, status_label, error_label) = match err {
                    FetchUserSpansError::DisabledPublicStats => {
                        (StatusCode::FORBIDDEN, "403", "disabled_public_stats")
                    }
                    FetchUserSpansError::Fetch
                    | FetchUserSpansError::Parse
                    | FetchUserSpansError::Api => {
                        (StatusCode::INTERNAL_SERVER_ERROR, "500", "upstream_failure")
                    }
                };
                counter!("heatmap_http_requests_errors_total", "error" => error_label).increment(1);
                histogram!("heatmap_http_request_duration_seconds", "status" => status_label)
                    .record(request_start.elapsed().as_secs_f64());
                return (status, err.message()).into_response();
            }
        };

        let mut day_buckets: DayBuckets = HashMap::new();
        for span in &spans {
            process_span_into_buckets(span, &tz, &mut day_buckets);
        }
        state.request_cache.insert(user_range, day_buckets.clone());
        day_buckets
    };

    let all_dates = generate_date_range(start_date, end_date);
    let svg_content = create_svg_document(&all_dates, &day_buckets, &ranges, &params);

    state.response_cache.insert(params, svg_content.clone());

    histogram!("heatmap_http_request_duration_seconds", "status" => "200")
        .record(request_start.elapsed().as_secs_f64());

    if output_format == OutputFormat::Png && !extra.standalone {
        return match svg_to_png(&svg_content) {
            Ok(png) => (StatusCode::OK, build_headers(content_type), png).into_response(),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
        };
    }

    let svg_buf = embed_page(&svg_content, extra.standalone);
    (StatusCode::OK, build_headers(content_type), svg_buf).into_response()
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
    Query(params): Query<snake::SnakeParams>,
    OriginalUri(uri): OriginalUri,
) -> Response {
    let mut params = params;
    let request_start = Instant::now();
    counter!("heatmap_http_requests_total", "type" => "snake").increment(1);

    tracing::info!("Snake request: {}", uri);

    let Some(raw_id) = params.id.as_deref() else {
        return bad_request(
            request_start,
            "missing_id",
            "Missing required parameter: id",
        );
    };
    let id = match validate_id(raw_id) {
        Ok(id) => id.to_string(),
        Err(message) => return bad_request(request_start, "invalid_id", message),
    };
    params.id = Some(id.clone());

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
            tracing::warn!("Unsupported timezone: {}", params.timezone);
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

    let now_utc = chrono::Utc::now();
    let now_local = now_utc.with_timezone(&tz);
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
            counter!("heatmap_http_requests_errors_total", "error" => "invalid_start_date")
                .increment(1);
            histogram!("heatmap_http_request_duration_seconds", "status" => "500")
                .record(request_start.elapsed().as_secs_f64());
            return (StatusCode::INTERNAL_SERVER_ERROR, err).into_response();
        }
    };
    let end_time = match create_timezone_date(&tz, &end_date, 23, 59, 59) {
        Ok(ts) => ts,
        Err(err) => {
            tracing::error!("Invalid end date: {}", err);
            counter!("heatmap_http_requests_errors_total", "error" => "invalid_end_date")
                .increment(1);
            histogram!("heatmap_http_request_duration_seconds", "status" => "500")
                .record(request_start.elapsed().as_secs_f64());
            return (StatusCode::INTERNAL_SERVER_ERROR, err).into_response();
        }
    };

    if let Some(svg_content) = state.snake_response_cache.get(&params) {
        counter!("heatmap_cache_hits_total", "cache" => "snake_response").increment(1);
        histogram!("heatmap_http_request_duration_seconds", "status" => "200")
            .record(request_start.elapsed().as_secs_f64());
        return (StatusCode::OK, build_headers("image/svg+xml"), svg_content).into_response();
    }

    counter!("heatmap_cache_misses_total", "cache" => "snake_response").increment(1);

    let user_range = UserDateRange {
        id: id.clone(),
        start: start_time,
        end: end_time,
    };

    let day_buckets = if let Some(cached) = state.request_cache.get(&user_range) {
        counter!("heatmap_cache_hits_total", "cache" => "request").increment(1);
        cached
    } else {
        let spans = match fetch_user_spans(&state.http_client, &user_range).await {
            Ok(s) => s,
            Err(err) => {
                let (status, status_label, error_label) = match err {
                    FetchUserSpansError::DisabledPublicStats => {
                        (StatusCode::FORBIDDEN, "403", "disabled_public_stats")
                    }
                    FetchUserSpansError::Fetch
                    | FetchUserSpansError::Parse
                    | FetchUserSpansError::Api => {
                        (StatusCode::INTERNAL_SERVER_ERROR, "500", "upstream_failure")
                    }
                };
                counter!("heatmap_http_requests_errors_total", "error" => error_label).increment(1);
                histogram!("heatmap_http_request_duration_seconds", "status" => status_label)
                    .record(request_start.elapsed().as_secs_f64());
                return (status, err.message()).into_response();
            }
        };

        let mut day_buckets: DayBuckets = HashMap::new();
        for span in &spans {
            process_span_into_buckets(span, &tz, &mut day_buckets);
        }
        state.request_cache.insert(user_range, day_buckets.clone());
        day_buckets
    };

    let all_dates = generate_date_range(start_date, end_date);
    let svg_content =
        snake::generate_snake_animation_svg(&all_dates, &day_buckets, &ranges, &params);

    state
        .snake_response_cache
        .insert(params, svg_content.clone());

    histogram!("heatmap_http_request_duration_seconds", "status" => "200")
        .record(request_start.elapsed().as_secs_f64());

    (StatusCode::OK, build_headers("image/svg+xml"), svg_content).into_response()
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

fn resolve_frontend_url() -> String {
    match std::env::var(FRONTEND_URL_ENV) {
        Ok(raw) => {
            let trimmed = raw.trim();
            match reqwest::Url::parse(trimmed) {
                Ok(url) if matches!(url.scheme(), "http" | "https") && url.host().is_some() => {
                    trimmed.trim_end_matches('/').to_string()
                }
                _ => {
                    tracing::warn!(
                        "Ignoring invalid {} value; using default frontend URL",
                        FRONTEND_URL_ENV
                    );
                    DEFAULT_FRONTEND_URL.to_string()
                }
            }
        }
        Err(_) => DEFAULT_FRONTEND_URL.to_string(),
    }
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
            .with_http_listener(([0, 0, 0, 0], 9292))
            .install()
        {
            tracing::error!("Failed to install Prometheus exporter: {}", err);
            return;
        }

        tracing::info!("Prometheus metrics available at http://localhost:9292/metrics");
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

    let state = AppState {
        http_client,
        frontend_url: resolve_frontend_url(),
        response_cache: Cache::builder()
            .max_capacity(MAX_RESPONSE_CACHE_ENTRIES)
            .time_to_live(Duration::from_secs(RESPONSE_CACHE_DURATION_SECONDS))
            .build(),
        request_cache: Cache::builder()
            .max_capacity(MAX_REQUEST_CACHE_ENTRIES)
            .time_to_live(Duration::from_secs(REQUEST_CACHE_DURATION_SECONDS))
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

    let openapi_json = std::sync::Arc::new(openapi.clone());
    let app = router
        .merge(Scalar::with_url("/docs", openapi).title("Hackatime Heatmap API"))
        .route(
            "/api-docs/openapi.json",
            get(move || {
                let openapi_json = openapi_json.clone();
                async move { Json((*openapi_json).clone()) }
            }),
        )
        .layer(CompressionLayer::new().gzip(true))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            DEFAULT_REQUEST_TIMEOUT,
        ))
        .layer(NormalizePathLayer::trim_trailing_slash())
        .layer(CatchPanicLayer::new())
        .layer(CorsLayer::permissive())
        .with_state(state);

    let listener = match tokio::net::TcpListener::bind("0.0.0.0:8282").await {
        Ok(listener) => listener,
        Err(e) => {
            tracing::error!("Failed to bind to port 8282: {}", e);
            return;
        }
    };
    tracing::info!("Listening on http://localhost:8282");
    if let Err(e) = axum::serve(listener, app).await {
        tracing::error!("Server error: {}", e);
    }
}
