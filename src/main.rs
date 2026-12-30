mod palette;
mod snake;
#[expect(
    dead_code,
    reason = "time::human_time is retained without editing src/time.rs; heatmap titles stream directly"
)]
mod time;
mod utils;
mod validation;

use axum::body::Bytes;
use axum::extract::{OriginalUri, Query, Request, State};
use axum::http::{HeaderMap as AxumHeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Router, ServiceExt};

use chrono::{DateTime, Datelike, NaiveDate};
use chrono_tz::Tz;

use std::collections::HashMap;
use std::fmt::Write;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::net::SocketAddr;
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
use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};

use moka::future::Cache;

use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use utoipa_scalar::{Scalar, Servable};

use crate::palette::{Color, level_index, resolve_theme_palettes};
use crate::time::{DayBucketIndex, create_timezone_date, generate_date_range};
use crate::utils::{build_headers, push_usize, validate_ranges, write_cell_label_xml};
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
const MAX_RESPONSE_CACHE_BYTES: u64 = 64 * 1024 * 1024; // 64 MiB
const MAX_PNG_CACHE_BYTES: u64 = 64 * 1024 * 1024; // 64 MiB
const REQUEST_CACHE_DURATION_SECONDS: u64 = 60 * 15; // 15 minutes
const MAX_REQUEST_CACHE_ENTRIES: u64 = 1000;
const NEGATIVE_CACHE_PRIVACY_DURATION_SECONDS: u64 = 60; // 1 minute
const NEGATIVE_CACHE_TRANSIENT_DURATION_SECONDS: u64 = 10; // 10 seconds
const MAX_NEGATIVE_CACHE_ENTRIES: u64 = 500;

const DEFAULT_LISTEN_PORT: u16 = 8282;
const PORT_ENV: &str = "PORT";
const HTML_PERMISSIONS_POLICY: HeaderValue =
    HeaderValue::from_static("camera=(), microphone=(), geolocation=()");
const HTML_COOP: HeaderValue = HeaderValue::from_static("same-origin");

const CACHE_HEADER: HeaderValue = HeaderValue::from_static("public, max-age=900");
const HTML_CACHE_HEADER: HeaderValue = HeaderValue::from_static("no-cache");
const IMMUTABLE_CACHE_HEADER: HeaderValue =
    HeaderValue::from_static("public, max-age=31536000, immutable");
const STATIC_CACHE_HEADER: HeaderValue = HeaderValue::from_static("public, max-age=3600");

const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_UPSTREAM_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_UPSTREAM_BODY_BYTES: u64 = 16 * 1024 * 1024;
const MAX_PNG_PIXELS: u64 = 16_000_000;
const STATIC_DIR_ENV: &str = "STATIC_DIR";
const FONT_PATH_ENV: &str = "FONT_PATH";
const FALLBACK_FONT_PATHS: &[&str] = &[
    // Alpine (Dockerfile installs font-dejavu)
    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/ttf-dejavu/DejaVuSans.ttf",
    // Arch / Manjaro
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    // Debian / Ubuntu
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
    // Fedora / RHEL / Arch alternatives
    "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/liberation-sans-fonts/LiberationSans-Regular.ttf",
    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
];

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Hackatime Heatmap",
        description = "Generate SVG/PNG heatmaps and animated snake SVGs from Hackatime coding activity.",
        license(name = "AGPL-3.0-only")
    ),
    tags(
        (name = "heatmap", description = "Heatmap image and frontend viewer endpoints"),
        (name = "snake", description = "Animated snake SVG endpoint"),
        (name = "meta", description = "Service metadata endpoints")
    )
)]
struct ApiDoc;

fn load_font_bytes(env_font_path: Option<&str>, candidates: &[&str]) -> Option<(PathBuf, Vec<u8>)> {
    if let Some(raw) = env_font_path {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            match std::fs::read(&path) {
                Ok(bytes) => return Some((path, bytes)),
                Err(err) => {
                    tracing::warn!(
                        path = %path.display(),
                        error = %err,
                        "{} could not be read; trying default font candidates",
                        FONT_PATH_ENV
                    );
                }
            }
        }
    }

    for candidate in candidates {
        let path = PathBuf::from(candidate);
        if let Ok(bytes) = std::fs::read(&path) {
            return Some((path, bytes));
        }
    }

    None
}

fn configure_fonts(
    options: &mut resvg::usvg::Options<'_>,
    env_font_path: Option<&str>,
    candidates: &[&str],
) -> bool {
    if let Some((path, bytes)) = load_font_bytes(env_font_path, candidates) {
        let fontdb = options.fontdb_mut();
        fontdb.load_font_data(bytes);
        let family = fontdb
            .faces()
            .next()
            .and_then(|face| face.families.first())
            .map(|(family, _)| family.clone());
        if let Some(family) = family {
            fontdb.set_sans_serif_family(&family);
            options.font_family = family;
            tracing::info!(path = %path.display(), "Loaded single font into memory");
            return true;
        }
        tracing::warn!(
            path = %path.display(),
            "Loaded font file contained no usable faces; falling back to system fonts"
        );
    }

    tracing::warn!("No candidate font file found; falling back to system fonts");
    options.fontdb_mut().load_system_fonts();
    false
}

static SVG_OPTIONS: LazyLock<resvg::usvg::Options<'static>> = LazyLock::new(|| {
    let mut options = resvg::usvg::Options::default();
    let env_font_path = std::env::var(FONT_PATH_ENV).ok();
    configure_fonts(&mut options, env_font_path.as_deref(), FALLBACK_FONT_PATHS);
    options
});

#[derive(Clone)]
struct CachedIndex {
    body: Bytes,
    gzip: Option<Bytes>,
    br: Option<Bytes>,
    etag: HeaderValue,
    etag_gzip: HeaderValue,
    etag_br: HeaderValue,
}

fn format_etag(hash: u64, suffix: &str) -> HeaderValue {
    let etag_str = format!("\"{hash:016x}{suffix}\"");
    HeaderValue::from_str(&etag_str).unwrap_or_else(|_| HeaderValue::from_static("\"0\""))
}

impl CachedIndex {
    fn from_bytes(body: Bytes, gzip: Option<Bytes>, br: Option<Bytes>) -> Self {
        let mut hasher = DefaultHasher::new();
        body.hash(&mut hasher);
        let hash = hasher.finish();
        Self {
            body,
            gzip,
            br,
            etag: format_etag(hash, ""),
            etag_gzip: format_etag(hash, "-gz"),
            etag_br: format_etag(hash, "-br"),
        }
    }
}

fn accepts_encoding(headers: &AxumHeaderMap, encoding: &str) -> bool {
    headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|part| {
            let mut segments = part.trim().split(';');
            let token = segments.next().map(str::trim).unwrap_or_default();
            if !token.eq_ignore_ascii_case(encoding) {
                return false;
            }
            for param in segments {
                let Some((k, v)) = param.split_once('=') else {
                    continue;
                };
                if k.trim().eq_ignore_ascii_case("q")
                    && let Ok(q) = v.trim().parse::<f32>()
                {
                    return q > 0.0;
                }
            }
            true
        })
}

const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

#[derive(Clone, Copy)]
struct HexColor {
    buf: [u8; 7],
    len: u8,
}

impl HexColor {
    #[inline(always)]
    fn from_color(c: Color) -> Self {
        let (r, g, b) = c;
        if r.is_multiple_of(17) && g.is_multiple_of(17) && b.is_multiple_of(17) {
            Self {
                buf: [
                    b'#',
                    HEX_DIGITS[(r / 17) as usize],
                    HEX_DIGITS[(g / 17) as usize],
                    HEX_DIGITS[(b / 17) as usize],
                    0,
                    0,
                    0,
                ],
                len: 4,
            }
        } else {
            Self {
                buf: [
                    b'#',
                    HEX_DIGITS[(r >> 4) as usize],
                    HEX_DIGITS[(r & 0x0f) as usize],
                    HEX_DIGITS[(g >> 4) as usize],
                    HEX_DIGITS[(g & 0x0f) as usize],
                    HEX_DIGITS[(b >> 4) as usize],
                    HEX_DIGITS[(b & 0x0f) as usize],
                ],
                len: 7,
            }
        }
    }

    #[inline(always)]
    fn as_str(&self) -> &str {
        // SAFETY: buf[..len] is always ASCII '#' followed by lowercase hex digits.
        unsafe { std::str::from_utf8_unchecked(&self.buf[..self.len as usize]) }
    }
}

