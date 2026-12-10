#[cfg(feature = "test-hooks")]
mod pause_point;
#[cfg(not(feature = "test-hooks"))]
mod production;

#[cfg(feature = "test-hooks")]
pub use pause_point::before_step;
#[cfg(feature = "test-hooks")]
pub use pause_point::phase_written;
#[cfg(not(feature = "test-hooks"))]
pub use production::before_step;
#[cfg(not(feature = "test-hooks"))]
pub use production::phase_written;
