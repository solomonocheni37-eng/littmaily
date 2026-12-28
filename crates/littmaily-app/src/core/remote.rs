//! SSRF-safe remote image fetch + decode. Opt-in only.
//! Every failure returns a human-readable reason so the UI can show it.
use std::net::IpAddr;
use std::time::Duration;

fn safe_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            !(v.is_loopback()
                || v.is_private()
                || v.is_link_local()
                || v.is_broadcast()
                || v.is_unspecified()
                || v.octets()[0] == 0
                || (v.octets()[0] == 100 && (v.octets()[1] & 0xc0) == 64)
                || (v.octets()[0] == 192 && v.octets()[1] == 0)
                || (v.octets()[0] == 198 && v.octets()[1] == 51)
                || (v.octets()[0] == 203 && v.octets()[1] == 0))
        }
        IpAddr::V6(v) => {
            if v.is_loopback() || v.is_unspecified() {
                return false;
            }
            let s = v.segments();
            if (s[0] & 0xffc0) == 0xfe80 || (s[0] & 0xfe00) == 0xfc00 {
                return false;
            }
            if s[0..6] == [0, 0, 0, 0, 0, 0xffff] {
                let v4 = std::net::Ipv4Addr::new(
                    (s[6] >> 8) as u8,
                    s[6] as u8,
                    (s[7] >> 8) as u8,
                    s[7] as u8,
                );
                return safe_ip(IpAddr::V4(v4));
            }
            true
        }
    }
}

pub async fn validate(url: &reqwest::Url) -> Result<(), String> {
    let host = url.host_str().ok_or("no host")?;
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| format!("DNS: {e}"))?;
    let mut any = false;
    for a in addrs {
        any = true;
        if !safe_ip(a.ip()) {
            return Err(format!("SSRF blocked {}", a.ip()));
        }
    }
    if !any {
        return Err("DNS returned no addresses".into());
    }
    Ok(())
}

