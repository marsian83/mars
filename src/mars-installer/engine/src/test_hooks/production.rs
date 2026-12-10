use std::future;

use mars_install_proto::Step;

use crate::journal::Phase;

pub fn before_step(_step: Step) -> impl Future<Output = ()> {
    future::ready(())
}

pub fn phase_written(_phase: Phase) -> impl Future<Output = ()> {
    future::ready(())
}
