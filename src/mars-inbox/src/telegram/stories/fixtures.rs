use grammers_tl_types as tl;

pub(super) fn photo() -> tl::enums::MessageMedia {
    tl::types::MessageMediaPhoto {
        spoiler: false,
        live_photo: false,
        photo: Some(tl::types::PhotoEmpty { id: 7 }.into()),
        ttl_seconds: None,
        video: None,
    }
    .into()
}

pub(super) fn video() -> tl::enums::MessageMedia {
    let document = tl::types::Document {
        id: 8,
        access_hash: 0,
        file_reference: Vec::new(),
        date: 0,
        mime_type: "video/mp4".into(),
        size: 1000,
        thumbs: None,
        video_thumbs: None,
        dc_id: 4,
        attributes: vec![
            tl::types::DocumentAttributeVideo {
                round_message: false,
                supports_streaming: true,
                nosound: false,
                duration: 12.0,
                w: 720,
                h: 1280,
                preload_prefix_size: None,
                video_start_ts: None,
                video_codec: None,
            }
            .into(),
        ],
    };
    tl::types::MessageMediaDocument {
        nopremium: false,
        spoiler: false,
        video: true,
        round: false,
        voice: false,
        document: Some(document.into()),
        alt_documents: None,
        video_cover: None,
        video_timestamp: None,
        ttl_seconds: None,
    }
    .into()
}

pub(super) fn item(
    id: i32,
    media: tl::enums::MessageMedia,
    caption: Option<&str>,
) -> tl::types::StoryItem {
    tl::types::StoryItem {
        pinned: false,
        public: false,
        close_friends: false,
        min: false,
        noforwards: false,
        edited: false,
        contacts: true,
        selected_contacts: false,
        out: false,
        id,
        date: 1_000,
        from_id: None,
        fwd_from: None,
        expire_date: 87_400,
        caption: caption.map(str::to_string),
        entities: None,
        media,
        media_areas: None,
        privacy: None,
        views: None,
        sent_reaction: None,
        albums: None,
        music: None,
    }
}