pub async fn fetch_image(url: &str) -> Result<(u32, u32, Vec<u8>), String> {
    let normalized = url.trim().replace(' ', "%20");
    let mut current = reqwest::Url::parse(&normalized).map_err(|e| format!("bad URL: {e}"))?;
    if current.scheme() != "http" && current.scheme() != "https" {
        return Err(format!("scheme {}", current.scheme()));
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .user_agent("Mozilla/5.0 (X11; Linux x86_64) Littmaily/0.2")
        .build()
        .map_err(|e| format!("client: {e}"))?;

    let mut resp = None;
    for _ in 0..6 {
        validate(&current).await?;
        let r = client
            .get(current.clone())
            .header("Accept", "image/avif,image/webp,image/*,*/*;q=0.8")
            .send()
            .await
            .map_err(|e| format!("network: {e}"))?;
        if r.status().is_redirection() {
            let loc = r
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or("redirect without Location")?;
            current = current
                .join(loc)
                .map_err(|e| format!("bad redirect: {e}"))?;
            continue;
        }
        resp = Some(r);
        break;
    }
    let mut resp = resp.ok_or("too many redirects")?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let ctype = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("?")
        .to_string();

    let mut bytes = Vec::new();
    loop {
        match resp.chunk().await {
            Ok(Some(c)) => {
                bytes.extend_from_slice(&c);
                if bytes.len() > 8 * 1024 * 1024 {
                    return Err("image exceeds 8 MB".into());
                }
            }
            Ok(None) => break,
            Err(e) => {
                if bytes.is_empty() {
                    return Err(format!("read: {e}"));
                }
                break; // tolerate premature CDN close if we already have bytes
            }
        }
    }
    if bytes.is_empty() {
        return Err("empty body".into());
    }

    let img = image::load_from_memory(&bytes)
        .map_err(|e| format!("decode [{}] {} bytes: {e}", ctype, bytes.len()))?;
    // Only ever DOWNscale. resize() also upscales, which turned 32px icons
    // into 1600px textures and blew out table column widths.
    let img = if img.width() > 1600 || img.height() > 1600 {
        img.resize(1600, 1600, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Ok((w, h, rgba.into_raw()))
}

/// Content-negotiated image fetch. Email CDNs serve AVIF/HEIC when the client
/// advertises it; the `image` crate cannot decode those without a C toolchain,
/// so we ask only for formats we support and let the CDN fall back.
pub async fn fetch_image_negotiated(url: &str) -> Result<(u32, u32, Vec<u8>), String> {
    let normalized = url.trim().replace(' ', "%20");
    let start = reqwest::Url::parse(&normalized).map_err(|e| format!("bad URL: {e}"))?;
    if start.scheme() != "http" && start.scheme() != "https" {
        return Err(format!("scheme {}", start.scheme()));
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(20))
        .user_agent("Mozilla/5.0 (X11; Linux x86_64) Littmaily/0.2")
        .build()
        .map_err(|e| format!("client: {e}"))?;

    let accepts = [
        "image/webp,image/png,image/jpeg,image/gif,*/*;q=0.8",
        "image/jpeg,image/png,image/gif,*/*;q=0.5",
        "*/*",
    ];
    let mut last_err = String::from("no attempt made");

    for accept in accepts {
        let mut cur = start.clone();
        let mut resp = None;
        let mut failed = None;
        for _ in 0..6 {
            if let Err(e) = validate(&cur).await {
                failed = Some(e);
                break;
            }
            let r = match client
                .get(cur.clone())
                .header("Accept", accept)
                .send()
                .await
            {
                Ok(r) => r,
                Err(e) => {
                    failed = Some(format!("network: {e}"));
                    break;
                }
            };
            if r.status().is_redirection() {
                let loc = match r
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                {
                    Some(l) => l.to_string(),
                    None => {
                        failed = Some("redirect without Location".into());
                        break;
                    }
                };
                match cur.join(&loc) {
                    Ok(u) => cur = u,
                    Err(e) => {
                        failed = Some(format!("bad redirect: {e}"));
                        break;
                    }
                }
                continue;
            }
            resp = Some(r);
            break;
        }
        if let Some(e) = failed {
            last_err = e;
            continue;
        }
        let mut resp = match resp {
            Some(r) => r,
            None => {
                last_err = "too many redirects".into();
                continue;
            }
        };
        if !resp.status().is_success() {
            last_err = format!("HTTP {}", resp.status());
            continue;
        }
        let ctype = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("?")
            .to_string();

        let mut bytes = Vec::new();
        loop {
            match resp.chunk().await {
                Ok(Some(c)) => {
                    bytes.extend_from_slice(&c);
                    if bytes.len() > 8 * 1024 * 1024 {
                        break;
                    }
                }
                Ok(None) => break,
                Err(_) => break,
            }
        }
        if bytes.is_empty() {
            last_err = "empty body".into();
            continue;
        }

        if looks_svg(&bytes) || ctype.contains("svg") {
            #[cfg(feature = "svg")]
            if let Some(v) = decode_svg(&bytes) {
                return Ok(v);
            }
        }
        match image::load_from_memory(&bytes) {
            Ok(img) => {
                let img = if img.width() > 1600 || img.height() > 1600 {
                    img.resize(1600, 1600, image::imageops::FilterType::Triangle)
                } else {
                    img
                };
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                return Ok((w, h, rgba.into_raw()));
            }
            Err(e) => {
                last_err = format!("decode [{}] {} bytes: {e}", ctype, bytes.len());
                continue;
            }
        }
    }
    Err(last_err)
}

fn looks_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(512)];
    let t = String::from_utf8_lossy(head);
    let t = t.trim_start();
    t.starts_with("<svg") || t.starts_with("<?xml") && t.contains("<svg")
}

#[cfg(feature = "svg")]
fn decode_svg(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default()).ok()?;
    let size = tree.size().to_int_size();
    let w = size.width().min(1600).max(1);
    let h = size.height().min(1600).max(1);
    let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    // tiny-skia is premultiplied; egui wants straight alpha.
    let mut out = Vec::with_capacity(pixmap.data().len());
    for px in pixmap.data().chunks_exact(4) {
        let a = px[3] as u32;
        if a == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            out.extend_from_slice(&[
                (px[0] as u32 * 255 / a).min(255) as u8,
                (px[1] as u32 * 255 / a).min(255) as u8,
                (px[2] as u32 * 255 / a).min(255) as u8,
                a as u8,
            ]);
        }
    }
    Some((w, h, out))
}
