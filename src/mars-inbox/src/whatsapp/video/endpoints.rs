use std::sync::Arc;

use whatsapp_rust::voip::{VideoFrame, VideoSink, VideoSource};

use super::call_video::Video;
use super::pipeline::FPS;

const RTP_CLOCK_HZ: u32 = 90_000;

#[derive(Clone)]
pub(in crate::whatsapp) struct Source(pub(in crate::whatsapp) Arc<Video>);

impl VideoSource for Source {
    fn frames(&self) -> async_channel::Receiver<Vec<u8>> {
        self.0.to_call.1.clone()
    }

    fn rtp_timestamp_stride(&self) -> u32 {
        RTP_CLOCK_HZ / FPS
    }
}

#[derive(Clone)]
pub(in crate::whatsapp) struct Sink(pub(in crate::whatsapp) Arc<Video>);

impl VideoSink for Sink {
    fn playout(&self) -> async_channel::Sender<VideoFrame> {
        self.0.from_call.clone()
    }
}
