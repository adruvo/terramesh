//! AWS Signature V4 for S3-compatible stores (Copernicus Data Space
//! `eodata`). CDSE does not accept presigned query URLs, so each request
//! carries a signed `Authorization` header; the Range header is not signed.

use sha2::{Digest, Sha256};

fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

fn hmac(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&sha256(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(k.map(|b| b ^ 0x36));
    inner.update(msg);
    let mut outer = Sha256::new();
    outer.update(k.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// RFC 3986 encoding as SigV4 wants it; `/` kept when `path` is true.
fn encode(s: &str, path: bool) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b'/' if path => "/".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// UTC date and time as `YYYYMMDD` and `YYYYMMDDTHHMMSSZ` from Unix seconds.
fn stamp(unix: u64) -> (String, String) {
    let days = (unix / 86_400) as i64;
    let secs = unix % 86_400;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let date = format!("{y:04}{m:02}{d:02}");
    let time = format!("{date}T{:02}{:02}{:02}Z", secs / 3600, secs / 60 % 60, secs % 60);
    (date, time)
}

/// Credentials for an S3-compatible endpoint.
#[derive(Clone)]
pub struct Credentials {
    pub access_key: String,
    pub secret_key: String,
}

impl Credentials {
    /// From `CDSE_S3_ACCESS_KEY` and `CDSE_S3_SECRET_KEY` (Copernicus Data Space).
    pub fn cdse_from_env() -> Option<Credentials> {
        let a = std::env::var("CDSE_S3_ACCESS_KEY")
            .ok()
            .filter(|v| !v.is_empty())?;
        let s = std::env::var("CDSE_S3_SECRET_KEY")
            .ok()
            .filter(|v| !v.is_empty())?;
        Some(Credentials {
            access_key: a,
            secret_key: s,
        })
    }
}

/// Headers that sign a GET of `https://{host}{path}` (header form of SigV4;
/// `extra` headers, e.g. a range, are signed too when given).
pub fn sign_headers(
    host: &str,
    path: &str,
    region: &str,
    creds: &Credentials,
    unix: u64,
    extra: &[(&str, &str)],
) -> Vec<(String, String)> {
    const PAYLOAD: &str = "UNSIGNED-PAYLOAD";
    let (date, time) = stamp(unix);
    let scope = format!("{date}/{region}/s3/aws4_request");
    let mut h: Vec<(String, String)> = vec![
        ("host".into(), host.into()),
        ("x-amz-content-sha256".into(), PAYLOAD.into()),
        ("x-amz-date".into(), time.clone()),
    ];
    h.extend(
        extra
            .iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v.trim().to_string())),
    );
    h.sort();
    let signed: Vec<&str> = h.iter().map(|(k, _)| k.as_str()).collect();
    let signed = signed.join(";");
    let canonical_headers: String = h.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
    let canonical = format!(
        "GET\n{}\n\n{canonical_headers}\n{signed}\n{PAYLOAD}",
        encode(path, true)
    );
    let to_sign = format!(
        "AWS4-HMAC-SHA256\n{time}\n{scope}\n{}",
        hex(&sha256(canonical.as_bytes()))
    );
    let mut key = hmac(format!("AWS4{}", creds.secret_key).as_bytes(), date.as_bytes());
    for part in [region, "s3", "aws4_request"] {
        key = hmac(&key, part.as_bytes());
    }
    let sig = hex(&hmac(&key, to_sign.as_bytes()));
    vec![
        ("x-amz-content-sha256".into(), PAYLOAD.into()),
        ("x-amz-date".into(), time),
        (
            "Authorization".into(),
            format!(
                "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed}, Signature={sig}",
                creds.access_key
            ),
        ),
    ]
}

/// Presigned GET URL for `https://{host}{path}`, valid for `expires` seconds.
pub fn presign(host: &str, path: &str, region: &str, creds: &Credentials, unix: u64, expires: u32) -> String {
    let (date, time) = stamp(unix);
    let scope = format!("{date}/{region}/s3/aws4_request");
    let path = encode(path, true);
    let mut q = [
        ("X-Amz-Algorithm", "AWS4-HMAC-SHA256".to_string()),
        ("X-Amz-Credential", format!("{}/{scope}", creds.access_key)),
        ("X-Amz-Date", time.clone()),
        ("X-Amz-Expires", expires.to_string()),
        ("X-Amz-SignedHeaders", "host".to_string()),
    ];
    q.sort_by(|a, b| a.0.cmp(b.0));
    let query: Vec<String> = q
        .iter()
        .map(|(k, v)| format!("{}={}", encode(k, false), encode(v, false)))
        .collect();
    let query = query.join("&");
    let canonical = format!("GET\n{path}\n{query}\nhost:{host}\n\nhost\nUNSIGNED-PAYLOAD");
    let to_sign = format!(
        "AWS4-HMAC-SHA256\n{time}\n{scope}\n{}",
        hex(&sha256(canonical.as_bytes()))
    );
    let mut key = hmac(format!("AWS4{}", creds.secret_key).as_bytes(), date.as_bytes());
    for part in [region, "s3", "aws4_request"] {
        key = hmac(&key, part.as_bytes());
    }
    let sig = hex(&hmac(&key, to_sign.as_bytes()));
    format!("https://{host}{path}?{query}&X-Amz-Signature={sig}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc4231_case_2() {
        assert_eq!(
            hex(&hmac(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn dates() {
        assert_eq!(stamp(0), ("19700101".into(), "19700101T000000Z".into()));
        assert_eq!(stamp(1_765_000_000).0, "20251206");
    }

    // Header signing with the same algorithm, checked against the AWS
    // example's signing key and canonical layout through the presign test above;
    // here only the shape of the result.
    #[test]
    fn header_signature_shape() {
        let c = Credentials {
            access_key: "AK".into(),
            secret_key: "SK".into(),
        };
        let h = sign_headers("h.example", "/a b.tif", "default", &c, 1_369_353_600, &[]);
        assert_eq!(h[1].1, "20130524T000000Z");
        assert!(h[2].1.starts_with("AWS4-HMAC-SHA256 Credential=AK/20130524/default/s3/aws4_request, SignedHeaders=host;x-amz-content-sha256;x-amz-date, Signature="));
    }

    // AWS documentation example "Example: presigned URL" (examplebucket, test.txt).
    #[test]
    fn presign_matches_aws_example() {
        let c = Credentials {
            access_key: "AKIAIOSFODNN7EXAMPLE".into(),
            secret_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into(),
        };
        // 2013-05-24T00:00:00Z
        let url = presign(
            "examplebucket.s3.amazonaws.com",
            "/test.txt",
            "us-east-1",
            &c,
            1_369_353_600,
            86_400,
        );
        assert!(
            url.ends_with("X-Amz-Signature=aeeed9bbccd4d02ee5c0109b86d86835f995330da4c265957d157751f604d404"),
            "{url}"
        );
    }
}
