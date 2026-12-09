use anyhow::Result;

const ANSWER_LIMIT: u64 = 64 << 20;
pub(super) const RETRY_AFTER_DEFAULT: u64 = 30;

pub(super) struct Answer {
    pub status: u16,
    pub retry_after: Option<u64>,
    pub body: String,
}

impl Answer {
    pub(super) fn read(mut response: ureq::http::Response<ureq::Body>) -> Result<Self> {
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse().ok());
        let body = response
            .body_mut()
            .with_config()
            .limit(ANSWER_LIMIT)
            .read_to_string()?;
        Ok(Self {
            status,
            retry_after,
            body,
        })
    }
}
