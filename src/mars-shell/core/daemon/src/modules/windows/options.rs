use crate::modules::hypr::socket;

const CARRY_OPTION: &str = "getoption plugin:mars_fling2snap:carry";
const INNER_GAP_OPTION: &str = "getoption general:gaps_in";
const OUTER_GAP_OPTION: &str = "getoption general:gaps_out";

pub(super) async fn carry_seconds() -> Option<f64> {
    socket::query(CARRY_OPTION).await.ok()?["float"].as_f64()
}

pub(super) async fn inner_gap() -> Option<i64> {
    gap(INNER_GAP_OPTION).await
}

pub(super) async fn outer_gap() -> Option<i64> {
    gap(OUTER_GAP_OPTION).await
}

async fn gap(option: &str) -> Option<i64> {
    let answer = socket::query(option).await.ok()?;
    answer["css"]
        .as_str()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}
