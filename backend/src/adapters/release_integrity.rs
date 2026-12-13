//! Resolve artifacts from GitHub's official Releases API and verify server-published SHA-256.
//! Never execute an unverified release; digest-less historical assets fail closed.

use serde::Deserialize;
#[cfg(test)]
use sha2::{Digest, Sha256};

#[derive(Clone, Debug)]
pub(crate) struct VerifiedReleaseAsset {
    pub url: String,
    pub sha256: [u8; 32],
}

#[derive(Clone, Copy)]
pub(crate) enum ReleaseSelector {
    Latest,
    Tag(&'static str),
}

#[derive(Deserialize)]
struct Release {
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
    size: u64,
}

pub(crate) const MAX_RELEASE_DOWNLOAD: u64 = 512 * 1024 * 1024;

pub(crate) fn parse_sha256_digest(value: &str) -> Result<[u8; 32], String> {
    let hex = value
        .strip_prefix("sha256:")
        .ok_or("GitHub release asset has no SHA-256 digest")?;
    if hex.len() != 64 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("GitHub release SHA-256 digest is malformed".into());
    }
    let mut expected = [0_u8; 32];
    for (i, b) in expected.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)
            .map_err(|_| "invalid SHA-256 hex digest")?;
    }
    Ok(expected)
}

#[cfg(test)]
pub(crate) fn sha256_matches(data: &[u8], expected: &[u8; 32]) -> bool {
    Sha256::digest(data).as_slice() == expected
}

pub(crate) fn validate_github_asset_metadata(
    owner: &str,
    repo: &str,
    name: &str,
    download_url: &str,
    digest: Option<&str>,
    size: u64,
) -> Result<VerifiedReleaseAsset, String> {
    if size == 0 || size > MAX_RELEASE_DOWNLOAD {
        return Err(format!("GitHub release asset {name} has invalid size"));
    }
    let url = reqwest::Url::parse(download_url).map_err(|_| "invalid GitHub asset URL")?;
    let expected_prefix = format!("/{owner}/{repo}/releases/download/");
    let rest = url
        .path()
        .strip_prefix(&expected_prefix)
        .ok_or("GitHub asset URL outside trusted release path")?;
    let Some((tag, filename)) = rest.split_once('/') else {
        return Err("invalid GitHub release asset path".into());
    };
    if url.scheme() != "https"
        || url.host_str() != Some("github.com")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || tag.is_empty()
        || filename != name
    {
        return Err("untrusted GitHub release asset URL".into());
    }
    let expected = parse_sha256_digest(digest.unwrap_or(""))?;
    Ok(VerifiedReleaseAsset {
        url: download_url.to_owned(),
        sha256: expected,
    })
}

pub(crate) async fn resolve_github_asset(
    client: &reqwest::Client,
    owner: &str,
    repo: &str,
    release: ReleaseSelector,
    name: &str,
) -> Result<VerifiedReleaseAsset, String> {
    let api = match release {
        ReleaseSelector::Latest => {
            format!("https://api.github.com/repos/{owner}/{repo}/releases/latest")
        }
        ReleaseSelector::Tag(tag) => {
            format!("https://api.github.com/repos/{owner}/{repo}/releases/tags/{tag}")
        }
    };
    let response = client
        .get(&api)
        .header("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("GitHub release metadata fetch failed: {e}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "GitHub release metadata HTTP {}",
            response.status()
        ));
    }
    let release: Release = response
        .json()
        .await
        .map_err(|e| format!("invalid GitHub release metadata: {e}"))?;
    let asset = release
        .assets
        .into_iter()
        .find(|asset| asset.name == name)
        .ok_or_else(|| format!("missing {name} in official {owner}/{repo} release"))?;
    validate_github_asset_metadata(
        owner,
        repo,
        name,
        &asset.browser_download_url,
        asset.digest.as_deref(),
        asset.size,
    )
}