struct StackFmt {
    buf: [u8; 32],
    len: usize,
}

impl StackFmt {
    #[inline]
    fn new() -> Self {
        Self {
            buf: [0u8; 32],
            len: 0,
        }
    }

    #[inline]
    fn as_str(&self) -> &str {
        // SAFETY: write_str only accepts valid UTF-8 &str chunks.
        unsafe { std::str::from_utf8_unchecked(&self.buf[..self.len]) }
    }
}

impl Write for StackFmt {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let bytes = s.as_bytes();
        let avail = self.buf.len() - self.len;
        if bytes.len() > avail {
            return Err(std::fmt::Error);
        }
        self.buf[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        Ok(())
    }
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
    upstream_semaphore: Arc<Semaphore>,
    response_cache: Cache<SvgParams, Bytes>,
    png_cache: Cache<SvgParams, Bytes>,
    request_cache: Cache<UserDateRange, Arc<DayBuckets>>,
    negative_cache: Cache<UserDateRange, FetchUserSpansError>,
    snake_response_cache: Cache<snake::SnakeParams, Bytes>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct UserDateRange {
    id: String,
    tz: Tz,
    start: DateTime<Tz>,
    end: DateTime<Tz>,
}

#[derive(Debug, Clone)]
enum RenderError {
    Upstream(FetchUserSpansError),
    Render(String),
}

#[derive(Debug, Deserialize, Clone, Default, utoipa::IntoParams)]
#[serde(default)]
#[into_params(parameter_in = Query)]
struct HeatmapExtraParams {
    /// Deprecated. Redirects to the frontend `/view` page.
    standalone: bool,
    /// Output format for the heatmap endpoint. When omitted, Slack user agents force PNG.
    #[param(inline)]
    format: Option<OutputFormat>,
}

#[derive(Debug, Deserialize, Clone, Default, utoipa::IntoParams)]
#[serde(default)]
#[into_params(parameter_in = Query)]
struct StandaloneParam {
    /// Deprecated. Redirects to the frontend `/view` page.
    standalone: bool,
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
            timezone: "UTC".to_string(),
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

struct ResolvedRequest {
    id: String,
    ranges: [u32; 3],
    ranges_param: String,
    tz: Tz,
    theme: String,
    start_date: NaiveDate,
    end_date: NaiveDate,
    start_time: DateTime<Tz>,
    end_time: DateTime<Tz>,
    year_param: Option<String>,
}

#[derive(Deserialize)]
#[serde(field_identifier, rename_all = "snake_case")]
enum RequestDataField {
    Spans,
    Error,
    #[serde(other)]
    Other,
}

struct SpansSeed<'a>(&'a mut DayBucketIndex);

impl<'de> DeserializeSeed<'de> for SpansSeed<'_> {
    type Value = ();

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct SpansVisitor<'a>(&'a mut DayBucketIndex);

        impl<'de> Visitor<'de> for SpansVisitor<'_> {
            type Value = ();

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a sequence of spans")
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                while let Some(span) = seq.next_element::<Span>()? {
                    self.0.process_span(&span);
                }
                Ok(())
            }
        }

        deserializer.deserialize_seq(SpansVisitor(self.0))
    }
}

struct RequestDataSeed<'a>(&'a mut DayBucketIndex);

impl<'de> DeserializeSeed<'de> for RequestDataSeed<'_> {
    type Value = String;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct RequestDataVisitor<'a>(&'a mut DayBucketIndex);

        impl<'de> Visitor<'de> for RequestDataVisitor<'_> {
            type Value = String;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a request data object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut error: Option<String> = None;
                let mut seen_spans = false;
                while let Some(key) = map.next_key::<RequestDataField>()? {
                    match key {
                        RequestDataField::Spans => {
                            if seen_spans {
                                return Err(serde::de::Error::duplicate_field("spans"));
                            }
                            seen_spans = true;
                            map.next_value_seed(SpansSeed(self.0))?;
                        }
                        RequestDataField::Error => {
                            if error.is_some() {
                                return Err(serde::de::Error::duplicate_field("error"));
                            }
                            error = Some(map.next_value()?);
                        }
                        RequestDataField::Other => {
                            let _: IgnoredAny = map.next_value()?;
                        }
                    }
                }
                Ok(error.unwrap_or_default())
            }
        }

        deserializer.deserialize_map(RequestDataVisitor(self.0))
    }
}

fn parse_spans_into_buckets(
    body: &[u8],
    start_date: NaiveDate,
    end_date: NaiveDate,
    tz: Tz,
) -> Result<DayBuckets, FetchUserSpansError> {
    let mut index =
        DayBucketIndex::new(start_date, end_date, tz).map_err(|_| FetchUserSpansError::Parse)?;
    let error = {
        let mut de = serde_json::Deserializer::from_slice(body);
        let error = RequestDataSeed(&mut index)
            .deserialize(&mut de)
            .map_err(|err| {
                tracing::error!("Error parsing JSON: {:?}", err);
                FetchUserSpansError::Parse
            })?;
        de.end().map_err(|err| {
            tracing::error!("Error parsing trailing JSON: {:?}", err);
            FetchUserSpansError::Parse
        })?;
        error
    };

    if error.eq_ignore_ascii_case("user has disabled public stats") {
        return Err(FetchUserSpansError::DisabledPublicStats);
    }
    if !error.is_empty() {
        tracing::error!(error = ?error, "Upstream API error");
        return Err(FetchUserSpansError::Api);
    }

    Ok(index.into_day_buckets())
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

struct NegativeCacheExpiry;

impl moka::Expiry<UserDateRange, FetchUserSpansError> for NegativeCacheExpiry {
    fn expire_after_create(
        &self,
        _key: &UserDateRange,
        value: &FetchUserSpansError,
        _created_at: Instant,
    ) -> Option<Duration> {
        let secs = match value {
            FetchUserSpansError::DisabledPublicStats => NEGATIVE_CACHE_PRIVACY_DURATION_SECONDS,
            FetchUserSpansError::Fetch | FetchUserSpansError::Parse | FetchUserSpansError::Api => {
                NEGATIVE_CACHE_TRANSIENT_DURATION_SECONDS
            }
        };
        Some(Duration::from_secs(secs))
    }

    fn expire_after_update(
        &self,
        key: &UserDateRange,
        value: &FetchUserSpansError,
        updated_at: Instant,
        _duration_until_expiry: Option<Duration>,
    ) -> Option<Duration> {
        self.expire_after_create(key, value, updated_at)
    }
}

struct ParamError {
    request_start: Instant,
    error_label: &'static str,
    status: StatusCode,
    status_label: &'static str,
    client_message: String,
    log_message: Option<String>,
}

impl ParamError {
    fn bad_request(
        request_start: Instant,
        error_label: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            request_start,
            error_label,
            status: StatusCode::BAD_REQUEST,
            status_label: "400",
            client_message: message.into(),
            log_message: None,
        }
    }

    fn internal(
        request_start: Instant,
        error_label: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            request_start,
            error_label,
            status: StatusCode::INTERNAL_SERVER_ERROR,
            status_label: "500",
            client_message: "Internal server error".to_string(),
            log_message: Some(message.into()),
        }
    }

    fn into_response(self) -> Response {
        if let Some(detail) = self.log_message {
            tracing::error!(error = ?detail, label = self.error_label, "Internal request error");
        }
        counter!("heatmap_http_requests_errors_total", "error" => self.error_label).increment(1);
        histogram!("heatmap_http_request_duration_seconds", "status" => self.status_label)
            .record(self.request_start.elapsed().as_secs_f64());
        (self.status, self.client_message).into_response()
    }
}

fn cache_entry_weight<K>(_key: &K, value: &Bytes) -> u32 {
    value.len().min(u32::MAX as usize) as u32
}

type DayBuckets = HashMap<NaiveDate, u32>;

fn insert_html_security_headers(headers: &mut AxumHeaderMap) {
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
    headers.insert(
        axum::http::HeaderName::from_static("permissions-policy"),
        HTML_PERMISSIONS_POLICY,
    );
    headers.insert(
        axum::http::HeaderName::from_static("cross-origin-opener-policy"),
        HTML_COOP,
    );
}

