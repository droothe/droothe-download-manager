use std::collections::HashMap;

use reqwest::{
    header::{self, HeaderValue},
    Client,
};
use serde::Serialize;
use serde_json::Value;
use tafas::model::{Container, Media, StreamKind};
use url::Url;

const PUBLIC_PAGE_LIMIT: usize = 4 * 1024 * 1024;
const OEMBED_RESPONSE_LIMIT: usize = 1024 * 1024;
const EXTRACTOR_USER_AGENT: &str = "Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestedMediaKind {
    Video,
    Audio,
}

impl RequestedMediaKind {
    pub fn parse(value: Option<&str>) -> Result<Self, String> {
        match value.unwrap_or("video") {
            "video" => Ok(Self::Video),
            "audio" => Ok(Self::Audio),
            _ => Err("Choose either video or audio format.".to_owned()),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedMedia {
    pub url: String,
    pub name: String,
    pub mime_type: String,
    pub request_headers: HashMap<String, String>,
}

pub async fn resolve_public_media(
    client: &Client,
    raw_url: &str,
    kind: RequestedMediaKind,
) -> Result<ResolvedMedia, String> {
    let url = Url::parse(raw_url).map_err(|error| format!("Invalid media URL: {error}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only HTTP and HTTPS media URLs are supported.".to_owned());
    }

    if tafas::site(raw_url).is_some() {
        let url = raw_url.to_owned();
        if let Ok(media) = tokio::task::spawn_blocking(move || tafas::inspect(&url)).await {
            if let Ok(media) = media {
                if let Ok(resolved) = select_format(&media, kind) {
                    return Ok(resolved);
                }
            }
        }
    }

    resolve_public_page_media(client, raw_url, kind).await
}

pub async fn resolve_public_page_media(
    client: &Client,
    raw_url: &str,
    kind: RequestedMediaKind,
) -> Result<ResolvedMedia, String> {
    let url = Url::parse(raw_url).map_err(|error| format!("Invalid page URL: {error}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only HTTP and HTTPS pages are supported.".to_owned());
    }

    let response = client
        .get(url)
        .header(header::USER_AGENT, EXTRACTOR_USER_AGENT)
        .send()
        .await
        .map_err(|error| format!("Could not read the public page: {error}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "The public page request failed (HTTP {}).",
            response.status()
        ));
    }
    let page_url = response.url().clone();
    if !matches!(page_url.scheme(), "http" | "https") {
        return Err("The page redirected to an unsupported URL.".to_owned());
    }
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !content_type.contains("text/html") && !content_type.contains("application/xhtml+xml") {
        return Err("The shared URL is not a public HTML page.".to_owned());
    }
    let body = read_limited_body(response, PUBLIC_PAGE_LIMIT, "public page").await?;
    let html = String::from_utf8_lossy(&body);

    if let Some(candidate) = find_open_graph_candidate(&html, kind) {
        if let Ok(media) = candidate_to_media(candidate, &page_url, kind) {
            return Ok(media);
        }
    }
    if let Some(candidate) = find_json_ld_candidate(&html, kind) {
        if let Ok(media) = candidate_to_media(candidate, &page_url, kind) {
            return Ok(media);
        }
    }

    if let Some(href) = find_oembed_href(&html) {
        let endpoint = page_url
            .join(&href)
            .map_err(|error| format!("Invalid oEmbed URL: {error}"))?;
        if !matches!(endpoint.scheme(), "http" | "https") {
            return Err("The page advertised an unsupported oEmbed URL.".to_owned());
        }
        let response = client
            .get(endpoint)
            .header(header::USER_AGENT, EXTRACTOR_USER_AGENT)
            .header(header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|error| format!("Could not read the public oEmbed response: {error}"))?;
        if !response.status().is_success() {
            return Err(format!(
                "The public oEmbed request failed (HTTP {}).",
                response.status()
            ));
        }
        let body = read_limited_body(response, OEMBED_RESPONSE_LIMIT, "oEmbed response").await?;
        let value: Value = serde_json::from_slice(&body)
            .map_err(|error| format!("The public oEmbed response was invalid JSON: {error}"))?;
        if let Some(candidate) = find_oembed_candidate(&value, kind) {
            return candidate_to_media(candidate, &page_url, kind);
        }
    }

    Err(
        "The public page did not expose a direct playable media URL in OpenGraph, JSON-LD, or oEmbed metadata."
            .to_owned(),
    )
}

pub fn is_supported_platform_url(url: &Url) -> bool {
    is_instagram_host(url.host_str().unwrap_or_default()) || tafas::site(url.as_str()).is_some()
}

fn select_format(media: &Media, kind: RequestedMediaKind) -> Result<ResolvedMedia, String> {
    let format = media
        .formats
        .iter()
        .filter(|format| format.url.is_some())
        .filter(|format| match kind {
            RequestedMediaKind::Video => {
                format.container == Container::Mp4 && format.kind == StreamKind::Muxed
            }
            RequestedMediaKind::Audio => {
                format.kind == StreamKind::Audio
                    && matches!(format.container, Container::Mp4 | Container::Mp3)
            }
        })
        .max_by_key(|format| match kind {
            RequestedMediaKind::Video => (format.height, format.bitrate),
            RequestedMediaKind::Audio => (0, format.bitrate),
        })
        .ok_or_else(|| match kind {
            RequestedMediaKind::Video => {
                "The platform did not provide a directly playable MP4 stream; separate or protected streams are not combined."
                    .to_owned()
            }
            RequestedMediaKind::Audio => {
                "The platform did not provide a direct M4A or MP3 audio stream.".to_owned()
            }
        })?;

    let stream_url = format
        .url
        .as_deref()
        .ok_or_else(|| "The platform did not provide a direct stream URL.".to_owned())?;
    let parsed = Url::parse(stream_url).map_err(|error| format!("Invalid stream URL: {error}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("The platform returned an unsupported stream URL.".to_owned());
    }

    let (extension, mime_type) = match (kind, format.container) {
        (RequestedMediaKind::Video, Container::Mp4) => ("mp4", "video/mp4"),
        (RequestedMediaKind::Audio, Container::Mp4) => ("m4a", "audio/mp4"),
        (RequestedMediaKind::Audio, Container::Mp3) => ("mp3", "audio/mpeg"),
        _ => return Err("The selected stream format is not supported.".to_owned()),
    };
    let title = safe_title(&media.title);
    let name = format!("{title}.{extension}");
    let request_headers = allowed_media_headers(&format.headers);

    Ok(ResolvedMedia {
        url: stream_url.to_owned(),
        name,
        mime_type: mime_type.to_owned(),
        request_headers,
    })
}

fn allowed_media_headers(headers: &[(String, String)]) -> HashMap<String, String> {
    headers
        .iter()
        .filter_map(|(name, value)| {
            let name = name.to_ascii_lowercase();
            if !matches!(name.as_str(), "referer" | "user-agent") {
                return None;
            }
            HeaderValue::from_str(value)
                .ok()
                .map(|value| (name, value.to_str().unwrap_or_default().to_owned()))
        })
        .collect()
}

#[derive(Debug)]
struct MediaCandidate {
    url: String,
    title: Option<String>,
    mime_type: Option<String>,
}

async fn read_limited_body(
    response: reqwest::Response,
    limit: usize,
    description: &str,
) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = futures_util::StreamExt::next(&mut stream).await {
        let chunk = chunk.map_err(|error| format!("Could not read {description}: {error}"))?;
        if body.len().saturating_add(chunk.len()) > limit {
            return Err(format!(
                "The {description} is larger than the resolver limit."
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn is_instagram_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    host == "instagram.com" || host.ends_with(".instagram.com")
}

fn find_open_graph_candidate(html: &str, kind: RequestedMediaKind) -> Option<MediaCandidate> {
    let (keys, type_key) = match kind {
        RequestedMediaKind::Video => (
            ["og:video:secure_url", "og:video:url", "og:video"],
            "og:video:type",
        ),
        RequestedMediaKind::Audio => (
            ["og:audio:secure_url", "og:audio:url", "og:audio"],
            "og:audio:type",
        ),
    };
    let url = keys.iter().find_map(|key| find_meta_content(html, key))?;
    Some(MediaCandidate {
        url: html_unescape(&url),
        title: find_meta_content(html, "og:title").map(|value| html_unescape(&value)),
        mime_type: find_meta_content(html, type_key).map(|value| html_unescape(&value)),
    })
}

fn find_json_ld_candidate(html: &str, kind: RequestedMediaKind) -> Option<MediaCandidate> {
    let lower = html.to_ascii_lowercase();
    let mut offset = 0;
    while let Some(relative_start) = lower[offset..].find("<script") {
        let start = offset + relative_start;
        let opening_end = start + lower[start..].find('>')?;
        let opening_tag = &html[start..=opening_end];
        let attributes = parse_tag_attributes(opening_tag);
        let is_json_ld = attributes
            .get("type")
            .is_some_and(|value| value.eq_ignore_ascii_case("application/ld+json"));
        let closing_start = opening_end + 1 + lower[opening_end + 1..].find("</script")?;
        if is_json_ld {
            let script = serde_json::from_str::<Value>(&html[opening_end + 1..closing_start]).ok();
            if let Some(candidate) = script.and_then(|value| json_ld_candidate(&value, kind)) {
                return Some(candidate);
            }
        }
        offset = closing_start + "</script".len();
    }
    None
}

fn json_ld_candidate(value: &Value, kind: RequestedMediaKind) -> Option<MediaCandidate> {
    if let Some(object) = value.as_object() {
        let wanted_type = match kind {
            RequestedMediaKind::Video => "videoobject",
            RequestedMediaKind::Audio => "audioobject",
        };
        let has_type = match object.get("@type") {
            Some(Value::String(value)) => json_ld_type_matches(value, wanted_type),
            Some(Value::Array(values)) => values
                .iter()
                .filter_map(Value::as_str)
                .any(|value| json_ld_type_matches(value, wanted_type)),
            _ => false,
        };
        if has_type {
            if let Some(url) = object.get("contentUrl").and_then(Value::as_str) {
                return Some(MediaCandidate {
                    url: url.to_owned(),
                    title: object
                        .get("name")
                        .or_else(|| object.get("headline"))
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    mime_type: object
                        .get("encodingFormat")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                });
            }
        }
        for child in object.values() {
            if let Some(candidate) = json_ld_candidate(child, kind) {
                return Some(candidate);
            }
        }
    } else if let Some(values) = value.as_array() {
        for child in values {
            if let Some(candidate) = json_ld_candidate(child, kind) {
                return Some(candidate);
            }
        }
    }
    None
}

fn json_ld_type_matches(value: &str, wanted: &str) -> bool {
    value
        .rsplit(|character| character == '/' || character == '#')
        .next()
        .is_some_and(|value| value.eq_ignore_ascii_case(wanted))
}

fn find_oembed_href(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut offset = 0;
    while let Some(relative_start) = lower[offset..].find("<link") {
        let start = offset + relative_start;
        let end = start + lower[start..].find('>')?;
        let attributes = parse_tag_attributes(&html[start..=end]);
        let is_alternate = attributes.get("rel").is_some_and(|value| {
            value
                .split_ascii_whitespace()
                .any(|part| part.eq_ignore_ascii_case("alternate"))
        });
        let is_json_oembed = attributes
            .get("type")
            .is_some_and(|value| value.eq_ignore_ascii_case("application/json+oembed"));
        if is_alternate && is_json_oembed {
            return attributes
                .get("href")
                .cloned()
                .map(|value| html_unescape(&value));
        }
        offset = end + 1;
    }
    None
}

fn find_oembed_candidate(value: &Value, kind: RequestedMediaKind) -> Option<MediaCandidate> {
    let object = value.as_object()?;
    let url = object.get("url")?.as_str()?;
    let embed_type = object
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mime_type = object
        .get("mime_type")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let url_extension = Url::parse(url)
        .ok()
        .and_then(|url| url.path().rsplit('.').next().map(str::to_ascii_lowercase))
        .unwrap_or_default();
    let media_type_is_compatible = match kind {
        RequestedMediaKind::Video => mime_type
            .as_deref()
            .is_some_and(|value| value.eq_ignore_ascii_case("video/mp4")),
        RequestedMediaKind::Audio => mime_type.as_deref().is_some_and(|value| {
            matches!(
                value.to_ascii_lowercase().as_str(),
                "audio/mpeg" | "audio/mp3" | "audio/mp4"
            )
        }),
    };
    let extension_is_compatible = match kind {
        RequestedMediaKind::Video => url_extension == "mp4",
        RequestedMediaKind::Audio => matches!(url_extension.as_str(), "mp3" | "m4a"),
    };
    if !media_type_is_compatible && !extension_is_compatible {
        return None;
    }
    Some(MediaCandidate {
        url: url.to_owned(),
        title: object
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_owned),
        mime_type,
    })
}

fn candidate_to_media(
    candidate: MediaCandidate,
    page_url: &Url,
    kind: RequestedMediaKind,
) -> Result<ResolvedMedia, String> {
    let url = page_url
        .join(&candidate.url)
        .map_err(|error| format!("The page returned an invalid media URL: {error}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("The page returned a media URL with an unsupported scheme.".to_owned());
    }
    let extension = match kind {
        RequestedMediaKind::Video => "mp4",
        RequestedMediaKind::Audio => {
            if candidate.mime_type.as_deref().is_some_and(|value| {
                matches!(
                    value.to_ascii_lowercase().as_str(),
                    "audio/mpeg" | "audio/mp3"
                )
            }) || url.path().to_ascii_lowercase().ends_with(".mp3")
            {
                "mp3"
            } else {
                "m4a"
            }
        }
    };
    let mime_type = match extension {
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        _ => "video/mp4",
    };
    let title = candidate
        .title
        .as_deref()
        .map(safe_title)
        .unwrap_or_else(|| "download".to_owned());

    Ok(ResolvedMedia {
        url: url.to_string(),
        name: format!("{title}.{extension}"),
        mime_type: mime_type.to_owned(),
        request_headers: HashMap::from([
            ("referer".to_owned(), page_url.to_string()),
            ("user-agent".to_owned(), EXTRACTOR_USER_AGENT.to_owned()),
        ]),
    })
}

fn find_meta_content(html: &str, wanted: &str) -> Option<String> {
    let mut rest = html;
    while let Some(start) = rest.to_ascii_lowercase().find("<meta") {
        rest = &rest[start..];
        let end = rest.find('>')?;
        let tag = &rest[..end];
        let attributes = parse_tag_attributes(tag);
        let matches = attributes
            .get("property")
            .or_else(|| attributes.get("name"))
            .is_some_and(|value| value.eq_ignore_ascii_case(wanted));
        if matches {
            return attributes.get("content").cloned();
        }
        rest = &rest[end + 1..];
    }
    None
}

fn parse_tag_attributes(tag: &str) -> HashMap<String, String> {
    let mut attributes = HashMap::new();
    let bytes = tag.as_bytes();
    let mut index = 1;
    while index < bytes.len()
        && !bytes[index].is_ascii_whitespace()
        && bytes[index] != b'>'
        && bytes[index] != b'/'
    {
        index += 1;
    }

    while index < bytes.len() {
        while index < bytes.len() && (bytes[index].is_ascii_whitespace() || bytes[index] == b'/') {
            index += 1;
        }
        let name_start = index;
        while index < bytes.len()
            && !bytes[index].is_ascii_whitespace()
            && bytes[index] != b'='
            && bytes[index] != b'>'
        {
            index += 1;
        }
        if name_start == index {
            index += 1;
            continue;
        }
        let name = tag[name_start..index].to_ascii_lowercase();
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() || bytes[index] != b'=' {
            continue;
        }
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        let quote = bytes[index];
        let value = if quote == b'"' || quote == b'\'' {
            index += 1;
            let value_start = index;
            while index < bytes.len() && bytes[index] != quote {
                index += 1;
            }
            let value = tag[value_start..index].to_owned();
            index = (index + 1).min(bytes.len());
            value
        } else {
            let value_start = index;
            while index < bytes.len() && !bytes[index].is_ascii_whitespace() && bytes[index] != b'>'
            {
                index += 1;
            }
            tag[value_start..index].to_owned()
        };
        attributes.insert(name, value);
    }
    attributes
}

fn html_unescape(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

fn safe_title(title: &str) -> String {
    let title = title.trim();
    let title = title
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
                )
            {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        "download".to_owned()
    } else {
        title.chars().take(120).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        candidate_to_media, find_json_ld_candidate, find_meta_content, find_oembed_candidate,
        find_oembed_href, find_open_graph_candidate, html_unescape, safe_title, RequestedMediaKind,
    };
    use serde_json::json;
    use url::Url;

    #[test]
    fn reads_open_graph_video_metadata_and_resolves_relative_urls() {
        let html = r#"<meta content="/media/video.mp4?a=1&amp;b=2" property="og:video:secure_url"><meta property='og:title' content='A video'>"#;
        assert_eq!(
            find_meta_content(html, "og:video:secure_url").as_deref(),
            Some("/media/video.mp4?a=1&amp;b=2")
        );
        assert_eq!(
            find_meta_content(html, "og:title").as_deref(),
            Some("A video")
        );
        assert_eq!(
            html_unescape(
                find_meta_content(html, "og:video:secure_url")
                    .as_deref()
                    .unwrap()
            ),
            "/media/video.mp4?a=1&b=2"
        );
        let media = candidate_to_media(
            find_open_graph_candidate(html, RequestedMediaKind::Video).unwrap(),
            &Url::parse("https://example.com/watch/").unwrap(),
            RequestedMediaKind::Video,
        )
        .unwrap();
        assert_eq!(media.url, "https://example.com/media/video.mp4?a=1&b=2");
        assert_eq!(media.name, "A video.mp4");
        assert_eq!(media.mime_type, "video/mp4");
    }

    #[test]
    fn reads_open_graph_audio_metadata() {
        let html = r#"<meta property="og:audio" content="https://cdn.example/track.m4a"><meta property="og:audio:type" content="audio/mp4"><meta property="og:title" content="Track">"#;
        let media = candidate_to_media(
            find_open_graph_candidate(html, RequestedMediaKind::Audio).unwrap(),
            &Url::parse("https://example.com/page").unwrap(),
            RequestedMediaKind::Audio,
        )
        .unwrap();
        assert_eq!(media.url, "https://cdn.example/track.m4a");
        assert_eq!(media.name, "Track.m4a");
        assert_eq!(media.mime_type, "audio/mp4");
    }

    #[test]
    fn reads_json_ld_video_object_from_graphs_and_absolute_schema_types() {
        let html = r#"<script type="application/ld+json">{"@graph":[{"@type":"https://schema.org/VideoObject","name":"Clip","contentUrl":"https://cdn.example/clip.mp4","encodingFormat":"video/mp4"}]}</script>"#;
        let candidate = find_json_ld_candidate(html, RequestedMediaKind::Video).unwrap();
        let media = candidate_to_media(
            candidate,
            &Url::parse("https://example.com/page").unwrap(),
            RequestedMediaKind::Video,
        )
        .unwrap();
        assert_eq!(media.url, "https://cdn.example/clip.mp4");
        assert_eq!(media.name, "Clip.mp4");
    }

    #[test]
    fn discovers_and_reads_only_direct_media_from_oembed_json() {
        let html = r#"<link href="/oembed?url=x&amp;format=json" type="application/json+oembed" rel="alternate">"#;
        assert_eq!(
            find_oembed_href(html).as_deref(),
            Some("/oembed?url=x&format=json")
        );
        let candidate = find_oembed_candidate(
            &json!({
                "type": "video",
                "url": "https://cdn.example/clip.mp4",
                "title": "Embedded clip"
            }),
            RequestedMediaKind::Video,
        )
        .unwrap();
        let media = candidate_to_media(
            candidate,
            &Url::parse("https://example.com/page").unwrap(),
            RequestedMediaKind::Video,
        )
        .unwrap();
        assert_eq!(media.name, "Embedded clip.mp4");
        assert_eq!(media.url, "https://cdn.example/clip.mp4");
        assert!(find_oembed_candidate(
            &json!({"type": "video", "html": "<iframe src='player'></iframe>"}),
            RequestedMediaKind::Video
        )
        .is_none());
    }

    #[test]
    fn sanitizes_platform_titles_for_output_filenames() {
        assert_eq!(safe_title("  clip:/ *?  "), "clip");
        assert_eq!(safe_title("  "), "download");
    }
}
