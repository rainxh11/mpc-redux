//! SubSource v1 subtitle provider. All network operations are explicit and asynchronous.

mod archive;
mod cache;
mod languages;

pub use archive::{Archive, Member};
pub use languages::LANGUAGES;

use reqwest::{header::HeaderValue, redirect::Policy};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, time::Duration};

const BASE: &str = "https://api.subsource.net/api/v1";
const JSON_LIMIT: usize = 4 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("missing or invalid SubSource API key")]
    Key,
    #[error("invalid {0}")]
    Input(&'static str),
    #[error("SubSource returned HTTP {0}")]
    Http(reqwest::StatusCode),
    #[error("SubSource rate limit reached")]
    RateLimited { retry_after: Option<Duration> },
    #[error("SubSource reported failure")]
    Rejected,
    #[error("invalid SubSource response: {0}")]
    Json(#[from] serde_json::Error),
    #[error("request failed: {0}")]
    Network(#[from] reqwest::Error),
    #[error("limit exceeded for {0}")]
    Limit(&'static str),
    #[error("invalid ZIP: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("cannot read ZIP member: {0}")]
    Read(#[from] std::io::Error),
    #[error("unexpected ZIP member size")]
    SizeMismatch,
    #[error("archive has no supported subtitle files within the size limit")]
    NoSubtitles,
    #[error("subtitle selection is out of range")]
    InvalidSelection,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Movie,
    Series,
}

/// Text matches both films and TV seasons unless narrowed with a filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct Search<'a> {
    pub text: &'a str,
    pub year: Option<u16>,
    pub kind: Option<Kind>,
    pub season: Option<u16>,
}

impl<'a> Search<'a> {
    /// Interpret a season marker such as "S02" or "S02E05" in a user-edited title.
    /// SubSource searches seasons. Episode selection happens inside the ZIP.
    pub fn from_title(text: &'a str) -> Self {
        let text = text.trim();
        for (offset, _) in text.match_indices(['s', 'S']) {
            let title = text[..offset].trim_end();
            if title.is_empty() || title.len() == offset {
                continue;
            }
            let token = text[offset + 1..]
                .split_whitespace()
                .next()
                .unwrap_or_default();
            let (season, episode) = token
                .split_once(['e', 'E'])
                .map_or((token, None), |(s, e)| (s, Some(e)));
            if !(2..=3).contains(&season.len())
                || !season.bytes().all(|c| c.is_ascii_digit())
                || episode.is_some_and(|e| e.is_empty() || !e.bytes().all(|c| c.is_ascii_digit()))
            {
                continue;
            }
            return Self {
                text: title,
                kind: Some(Kind::Series),
                season: season.parse().ok(),
                year: None,
            };
        }
        Self {
            text,
            ..Default::default()
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Title {
    pub movie_id: u64,
    pub title: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub release_year: Option<u16>,
    pub season: Option<u16>,
    pub imdb_id: Option<String>,
    pub subtitle_count: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub subtitle_id: u64,
    pub movie_id: u64,
    pub language: String,
    pub release_info: Option<Vec<String>>,
    pub files: Option<u32>,
    pub size: Option<u64>,
    pub downloads: Option<u64>,
    pub hearing_impaired: Option<bool>,
    pub foreign_parts: Option<bool>,
    pub commentary: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Pagination {
    pub page: u32,
    pub pages: u32,
    pub total: u64,
    pub limit: u32,
}

#[derive(Debug, Deserialize)]
pub struct Page {
    #[serde(rename = "data")]
    pub releases: Vec<Release>,
    pub pagination: Pagination,
}

#[derive(Deserialize)]
struct Matches {
    data: Vec<Title>,
}

/// Reusable asynchronous client. The API key is only sent to the fixed API origin.
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    key: HeaderValue,
    base: String,
    cache: cache::Cache,
}

impl Client {
    pub fn new(api_key: &str) -> Result<Self, Error> {
        let root = dirs::cache_dir().ok_or(Error::Input("user cache directory"))?;
        Self::with_cache(api_key, root.join("MPC-REDUX").join("SubSource"))
    }

    /// Use a dedicated cache directory. Different API keys use different cache entries.
    pub fn with_cache(api_key: &str, directory: PathBuf) -> Result<Self, Error> {
        let api_key = api_key.trim();
        if api_key.is_empty() {
            return Err(Error::Key);
        }
        let mut key = HeaderValue::from_str(api_key).map_err(|_| Error::Key)?;
        key.set_sensitive(true);
        let http = reqwest::Client::builder()
            .user_agent(concat!("mpc-subsource/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(30))
            .redirect(Policy::none())
            .build()?;
        Ok(Self {
            http,
            key,
            base: BASE.into(),
            cache: cache::Cache::new(directory, api_key),
        })
    }

    pub async fn search(&self, search: Search<'_>) -> Result<Vec<Title>, Error> {
        let text = search.text.trim();
        if text.is_empty() {
            return Err(Error::Input("title"));
        }
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Query<'a> {
            search_type: &'static str,
            q: &'a str,
            year: Option<u16>,
            #[serde(rename = "type")]
            kind: Option<Kind>,
            season: Option<u16>,
        }
        let request = self.get("movies/search").query(&Query {
            search_type: "text",
            q: text,
            year: search.year,
            kind: search.kind,
            season: search.season,
        });
        let mut titles = self
            .cached(request, cache::SEARCH, json::<Matches>)
            .await?
            .data;
        // Alternate titles can yield the same movie ID more than once.
        let mut seen = std::collections::HashSet::new();
        titles.retain(|title| seen.insert(title.movie_id));
        Ok(titles)
    }

    /// Pass a SubSource language slug or `None` for all languages. Pages start at one.
    pub async fn subtitles(
        &self,
        movie_id: u64,
        language: Option<&str>,
        page: u32,
    ) -> Result<Page, Error> {
        if movie_id == 0 || page == 0 {
            return Err(Error::Input("movie ID or page"));
        }
        let language = language.map(|l| l.trim().to_ascii_lowercase());
        if language.as_ref().is_some_and(|l| l.is_empty()) {
            return Err(Error::Input("language"));
        }
        let mut request = self
            .get("subtitles")
            .query(&[
                ("movieId", movie_id),
                ("page", u64::from(page)),
                ("limit", 50),
            ])
            .query(&[("sort", "popular")]);
        if let Some(slug) = language {
            request = request.query(&[("language", slug)]);
        }
        self.cached(request, cache::LIST, json).await
    }

    pub async fn download(&self, subtitle_id: u64) -> Result<Archive, Error> {
        if subtitle_id == 0 {
            return Err(Error::Input("subtitle ID"));
        }
        let request = self.get(&format!("subtitles/{subtitle_id}/download"));
        self.cached(request, cache::DOWNLOAD, Archive::open).await
    }

    fn get(&self, path: &str) -> reqwest::RequestBuilder {
        self.http
            .get(format!("{}/{path}", self.base))
            .header("X-API-Key", self.key.clone())
    }
}

fn json<T: serde::de::DeserializeOwned>(bytes: Vec<u8>) -> Result<T, Error> {
    #[derive(Deserialize)]
    struct Status {
        success: bool,
    }
    if !serde_json::from_slice::<Status>(&bytes)?.success {
        return Err(Error::Rejected);
    }
    Ok(serde_json::from_slice(&bytes)?)
}

async fn fetch(
    http: &reqwest::Client,
    request: reqwest::Request,
    limit: usize,
) -> Result<Vec<u8>, Error> {
    let mut response = http
        .execute(request)
        .await
        .map_err(reqwest::Error::without_url)?;
    match response.status().as_u16() {
        200 => (),
        401 | 403 => return Err(Error::Key),
        429 => {
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok()?.parse().ok())
                .map(Duration::from_secs);
            return Err(Error::RateLimited { retry_after });
        }
        _ => return Err(Error::Http(response.status())),
    }
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(Error::Limit("response bytes"));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(reqwest::Error::without_url)?
    {
        if chunk.len() > limit - bytes.len() {
            return Err(Error::Limit("response bytes"));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests;