fn serve_index_html(index: &CachedIndex, req_headers: &AxumHeaderMap) -> Response {
    let (body, etag, content_encoding) = if let Some(br) = &index.br
        && accepts_encoding(req_headers, "br")
    {
        (br.clone(), index.etag_br.clone(), Some("br"))
    } else if let Some(gz) = &index.gzip
        && accepts_encoding(req_headers, "gzip")
    {
        (gz.clone(), index.etag_gzip.clone(), Some("gzip"))
    } else {
        (index.body.clone(), index.etag.clone(), None)
    };

    let mut headers = AxumHeaderMap::new();
    headers.insert(header::ETAG, etag.clone());
    headers.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    if let Some(enc) = content_encoding {
        headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static(enc));
    }
    insert_html_security_headers(&mut headers);

    let if_none_match = req_headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok());
    if let Some(etag_list) = if_none_match
        && let Ok(current) = etag.to_str()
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
    (StatusCode::OK, headers, body).into_response()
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
    if is_html || path.ends_with(".html") {
        insert_html_security_headers(headers);
    } else {
        headers.insert(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        );
        headers.insert(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        );
        let cache_value = if path.starts_with("/_app/immutable/") {
            IMMUTABLE_CACHE_HEADER
        } else {
            STATIC_CACHE_HEADER
        };
        headers.insert(header::CACHE_CONTROL, cache_value);
    }

    resp
}

