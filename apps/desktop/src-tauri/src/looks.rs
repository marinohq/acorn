//! Downloading shared looks. Apart from looking for an update, the only feature that contacts a web
//! server, and only when the user asks for it. The webview itself has no network access, and it
//! validates what comes back (see `lib/look.ts`).

use std::time::Duration;

const MAX_BYTES: usize = 1024 * 1024;

#[tauri::command]
pub(crate) async fn looks_fetch(
    state: tauri::State<'_, crate::AppState>,
    url: String,
) -> Result<String, String> {
    crate::remote::must_be_open(&state)?;
    fetch(&url).await
}

async fn fetch(url: &str) -> Result<String, String> {
    let url = reqwest::Url::parse(url.trim()).map_err(|_| "that isn't a web address".to_owned())?;
    if url.scheme() != "https" {
        return Err("the address has to start with https://".to_owned());
    }
    // No identifying details: a plain client name, no cookies, no referrer.
    let client = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::limited(3))
        .referer(false)
        .user_agent("acorn")
        .build()
        .map_err(|_| "could not set up a secure connection".to_owned())?;
    let mut res = client
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| match e.status() {
            Some(status) => format!("the site answered {status}"),
            None => "could not reach that address".to_owned(),
        })?;
    let mut body = Vec::new();
    while let Some(chunk) = res
        .chunk()
        .await
        .map_err(|_| "the download was interrupted".to_owned())?
    {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_BYTES {
            return Err("that file is too large".to_owned());
        }
    }
    String::from_utf8(body).map_err(|_| "that file isn't text".to_owned())
}

#[cfg(test)]
mod tests {
    use super::fetch;

    #[tokio::test]
    async fn only_https_addresses_are_accepted() {
        for bad in [
            "",
            "looks.json",
            "http://example.com/x",
            "file:///etc/passwd",
        ] {
            assert!(fetch(bad).await.is_err(), "{bad:?}");
        }
    }
}
