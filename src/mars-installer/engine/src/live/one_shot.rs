use anyhow::Context;

pub(crate) fn run_to_end<F: Future>(work: F) -> anyhow::Result<F::Output> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("starting a runtime for one piece of work")?;
    Ok(runtime.block_on(work))
}
