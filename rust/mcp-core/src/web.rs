//! Web fetching and URL checking utilities. Mirrors `servers/core/web.py`.

use std::time::Duration;

use regex::Regex;
use serde_json::json;

const USER_AGENT: &str = "mcp-aseps-core/0.1.0";

fn client(timeout: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| e.to_string())
}

pub async fn fetch_url(
    url: &str,
    extract_text: bool,
    timeout: u64,
    max_chars: usize,
) -> Result<serde_json::Value, String> {
    let response = client(timeout)?
        .get(url)
        .send()
        .await
        .map_err(|e| e.to_string())?;

    let status = response.status();
    if !status.is_success() {
        return Err(format!("HTTP error {status} for URL: {url}"));
    }

    let final_url = response.url().to_string();
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    let mut text = response.text().await.map_err(|e| e.to_string())?;
    if extract_text && content_type.contains("text/html") {
        text = strip_html_tags(&text);
    }
    if text.chars().count() > max_chars {
        text = format!(
            "{}\n... [truncated]",
            text.chars().take(max_chars).collect::<String>()
        );
    }

    Ok(json!({
        "url": final_url,
        "status_code": status.as_u16(),
        "content_type": content_type,
        "length": text.chars().count(),
        "content": text,
    }))
}

pub async fn check_url_status(url: &str, timeout: u64) -> Result<serde_json::Value, String> {
    let response = client(timeout)?
        .head(url)
        .send()
        .await
        .map_err(|e| e.to_string())?;

    let status = response.status().as_u16();
    Ok(json!({
        "url": response.url().to_string(),
        "status_code": status,
        "reachable": status < 400,
    }))
}

fn strip_html_tags(text: &str) -> String {
    let script = Regex::new(r"(?is)<script[^>]*>.*?</script>").unwrap();
    let style = Regex::new(r"(?is)<style[^>]*>.*?</style>").unwrap();
    let tags = Regex::new(r"<[^>]+>").unwrap();
    let whitespace = Regex::new(r"\s+").unwrap();

    let out = script.replace_all(text, "");
    let out = style.replace_all(&out, "");
    let out = tags.replace_all(&out, " ");
    whitespace.replace_all(&out, " ").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::strip_html_tags;

    #[test]
    fn strips_script_style_and_tags() {
        let html = "<html><head><style>.x{}</style></head><body><script>alert(1)</script>Hello <b>World</b></body></html>";
        let text = strip_html_tags(html);
        assert!(text.contains("Hello"));
        assert!(text.contains("World"));
        assert!(!text.contains("<b>"));
        assert!(!text.contains("alert"));
    }
}