fn redirect_to_view(raw_query: Option<&str>, force_type: Option<&str>) -> Response {
    let Ok(mut url) = reqwest::Url::parse("http://localhost/view") else {
        return Redirect::temporary("/view").into_response();
    };
    {
        let mut pairs = url.query_pairs_mut();
        if let Some(graph_type) = force_type {
            pairs.append_pair("type", graph_type);
        }
        if let Some(raw) = raw_query
            && let Ok(parsed) = reqwest::Url::parse(&format!("http://localhost/?{raw}"))
        {
            for (key, value) in parsed.query_pairs() {
                if key == "standalone" || (force_type.is_some() && key == "type") {
                    continue;
                }
                pairs.append_pair(&key, &value);
            }
        }
    }
    let target = match url.query() {
        Some(q) if !q.is_empty() => format!("/view?{q}"),
        _ => "/view".to_string(),
    };
    Redirect::temporary(&target).into_response()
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

async fn add_security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

fn internal_error(
    request_start: Instant,
    error_label: &'static str,
    message: impl Into<String>,
) -> Response {
    tracing::error!(error = %message.into(), label = error_label, "Internal request error");
    counter!("heatmap_http_requests_errors_total", "error" => error_label).increment(1);
    histogram!("heatmap_http_request_duration_seconds", "status" => "500")
        .record(request_start.elapsed().as_secs_f64());
    (StatusCode::INTERNAL_SERVER_ERROR, "Internal server error").into_response()
}

fn resolve_common_params(
    request_start: Instant,
    raw_id: Option<&str>,
    ranges_str: &str,
    timezone_str: &str,
    theme_str: &str,
    year_opt: Option<&str>,
) -> Result<ResolvedRequest, ParamError> {
    let Some(raw_id) = raw_id else {
        return Err(ParamError::bad_request(
            request_start,
            "missing_id",
            "Missing required parameter: id",
        ));
    };
    let id = validate_id(raw_id)
        .map(str::to_string)
        .map_err(|message| ParamError::bad_request(request_start, "invalid_id", message))?;

    counter!("heatmap_user_requests_total").increment(1);

    let ranges = validate_ranges(ranges_str)
        .map_err(|err| ParamError::bad_request(request_start, "invalid_ranges", err))?;
    let ranges_param = format!("{},{},{}", ranges[0], ranges[1], ranges[2]);

    let tz = validate_timezone(timezone_str).map_err(|err| {
        tracing::warn!("Unsupported timezone");
        ParamError::bad_request(request_start, "invalid_timezone", err)
    })?;

    let theme = validate_theme(theme_str)
        .map(str::to_string)
        .map_err(|err| ParamError::bad_request(request_start, "invalid_theme", err))?;

    let today = chrono::Utc::now().with_timezone(&tz).date_naive();
    let (start_date, end_date) = resolve_date_range(year_opt, today)
        .map_err(|err| ParamError::bad_request(request_start, "invalid_year", err))?;
    let year_param = year_opt.map(|_| start_date.year().to_string());

    let start_time = create_timezone_date(&tz, &start_date, 0, 0, 0)
        .map_err(|err| ParamError::internal(request_start, "invalid_start_date", err))?;
    let end_time = create_timezone_date(&tz, &end_date, 23, 59, 59)
        .map_err(|err| ParamError::internal(request_start, "invalid_end_date", err))?;

    Ok(ResolvedRequest {
        id,
        ranges,
        ranges_param,
        tz,
        theme,
        start_date,
        end_date,
        start_time,
        end_time,
        year_param,
    })
}

async fn fetch_user_spans(
    client: &reqwest::Client,
    user_range: &UserDateRange,
) -> Result<DayBuckets, FetchUserSpansError> {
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
        .append_pair("start_date", &user_range.start.to_rfc3339())
        .append_pair("end_date", &user_range.end.to_rfc3339());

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

    let content_length_hint = resp
        .content_length()
        .filter(|&len| len <= MAX_UPSTREAM_BODY_BYTES)
        .unwrap_or(0) as usize;

    let mut resp = resp.error_for_status().map_err(|err| {
        tracing::error!("Upstream returned an error status: {:?}", err);
        counter!("heatmap_upstream_errors_total", "type" => "fetch").increment(1);
        FetchUserSpansError::Fetch
    })?;

    // Stream chunks to enforce cap even when Transfer-Encoding: chunked omits Content-Length.
    let mut body = Vec::with_capacity(content_length_hint);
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

    let start_date = user_range.start.date_naive();
    let end_date = user_range.end.date_naive();
    let tz = user_range.tz;
    let day_buckets = tokio::task::spawn_blocking(move || {
        parse_spans_into_buckets(&body, start_date, end_date, tz)
    })
    .await
    .map_err(|err| {
        tracing::error!("JSON parse task failed: {:?}", err);
        counter!("heatmap_upstream_errors_total", "type" => "parse").increment(1);
        FetchUserSpansError::Parse
    })?
    .inspect_err(|&err| match err {
        FetchUserSpansError::DisabledPublicStats => {
            tracing::warn!(id = %user_range.id, "User has disabled public stats");
            counter!("heatmap_upstream_errors_total", "type" => "privacy").increment(1);
        }
        FetchUserSpansError::Api => {
            counter!("heatmap_upstream_errors_total", "type" => "api").increment(1);
        }
        FetchUserSpansError::Parse => {
            counter!("heatmap_upstream_errors_total", "type" => "parse").increment(1);
        }
        FetchUserSpansError::Fetch => {
            counter!("heatmap_upstream_errors_total", "type" => "fetch").increment(1);
        }
    })?;

    histogram!("heatmap_upstream_request_duration_seconds")
        .record(fetch_start.elapsed().as_secs_f64());
    Ok(day_buckets)
}

async fn get_day_buckets(
    state: &AppState,
    user_range: UserDateRange,
) -> Result<Arc<DayBuckets>, FetchUserSpansError> {
    if let Some(err) = state.negative_cache.get(&user_range).await {
        counter!("heatmap_cache_hits_total", "cache" => "negative").increment(1);
        return Err(err);
    }

    if state.request_cache.contains_key(&user_range) {
        counter!("heatmap_cache_hits_total", "cache" => "request").increment(1);
    }

    let client = state.http_client.clone();
    let upstream_semaphore = state.upstream_semaphore.clone();
    let negative_cache = state.negative_cache.clone();
    let range_for_fetch = user_range.clone();

    state
        .request_cache
        .try_get_with(user_range, async move {
            let _permit = upstream_semaphore
                .acquire_owned()
                .await
                .map_err(|_| FetchUserSpansError::Fetch)?;
            let day_buckets = match fetch_user_spans(&client, &range_for_fetch).await {
                Ok(day_buckets) => day_buckets,
                Err(err) => {
                    negative_cache.insert(range_for_fetch, err).await;
                    return Err(err);
                }
            };
            Ok(Arc::new(day_buckets))
        })
        .await
        .map_err(|err| *err)
}

async fn get_or_render_png(
    state: &AppState,
    params: &SvgParams,
    svg: Bytes,
) -> Result<Bytes, String> {
    if let Some(cached) = state.png_cache.get(params).await {
        counter!("heatmap_cache_hits_total", "cache" => "png").increment(1);
        return Ok(cached);
    }

    let semaphore = state.render_semaphore.clone();

    state
        .png_cache
        .try_get_with(params.clone(), async move {
            counter!("heatmap_cache_misses_total", "cache" => "png").increment(1);
            let permit = semaphore
                .acquire_owned()
                .await
                .map_err(|_| "Render queue closed".to_string())?;
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                let svg_str = std::str::from_utf8(&svg)
                    .map_err(|e| format!("Cached SVG is not valid UTF-8: {e}"))?;
                svg_to_png(svg_str)
            })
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

    let grid_width = cols * cell_size + cols.saturating_sub(1) * padding;
    let grid_height = DEFAULT_ROWS * cell_size + (DEFAULT_ROWS - 1) * padding;
    let total_width = (weekday_width + grid_width).max(if show_labels { legend_width } else { 0 });
    let total_height = month_height + grid_height + legend_height;

    const STACK_DAYS: usize = 370;
    let mut stack_secs = [0u32; STACK_DAYS];
    let mut heap_secs: Vec<u32>;
    let secs_slice: &mut [u32] = if all_dates.len() <= STACK_DAYS {
        &mut stack_secs[..all_dates.len()]
    } else {
        heap_secs = vec![0u32; all_dates.len()];
        &mut heap_secs
    };

    // Look up each date once to both compute max_duration and populate cell values.
    let mut max_duration = 0u32;
    if !day_buckets.is_empty() {
        for (slot, date) in secs_slice.iter_mut().zip(all_dates.iter()) {
            let s = day_buckets.get(date).copied().unwrap_or(0);
            *slot = s;
            if s > max_duration {
                max_duration = s;
            }
        }
    }

    let (palette, dark_palette) = resolve_theme_palettes(&params.theme);
    let has_dynamic_theme = dark_palette.is_some();
    let text_color = HexColor::from_color(palette.text_color());
    let text_color_str = text_color.as_str();
    let palette_colors = palette.all_colors();
    let hex_colors: [HexColor; 5] = [
        HexColor::from_color(palette_colors[0]),
        HexColor::from_color(palette_colors[1]),
        HexColor::from_color(palette_colors[2]),
        HexColor::from_color(palette_colors[3]),
        HexColor::from_color(palette_colors[4]),
    ];

    let est_per_cell = if has_dynamic_theme { 132 } else { 120 };
    let est_labels = if show_labels { 3072 } else { 0 };
    let est_style = if has_dynamic_theme { 160 } else { 0 };
    let mut out =
        String::with_capacity(128 + est_style + est_labels + all_dates.len() * est_per_cell);

    out.push_str("<svg width=\"");
    push_usize(&mut out, total_width);
    out.push_str("\" height=\"");
    push_usize(&mut out, total_height);
    out.push_str("\" viewBox=\"0 0 ");
    push_usize(&mut out, total_width);
    out.push(' ');
    push_usize(&mut out, total_height);
    out.push_str("\" xmlns=\"http://www.w3.org/2000/svg\">");

    if let Some(dp) = dark_palette {
        out.push_str("<style>@media(prefers-color-scheme:dark){.t{fill:");
        out.push_str(HexColor::from_color(dp.text_color()).as_str());
        out.push('}');
        for (i, c) in dp.all_colors().iter().enumerate() {
            out.push_str(".l");
            out.push((b'0' + i as u8) as char);
            out.push_str("{fill:");
            out.push_str(HexColor::from_color(*c).as_str());
            out.push('}');
        }
        out.push_str("}</style>");
    }

    let step = cell_size + padding;

    if show_labels {
        write_month_labels(
            &mut out,
            all_dates,
            start_offset,
            text_color_str,
            has_dynamic_theme,
            step,
            weekday_width,
        );
        write_weekday_labels(
            &mut out,
            text_color_str,
            has_dynamic_theme,
            cell_size,
            step,
            month_height,
        );
    }

    let radius = (params.rounding.min(100) as f32 / 200.0) * cell_size as f32;
    let mut radius_fmt = StackFmt::new();
    let _ = write!(radius_fmt, "{radius}");
    let radius_str = radius_fmt.as_str();

    let mut cs_fmt = StackFmt::new();
    push_usize_to_stack(&mut cs_fmt, cell_size);
    let cs_str = cs_fmt.as_str();

    for (i, (date, &seconds)) in all_dates.iter().zip(secs_slice.iter()).enumerate() {
        let slot = i + start_offset;
        let col = slot / DEFAULT_ROWS;
        let row = slot % DEFAULT_ROWS;
        let x = weekday_width + col * step;
        let y = month_height + row * step;

        let level = level_index(seconds, max_duration, ranges);
        let fill_str = hex_colors[level].as_str();

        // Keep width/height/rx/ry as XML attributes so usvg 0.47 renders PNGs properly.
        out.push_str("<rect x=\"");
        push_usize(&mut out, x);
        out.push_str("\" y=\"");
        push_usize(&mut out, y);
        out.push_str("\" width=\"");
        out.push_str(cs_str);
        out.push_str("\" height=\"");
        out.push_str(cs_str);
        out.push_str("\" fill=\"");
        out.push_str(fill_str);
        out.push_str("\" rx=\"");
        out.push_str(radius_str);
        out.push_str("\" ry=\"");
        out.push_str(radius_str);
        if has_dynamic_theme {
            out.push_str("\" class=\"l");
            out.push((b'0' + level as u8) as char);
        }
        out.push_str("\"><title>");
        write_cell_label_xml(&mut out, date, seconds);
        out.push_str("</title></rect>");
    }

    if show_labels {
        write_legend(
            &mut out,
            &hex_colors,
            text_color_str,
            has_dynamic_theme,
            month_height,
            grid_height,
            total_width,
            legend_width,
            legend_box_size,
        );
    }

    out.push_str("</svg>");
    out
}

#[inline]
fn push_usize_to_stack(fmt: &mut StackFmt, mut n: usize) {
    let mut tmp = [0u8; 20];
    let mut i = tmp.len();
    if n == 0 {
        fmt.buf[0] = b'0';
        fmt.len = 1;
        return;
    }
    while n > 0 {
        i -= 1;
        tmp[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    let slice = &tmp[i..];
    fmt.buf[..slice.len()].copy_from_slice(slice);
    fmt.len = slice.len();
}

fn write_month_labels(
    out: &mut String,
    all_dates: &[NaiveDate],
    start_offset: usize,
    text_color: &str,
    has_dynamic_theme: bool,
    step: usize,
    weekday_width: usize,
) {
    out.push_str("<g>");
    let mut last_month: Option<u32> = None;
    let mut last_col: Option<usize> = None;

    for (i, date) in all_dates.iter().enumerate() {
        let slot = i + start_offset;
        let col = slot / DEFAULT_ROWS;
        let row = slot % DEFAULT_ROWS;

        if row == 0 {
            let month = date.month();
            if last_month != Some(month) {
                last_month = Some(month);
                if last_col.is_some_and(|prev| col < prev + 2) {
                    continue;
                }
                last_col = Some(col);
                let x = weekday_width + col * step;
                let label = MONTH_LABELS[(month - 1) as usize];
                out.push_str("<text x=\"");
                push_usize(out, x);
                out.push_str("\" y=\"10\" fill=\"");
                out.push_str(text_color);
                out.push_str("\" font-size=\"10px\" font-family=\"");
                out.push_str(FONT_FAMILY);
                if has_dynamic_theme {
                    out.push_str("\" class=\"t");
                }
                out.push_str("\">");
                out.push_str(label);
                out.push_str("</text>");
            }
        }
    }
    out.push_str("</g>");
}

fn write_weekday_labels(
    out: &mut String,
    text_color: &str,
    has_dynamic_theme: bool,
    cell_size: usize,
    step: usize,
    month_height: usize,
) {
    out.push_str("<g>");
    for (row, label) in WEEKDAY_LABELS {
        let y = (month_height + row * step) as f32 + cell_size as f32 / 2.0 + 3.5;
        out.push_str("<text x=\"0\" y=\"");
        let _ = write!(out, "{y}");
        out.push_str("\" fill=\"");
        out.push_str(text_color);
        out.push_str("\" font-size=\"10px\" font-family=\"");
        out.push_str(FONT_FAMILY);
        if has_dynamic_theme {
            out.push_str("\" class=\"t");
        }
        out.push_str("\">");
        out.push_str(label);
        out.push_str("</text>");
    }
    out.push_str("</g>");
}

#[expect(
    clippy::too_many_arguments,
    reason = "Internal SVG legend writer keeps layout parameters explicit without heap indirection"
)]
fn write_legend(
    out: &mut String,
    hex_colors: &[HexColor; 5],
    text_color: &str,
    has_dynamic_theme: bool,
    month_height: usize,
    grid_height: usize,
    total_width: usize,
    legend_width: usize,
    legend_box_size: usize,
) {
    out.push_str("<g>");
    let legend_y = month_height + grid_height + 6;
    let legend_start_x = total_width.saturating_sub(legend_width);
    let text_y = legend_y + legend_box_size.saturating_sub(1);

    out.push_str("<text x=\"");
    push_usize(out, legend_start_x);
    out.push_str("\" y=\"");
    push_usize(out, text_y);
    out.push_str("\" fill=\"");
    out.push_str(text_color);
    out.push_str("\" font-size=\"10px\" font-family=\"");
    out.push_str(FONT_FAMILY);
    if has_dynamic_theme {
        out.push_str("\" class=\"t");
    }
    out.push_str("\">Less</text>");

    let box_start_x = legend_start_x + 28;
    for (i, hex) in hex_colors.iter().enumerate() {
        out.push_str("<rect x=\"");
        push_usize(out, box_start_x + i * (legend_box_size + 2));
        out.push_str("\" y=\"");
        push_usize(out, legend_y);
        out.push_str("\" width=\"");
        push_usize(out, legend_box_size);
        out.push_str("\" height=\"");
        push_usize(out, legend_box_size);
        out.push_str("\" fill=\"");
        out.push_str(hex.as_str());
        out.push_str("\" rx=\"2\" ry=\"2");
        if has_dynamic_theme {
            out.push_str("\" class=\"l");
            out.push((b'0' + i as u8) as char);
        }
        out.push_str("\"/>");
    }

    out.push_str("<text x=\"");
    push_usize(out, box_start_x + 5 * (legend_box_size + 2) + 2);
    out.push_str("\" y=\"");
    push_usize(out, text_y);
    out.push_str("\" fill=\"");
    out.push_str(text_color);
    out.push_str("\" font-size=\"10px\" font-family=\"");
    out.push_str(FONT_FAMILY);
    if has_dynamic_theme {
        out.push_str("\" class=\"t");
    }
    out.push_str("\">More</text></g>");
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
    params(SvgParams, HeatmapExtraParams),
    responses(
        (status = 200, description = "Frontend page or rendered SVG/PNG heatmap", content(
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
    Query(extra): Query<HeatmapExtraParams>,
    OriginalUri(uri): OriginalUri,
) -> Response {
    if extra.standalone {
        return redirect_to_view(uri.query(), None);
    }

    if params.id.is_none() || uri.query().is_none_or(|query| query.trim().is_empty()) {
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
    extra: HeatmapExtraParams,
    path: &str,
) -> Response {
    let request_start = Instant::now();
    counter!("heatmap_http_requests_total", "type" => "heatmap").increment(1);

    let vary_user_agent = extra.format.is_none();
    let output_format = if let Some(fmt) = extra.format {
        fmt
    } else if is_slack_user_agent(&headers) {
        OutputFormat::Png
    } else {
        OutputFormat::Svg
    };
    let content_type = if output_format == OutputFormat::Png {
        "image/png"
    } else {
        "image/svg+xml"
    };

    let common = match resolve_common_params(
        request_start,
        params.id.as_deref(),
        &params.ranges,
        &params.timezone,
        &params.theme,
        params.year.as_deref(),
    ) {
        Ok(common) => common,
        Err(err) => return err.into_response(),
    };

    tracing::info!(path, id = %common.id, format = ?output_format, "Heatmap request");

    params.id = Some(common.id.clone());
    params.ranges = common.ranges_param;
    params.timezone = common.tz.name().to_string();
    params.theme = common.theme;
    params.year = common.year_param;

    match validate_heatmap_cell_size(params.cell_size) {
        Ok(cell_size) => params.cell_size = cell_size,
        Err(err) => return bad_request(request_start, "invalid_cell_size", err),
    }

    match validate_padding(params.padding) {
        Ok(padding) => params.padding = padding,
        Err(err) => return bad_request(request_start, "invalid_padding", err),
    }

    if let Err(err) = validate_rounding(params.rounding) {
        return bad_request(request_start, "invalid_rounding", err);
    }

    let wants_png = output_format == OutputFormat::Png;
    if wants_png && let Some(png) = state.png_cache.get(&params).await {
        counter!("heatmap_cache_hits_total", "cache" => "png").increment(1);
        histogram!("heatmap_http_request_duration_seconds", "status" => "200")
            .record(request_start.elapsed().as_secs_f64());
        return (
            StatusCode::OK,
            build_headers(content_type, vary_user_agent),
            png,
        )
            .into_response();
    }

    let svg_content = if let Some(cached) = state.response_cache.get(&params).await {
        counter!("heatmap_cache_hits_total", "cache" => "response").increment(1);
        cached
    } else {
        let user_range = UserDateRange {
            id: common.id,
            tz: common.tz,
            start: common.start_time,
            end: common.end_time,
        };
        let state_for_build = state.clone();
        let params_for_build = params.clone();
        let ranges = common.ranges;
        let (start_date, end_date) = (common.start_date, common.end_date);

        // Single-flight: concurrent requests for the same uncached heatmap share one
        // upstream fetch and one off-thread SVG render.
        match state
            .response_cache
            .try_get_with(params.clone(), async move {
                counter!("heatmap_cache_misses_total", "cache" => "response").increment(1);
                let day_buckets = get_day_buckets(&state_for_build, user_range)
                    .await
                    .map_err(RenderError::Upstream)?;
                let permit = state_for_build
                    .render_semaphore
                    .clone()
                    .acquire_owned()
                    .await
                    .map_err(|_| RenderError::Render("Render queue closed".to_string()))?;
                tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    let all_dates = generate_date_range(start_date, end_date);
                    Bytes::from(create_svg_document(
                        &all_dates,
                        &day_buckets,
                        &ranges,
                        &params_for_build,
                    ))
                })
                .await
                .map_err(|e| RenderError::Render(format!("Heatmap render task failed: {}", e)))
            })
            .await
        {
            Ok(svg) => svg,
            Err(err) => match err.as_ref() {
                RenderError::Upstream(upstream_err) => {
                    let (status, status_label, error_label) = upstream_err.http_meta();
                    counter!("heatmap_http_requests_errors_total", "error" => error_label)
                        .increment(1);
                    histogram!("heatmap_http_request_duration_seconds", "status" => status_label)
                        .record(request_start.elapsed().as_secs_f64());
                    return (status, upstream_err.message()).into_response();
                }
                RenderError::Render(msg) => {
                    return internal_error(request_start, "heatmap_render_error", msg.clone());
                }
            },
        }
    };

    if wants_png {
        return match get_or_render_png(&state, &params, svg_content).await {
            Ok(png) => {
                histogram!("heatmap_http_request_duration_seconds", "status" => "200")
                    .record(request_start.elapsed().as_secs_f64());
                return (
                    StatusCode::OK,
                    build_headers(content_type, vary_user_agent),
                    png,
                )
                    .into_response();
            }
            Err(e) => internal_error(request_start, "png_render_error", e),
        };
    }

    histogram!("heatmap_http_request_duration_seconds", "status" => "200")
        .record(request_start.elapsed().as_secs_f64());
    (
        StatusCode::OK,
        build_headers(content_type, vary_user_agent),
        svg_content,
    )
        .into_response()
}

/// Animated snake SVG endpoint.
///
/// Renders a snake animation that eats the activity dots for the requested user and date range.
#[utoipa::path(
    get,
    path = "/snake",
    tag = "snake",
    params(snake::SnakeParams, StandaloneParam),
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
    Query(extra): Query<StandaloneParam>,
    OriginalUri(uri): OriginalUri,
) -> Response {
    if extra.standalone {
        return redirect_to_view(uri.query(), Some("snake"));
    }

    let request_start = Instant::now();
    counter!("heatmap_http_requests_total", "type" => "snake").increment(1);

    let common = match resolve_common_params(
        request_start,
        params.id.as_deref(),
        &params.ranges,
        &params.timezone,
        &params.theme,
        params.year.as_deref(),
    ) {
        Ok(common) => common,
        Err(err) => return err.into_response(),
    };

    tracing::info!(path = uri.path(), id = %common.id, "Snake request");

    params.id = Some(common.id.clone());
    params.ranges = common.ranges_param;
    params.timezone = common.tz.name().to_string();
    params.theme = common.theme;
    params.year = common.year_param;

    match validate_speed(params.speed) {
        Ok(speed) => params.speed = speed,
        Err(message) => return bad_request(request_start, "invalid_speed", message),
    }

    match validate_snake_cell_size(params.cell_size) {
        Ok(cell_size) => params.cell_size = cell_size,
        Err(err) => return bad_request(request_start, "invalid_cell_size", err),
    }

    match validate_snake_dot_size(params.dot_size) {
        Ok(dot_size) => params.dot_size = dot_size,
        Err(err) => return bad_request(request_start, "invalid_dot_size", err),
    }

    params.snake_color = match params.snake_color.as_deref() {
        Some(raw_color) => match validate_snake_color(raw_color) {
            Ok(color) => Some(color),
            Err(err) => return bad_request(request_start, "invalid_snake_color", err),
        },
        None => None,
    };

    params.canonicalize_defaults();

    if let Some(svg_content) = state.snake_response_cache.get(&params).await {
        counter!("heatmap_cache_hits_total", "cache" => "snake_response").increment(1);
        histogram!("heatmap_http_request_duration_seconds", "status" => "200")
            .record(request_start.elapsed().as_secs_f64());
        return (
            StatusCode::OK,
            build_headers("image/svg+xml", false),
            svg_content,
        )
            .into_response();
    }

    let user_range = UserDateRange {
        id: common.id,
        tz: common.tz,
        start: common.start_time,
        end: common.end_time,
    };

    let state_for_build = state.clone();
    let params_for_build = params.clone();
    let ranges = common.ranges;
    let (start_date, end_date) = (common.start_date, common.end_date);

    // Single-flight: concurrent requests for the same uncached snake SVG share one
    // upstream fetch and one off-thread animation render.
    let svg_content = match state
        .snake_response_cache
        .try_get_with(params, async move {
            counter!("heatmap_cache_misses_total", "cache" => "snake_response").increment(1);
            let day_buckets = get_day_buckets(&state_for_build, user_range)
                .await
                .map_err(RenderError::Upstream)?;
            let permit = state_for_build
                .render_semaphore
                .clone()
                .acquire_owned()
                .await
                .map_err(|_| RenderError::Render("Render queue closed".to_string()))?;
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                let all_dates = generate_date_range(start_date, end_date);
                Bytes::from(snake::generate_snake_animation_svg(
                    &all_dates,
                    &day_buckets,
                    &ranges,
                    &params_for_build,
                ))
            })
            .await
            .map_err(|e| RenderError::Render(format!("Snake render task failed: {}", e)))
        })
        .await
    {
        Ok(svg) => svg,
        Err(err) => match err.as_ref() {
            RenderError::Upstream(upstream_err) => {
                let (status, status_label, error_label) = upstream_err.http_meta();
                counter!("heatmap_http_requests_errors_total", "error" => error_label).increment(1);
                histogram!("heatmap_http_request_duration_seconds", "status" => status_label)
                    .record(request_start.elapsed().as_secs_f64());
                return (status, upstream_err.message()).into_response();
            }
            RenderError::Render(msg) => {
                return internal_error(request_start, "snake_render_error", msg.clone());
            }
        },
    };

    histogram!("heatmap_http_request_duration_seconds", "status" => "200")
        .record(request_start.elapsed().as_secs_f64());

    (
        StatusCode::OK,
        build_headers("image/svg+xml", false),
        svg_content,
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

fn parse_port(raw: Option<&str>) -> u16 {
    let Some(raw) = raw else {
        return DEFAULT_LISTEN_PORT;
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return DEFAULT_LISTEN_PORT;
    }
    match trimmed.parse::<u16>() {
        Ok(port) if port > 0 => port,
        _ => {
            tracing::warn!(port = ?trimmed, "Invalid {} value, defaulting to {}", PORT_ENV, DEFAULT_LISTEN_PORT);
            DEFAULT_LISTEN_PORT
        }
    }
}

fn resolve_listen_port() -> u16 {
    parse_port(std::env::var(PORT_ENV).ok().as_deref())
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
        Ok(bytes) => {
            let gzip = std::fs::read(static_dir.join("index.html.gz"))
                .ok()
                .map(Bytes::from);
            let br = std::fs::read(static_dir.join("index.html.br"))
                .ok()
                .map(Bytes::from);
            Some(CachedIndex::from_bytes(Bytes::from(bytes), gzip, br))
        }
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
        .connect_timeout(DEFAULT_CONNECT_TIMEOUT)
        .timeout(DEFAULT_UPSTREAM_TIMEOUT)
        .gzip(true)
        .brotli(true)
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
        upstream_semaphore: Arc::new(Semaphore::new(render_permits * 2)),
        response_cache: Cache::builder()
            .max_capacity(MAX_RESPONSE_CACHE_BYTES)
            .weigher(cache_entry_weight)
            .time_to_live(Duration::from_secs(RESPONSE_CACHE_DURATION_SECONDS))
            .build(),
        png_cache: Cache::builder()
            .max_capacity(MAX_PNG_CACHE_BYTES)
            .weigher(cache_entry_weight)
            .time_to_live(Duration::from_secs(RESPONSE_CACHE_DURATION_SECONDS))
            .build(),
        request_cache: Cache::builder()
            .max_capacity(MAX_REQUEST_CACHE_ENTRIES)
            .time_to_live(Duration::from_secs(REQUEST_CACHE_DURATION_SECONDS))
            .build(),
        negative_cache: Cache::builder()
            .max_capacity(MAX_NEGATIVE_CACHE_ENTRIES)
            .expire_after(NegativeCacheExpiry)
            .build(),
        snake_response_cache: Cache::builder()
            .max_capacity(MAX_RESPONSE_CACHE_BYTES)
            .weigher(cache_entry_weight)
            .time_to_live(Duration::from_secs(RESPONSE_CACHE_DURATION_SECONDS))
            .build(),
    };

    let (router, openapi) = OpenApiRouter::<AppState>::with_openapi(ApiDoc::openapi())
        .routes(routes!(root_handler))
        .routes(routes!(health))
        .routes(routes!(make_snake_svg))
        .split_for_parts();

    let openapi_json = match serde_json::to_vec(&openapi) {
        Ok(bytes) => Bytes::from(bytes),
        Err(err) => {
            tracing::error!("Failed to serialize OpenAPI document: {}", err);
            return;
        }
    };
    let cors = CorsLayer::new().allow_origin(Any).allow_methods([
        Method::GET,
        Method::HEAD,
        Method::OPTIONS,
    ]);

    let mut app = router
        .merge(Scalar::with_url("/docs", openapi).title("Hackatime Heatmap API"))
        .route(
            "/api-docs/openapi.json",
            get(move || {
                let openapi_json = openapi_json.clone();
                async move {
                    (
                        [(
                            header::CONTENT_TYPE,
                            HeaderValue::from_static("application/json"),
                        )],
                        openapi_json,
                    )
                }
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
        .layer(middleware::from_fn(add_security_headers))
        .layer(CompressionLayer::new().gzip(true))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            DEFAULT_REQUEST_TIMEOUT,
        ))
        .layer(CatchPanicLayer::new())
        .layer(cors);

    // Must wrap the outer Router so trailing slashes are stripped before route matching.
    let app = NormalizePathLayer::trim_trailing_slash().layer(app);

    let port = resolve_listen_port();
    let bind_addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = match tokio::net::TcpListener::bind(bind_addr).await {
        Ok(listener) => listener,
        Err(e) => {
            tracing::error!("Failed to bind to {}: {}", bind_addr, e);
            return;
        }
    };
    tracing::info!("Listening on http://localhost:{}", port);
    if let Err(e) = axum::serve(listener, ServiceExt::<Request>::into_make_service(app))
        .with_graceful_shutdown(shutdown_signal())
        .await
    {
        tracing::error!("Server error: {}", e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snake::validate_css_color;
    use moka::Expiry;

    #[test]
    fn parse_port_handles_valid_empty_and_invalid_values() {
        assert_eq!(parse_port(None), DEFAULT_LISTEN_PORT);
        assert_eq!(parse_port(Some("")), DEFAULT_LISTEN_PORT);
        assert_eq!(parse_port(Some("0")), DEFAULT_LISTEN_PORT);
        assert_eq!(parse_port(Some("abc")), DEFAULT_LISTEN_PORT);
        assert_eq!(parse_port(Some("9000")), 9000);
        assert_eq!(parse_port(Some(" 8080 ")), 8080);
    }

    #[test]
    fn redirect_to_view_strips_standalone_and_stays_relative() {
        let resp = redirect_to_view(Some("id=263&standalone=true&theme=dark"), Some("snake"));
        let location = resp
            .headers()
            .get(header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(location.starts_with("/view?"));
        assert!(!location.starts_with("//"));
        assert!(location.contains("type=snake"));
        assert!(location.contains("id=263"));
        assert!(!location.contains("standalone"));
    }

    #[test]
    fn negative_cache_expiry_separates_privacy_and_transient_errors() {
        let dummy_tz: Tz = "UTC".parse().unwrap();
        let now_dt = chrono::Utc::now().with_timezone(&dummy_tz);
        let key = UserDateRange {
            id: "263".to_string(),
            tz: dummy_tz,
            start: now_dt,
            end: now_dt,
        };
        let expiry = NegativeCacheExpiry;
        let created = Instant::now();

        assert_eq!(
            expiry.expire_after_create(&key, &FetchUserSpansError::DisabledPublicStats, created),
            Some(Duration::from_secs(NEGATIVE_CACHE_PRIVACY_DURATION_SECONDS))
        );
        assert_eq!(
            expiry.expire_after_create(&key, &FetchUserSpansError::Fetch, created),
            Some(Duration::from_secs(
                NEGATIVE_CACHE_TRANSIENT_DURATION_SECONDS
            ))
        );
    }

    #[test]
    fn validate_id_blocks_path_traversal_and_invalid_chars() {
        assert_eq!(validate_id("263"), Ok("263"));
        assert_eq!(validate_id("user_name-1.0"), Ok("user_name-1.0"));
        assert!(validate_id("").is_err());
        assert!(validate_id(".").is_err());
        assert!(validate_id("..").is_err());
        assert!(validate_id("../admin").is_err());
        assert!(validate_id("a\\b").is_err());
        assert!(validate_id(&"a".repeat(65)).is_err());
    }

    #[test]
    fn validate_css_color_allows_hex_and_blocks_injection() {
        assert_eq!(validate_css_color("#abc"), Some("#abc"));
        assert_eq!(validate_css_color("#7c3aed"), Some("#7c3aed"));
        assert_eq!(validate_css_color(" #7c3aedff "), Some("#7c3aedff"));
        assert_eq!(validate_css_color("red"), None);
        assert_eq!(validate_css_color("#fff;background:url(x)"), None);
        assert_eq!(validate_css_color("#12"), None);
    }

    #[test]
    fn validate_ranges_enforces_strictly_descending_bounds() {
        assert_eq!(validate_ranges("70,30,10").unwrap(), [70, 30, 10]);
        assert!(validate_ranges("30,30,10").is_err());
        assert!(validate_ranges("10,30,70").is_err());
        assert!(validate_ranges("101,30,10").is_err());
        assert!(validate_ranges("70,30,0").is_err());
        assert!(validate_ranges("70,30").is_err());
        assert!(validate_ranges("70,30,10,5").is_err());
        assert_eq!(
            validate_ranges("101,30,10,5").unwrap_err(),
            "Invalid ranges parameter, must be three comma-separated integers"
        );
    }

    #[test]
    fn parse_spans_into_buckets_streams_and_handles_errors() {
        let tz: Tz = "UTC".parse().unwrap();
        let start = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2025, 12, 31).unwrap();
        let s_ts =
            create_timezone_date(&tz, &NaiveDate::from_ymd_opt(2025, 5, 1).unwrap(), 10, 0, 0)
                .unwrap()
                .timestamp() as f64;

        let ok_json = format!(
            r#"{{"extra":[1,2,3],"spans":[{{"start_time":{s_ts},"end_time":{},"duration":1200,"project":"x"}}],"error":""}}"#,
            s_ts + 3600.0
        );
        let buckets = parse_spans_into_buckets(ok_json.as_bytes(), start, end, tz).unwrap();
        assert_eq!(
            buckets.get(&NaiveDate::from_ymd_opt(2025, 5, 1).unwrap()),
            Some(&1200)
        );

        // Privacy error (case-insensitive)
        let priv_json = br#"{"spans":[],"error":"User Has Disabled Public Stats"}"#;
        assert_eq!(
            parse_spans_into_buckets(priv_json, start, end, tz),
            Err(FetchUserSpansError::DisabledPublicStats)
        );

        // Generic API error
        let api_json = br#"{"error":"rate limited"}"#;
        assert_eq!(
            parse_spans_into_buckets(api_json, start, end, tz),
            Err(FetchUserSpansError::Api)
        );

        // Empty object (default empty spans and error)
        assert!(
            parse_spans_into_buckets(br#"{}"#, start, end, tz)
                .unwrap()
                .is_empty()
        );

        // Malformed JSON and trailing garbage
        assert_eq!(
            parse_spans_into_buckets(br#"{"spans": ["#, start, end, tz),
            Err(FetchUserSpansError::Parse)
        );
        assert_eq!(
            parse_spans_into_buckets(br#"{} trailing"#, start, end, tz),
            Err(FetchUserSpansError::Parse)
        );
    }

    #[test]
    fn build_headers_sets_vary_only_for_auto_format() {
        let auto_svg = build_headers("image/svg+xml", true);
        assert_eq!(
            auto_svg.get(header::VARY).and_then(|v| v.to_str().ok()),
            Some("User-Agent")
        );

        let explicit_svg = build_headers("image/svg+xml", false);
        assert!(explicit_svg.get(header::VARY).is_none());

        let explicit_png = build_headers("image/png", false);
        assert!(explicit_png.get(header::VARY).is_none());

        let snake_svg = build_headers("image/svg+xml", false);
        assert!(snake_svg.get(header::VARY).is_none());
    }

    #[test]
    fn snake_params_canonicalize_defaults_merges_equivalent_keys() {
        let mut omitted = snake::SnakeParams {
            id: Some("263".to_string()),
            ..Default::default()
        };
        let mut explicit = snake::SnakeParams {
            id: Some("263".to_string()),
            cell_size: Some(snake::DEFAULT_SNAKE_CELL_SIZE),
            dot_size: None,
            speed: Some(snake::DEFAULT_SNAKE_SPEED_MS),
            snake_color: Some("#7C3AED".to_string()),
            ..Default::default()
        };

        omitted.canonicalize_defaults();
        explicit.canonicalize_defaults();

        assert_eq!(omitted, explicit);
        assert_eq!(omitted.cell_size, Some(snake::DEFAULT_SNAKE_CELL_SIZE));
        assert_eq!(omitted.speed, Some(snake::DEFAULT_SNAKE_SPEED_MS));
        assert_eq!(
            omitted.snake_color.as_deref(),
            Some(snake::DEFAULT_SNAKE_COLOR)
        );

        // dot_size larger than cell_size canonicalizes to cell_size.
        let mut clamped_a = snake::SnakeParams {
            id: Some("263".to_string()),
            cell_size: Some(14),
            dot_size: Some(40),
            ..Default::default()
        };
        let mut clamped_b = snake::SnakeParams {
            id: Some("263".to_string()),
            cell_size: Some(14),
            dot_size: Some(14),
            ..Default::default()
        };
        clamped_a.canonicalize_defaults();
        clamped_b.canonicalize_defaults();
        assert_eq!(clamped_a, clamped_b);

        // When cell_size * 0.75 is an integer (e.g. 12 * 0.75 = 9), omitted matches explicit.
        let mut exact_dot_omitted = snake::SnakeParams {
            id: Some("263".to_string()),
            cell_size: Some(12),
            dot_size: None,
            ..Default::default()
        };
        let mut exact_dot_explicit = snake::SnakeParams {
            id: Some("263".to_string()),
            cell_size: Some(12),
            dot_size: Some(9),
            ..Default::default()
        };
        exact_dot_omitted.canonicalize_defaults();
        exact_dot_explicit.canonicalize_defaults();
        assert_eq!(exact_dot_omitted, exact_dot_explicit);

        // When cell_size * 0.75 is fractional (14 * 0.75 = 10.5), None stays distinct from Some(10).
        let mut frac_dot_explicit = snake::SnakeParams {
            id: Some("263".to_string()),
            cell_size: Some(14),
            dot_size: Some(10),
            ..Default::default()
        };
        frac_dot_explicit.canonicalize_defaults();
        assert_ne!(omitted, frac_dot_explicit);
    }

    #[test]
    fn serve_index_html_selects_precompressed_variants_and_etags() {
        let index = CachedIndex::from_bytes(
            Bytes::from_static(b"<html>raw</html>"),
            Some(Bytes::from_static(b"gzip-bytes")),
            Some(Bytes::from_static(b"br-bytes")),
        );

        let mut br_req = AxumHeaderMap::new();
        br_req.insert(
            header::ACCEPT_ENCODING,
            HeaderValue::from_static("gzip, deflate, br"),
        );
        let br_resp = serve_index_html(&index, &br_req);
        assert_eq!(br_resp.status(), StatusCode::OK);
        assert_eq!(
            br_resp
                .headers()
                .get(header::CONTENT_ENCODING)
                .and_then(|v| v.to_str().ok()),
            Some("br")
        );
        assert_eq!(
            br_resp
                .headers()
                .get(header::VARY)
                .and_then(|v| v.to_str().ok()),
            Some("Accept-Encoding")
        );
        let br_etag = br_resp.headers().get(header::ETAG).unwrap().clone();
        assert_eq!(br_etag, index.etag_br);

        let mut gz_req = AxumHeaderMap::new();
        gz_req.insert(
            header::ACCEPT_ENCODING,
            HeaderValue::from_static("gzip, br;q=0"),
        );
        let gz_resp = serve_index_html(&index, &gz_req);
        assert_eq!(
            gz_resp
                .headers()
                .get(header::CONTENT_ENCODING)
                .and_then(|v| v.to_str().ok()),
            Some("gzip")
        );
        assert_eq!(
            gz_resp.headers().get(header::ETAG).unwrap(),
            &index.etag_gzip
        );

        let raw_req = AxumHeaderMap::new();
        let raw_resp = serve_index_html(&index, &raw_req);
        assert!(raw_resp.headers().get(header::CONTENT_ENCODING).is_none());
        assert_eq!(raw_resp.headers().get(header::ETAG).unwrap(), &index.etag);

        // Matching ETag returns 304 Not Modified.
        let mut not_mod_req = br_req;
        not_mod_req.insert(header::IF_NONE_MATCH, br_etag);
        let not_mod_resp = serve_index_html(&index, &not_mod_req);
        assert_eq!(not_mod_resp.status(), StatusCode::NOT_MODIFIED);
        assert_eq!(
            not_mod_resp
                .headers()
                .get(header::CONTENT_ENCODING)
                .and_then(|v| v.to_str().ok()),
            Some("br")
        );
    }

    #[tokio::test]
    async fn render_permit_stays_held_after_future_is_dropped() {
        let semaphore = Arc::new(Semaphore::new(1));
        let (started_tx, started_rx) = tokio::sync::oneshot::channel::<()>();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();

        let sem_for_task = semaphore.clone();
        let fut = async move {
            let permit = sem_for_task.acquire_owned().await.unwrap();
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                let _ = started_tx.send(());
                let _ = release_rx.recv();
                let _ = done_tx.send(());
            })
            .await
            .unwrap();
        };

        // Simulate request timeout dropping the outer future once spawn_blocking has started.
        let mut timed = Box::pin(fut);
        tokio::select! {
            _ = &mut timed => panic!("task should still be blocked"),
            _ = started_rx => {}
        }
        drop(timed);

        assert_eq!(
            semaphore.available_permits(),
            0,
            "permit must remain held while blocking render task is still running"
        );

        release_tx.send(()).unwrap();
        done_rx.await.unwrap();
        // Give the blocking thread a brief moment to drop the permit after sending done_tx.
        let permit =
            tokio::time::timeout(Duration::from_secs(2), semaphore.clone().acquire_owned())
                .await
                .expect("permit should be released once blocking task finishes")
                .unwrap();
        drop(permit);
        assert_eq!(semaphore.available_permits(), 1);
    }

    #[test]
    fn load_font_bytes_handles_env_override_and_missing_paths() {
        let missing = "/nonexistent/hackatime-heatmap-missing-font.ttf";
        assert!(load_font_bytes(Some(missing), &[missing]).is_none());
        assert!(load_font_bytes(Some("   "), &[missing]).is_none());
        assert!(load_font_bytes(None, &[]).is_none());

        if let Some(existing) = FALLBACK_FONT_PATHS.iter().find(|p| Path::new(p).is_file()) {
            let (path, bytes) = load_font_bytes(Some(missing), &[*existing]).unwrap();
            assert_eq!(path, PathBuf::from(existing));
            assert!(!bytes.is_empty());

            let (env_path, env_bytes) = load_font_bytes(Some(existing), &[]).unwrap();
            assert_eq!(env_path, PathBuf::from(existing));
            assert!(!env_bytes.is_empty());
        }
    }

    #[test]
    fn configure_fonts_loads_single_face_and_renders_visible_labels() {
        let mut options = resvg::usvg::Options::default();
        let loaded_single = configure_fonts(&mut options, None, FALLBACK_FONT_PATHS);
        if FALLBACK_FONT_PATHS.iter().any(|p| Path::new(p).is_file()) {
            assert!(loaded_single);
            assert_eq!(options.fontdb.len(), 1);
        }

        let dates = generate_date_range(
            NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
        );
        let buckets = DayBuckets::new();
        let labeled_svg = create_svg_document(
            &dates,
            &buckets,
            &[70, 30, 10],
            &SvgParams {
                labels: true,
                ..SvgParams::default()
            },
        );
        let png = svg_to_png(&labeled_svg).unwrap();
        assert!(png.len() > 100);
        let pixmap = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
        let visible_pixels = pixmap.pixels().iter().filter(|p| p.alpha() > 0).count();
        assert!(visible_pixels > 0);
    }

    #[test]
    fn write_cell_label_xml_formats_and_escapes_correctly() {
        let fmt_label = |m: u32, d: u32, secs: u32| {
            let mut out = String::new();
            let date = NaiveDate::from_ymd_opt(2025, m, d).unwrap();
            write_cell_label_xml(&mut out, &date, secs);
            out
        };

        assert_eq!(fmt_label(1, 1, 0), "No activity on January 1st");
        assert_eq!(fmt_label(1, 2, 42), "&lt;1m on January 2nd");
        assert_eq!(fmt_label(1, 3, 1800), "30m on January 3rd");
        assert_eq!(fmt_label(1, 4, 1830), "30m 30s on January 4th");
        assert_eq!(fmt_label(2, 11, 3600), "1h on February 11th");
        assert_eq!(fmt_label(3, 12, 5430), "1h 30m on March 12th");
        assert_eq!(fmt_label(12, 13, 0), "No activity on December 13th");
        assert_eq!(fmt_label(5, 21, 60), "1m on May 21st");
        assert_eq!(fmt_label(5, 22, 60), "1m on May 22nd");
        assert_eq!(fmt_label(5, 23, 60), "1m on May 23rd");
    }

    #[test]
    fn direct_heatmap_svg_preserves_titles_attributes_and_renders_png() {
        let start = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let end = start + chrono::Duration::days(30);
        let dates = generate_date_range(start, end);
        let mut buckets = DayBuckets::new();
        buckets.insert(dates[1], 42);
        buckets.insert(dates[5], 3660);
        let ranges = [70u32, 30, 10];

        for theme in ["dark", "auto"] {
            let params = SvgParams {
                theme: theme.to_string(),
                labels: true,
                cell_size: 10,
                ..Default::default()
            };
            let svg = create_svg_document(&dates, &buckets, &ranges, &params);
            assert!(svg.contains("<title>No activity on January 1st</title>"));
            assert!(svg.contains("<title>&lt;1m on January 2nd</title>"));
            assert!(svg.contains("<title>1h 1m on January 6th</title>"));
            assert!(svg.contains("width=\"10\" height=\"10\""));
            assert!(svg.contains("rx=\"1\" ry=\"1\""));
            assert!(!svg.contains("rect{"));

            let tree = resvg::usvg::Tree::from_str(&svg, &SVG_OPTIONS).expect("valid SVG");
            let size = tree.size();
            let width = size.width().ceil() as u32;
            let height = size.height().ceil() as u32;
            let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height).unwrap();
            resvg::render(
                &tree,
                resvg::usvg::Transform::default(),
                &mut pixmap.as_mut(),
            );
            assert!(
                pixmap.data().iter().any(|&b| b != 0),
                "PNG must be non-blank"
            );
            assert!(!pixmap.encode_png().unwrap().is_empty());
        }
    }
}
