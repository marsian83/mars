use std::time::Duration;

use crate::public_agent::public_agent;

const TIMEOUT: Duration = Duration::from_mins(1);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

pub(super) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .build()
        .new_agent()
}

pub(super) fn picture_agent() -> ureq::Agent {
    public_agent(
        ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            .max_redirects(0)
            .build(),
    )
}

pub(super) fn transfer_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_recv_response(Some(TIMEOUT))
        .timeout_per_read(Some(TIMEOUT))
        .timeout_per_write(Some(TIMEOUT))
        .http_status_as_error(false)
        .build()
        .new_agent()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public_agent::stand_in;

    #[test]
    fn a_picture_inside_our_own_network_is_not_fetched() {
        let proxy = ureq::Proxy::new("http://127.0.0.1:9").unwrap();
        for (url, proxy) in [
            ("https://127.0.0.1:9/x.png", None),
            ("https://localhost:9/x.png", None),
            ("https://192.168.1.1/x.png", Some(proxy)),
        ] {
            let e = picture_agent()
                .get(url)
                .config()
                .proxy(proxy)
                .build()
                .call()
                .unwrap_err();
            assert!(e.to_string().contains("inside our own network"), "{e}");
        }
    }

    #[test]
    fn a_picture_that_moved_is_not_followed() {
        let (proxy, served) = stand_in::proxy(stand_in::REDIRECT_INSIDE);
        let answer = picture_agent()
            .get("http://example.com/x.png")
            .config()
            .proxy(Some(proxy))
            .build()
            .call()
            .unwrap();
        assert_eq!(answer.status(), 302);
        assert!(!stand_in::was_asked_again(served));
    }
}
