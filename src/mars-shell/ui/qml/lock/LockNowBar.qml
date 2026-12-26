pragma ComponentBehavior: Bound
import QtQuick

Loader {
    id: slot

    readonly property real px: 1 / Screen.devicePixelRatio
    readonly property size canvas: Qt.size(1000, 900)
    readonly property NowBar bar: (item as Feed)?.bar ?? null
    readonly property real pillTop: bar ? (bar.pillBottom + bar.pillSize.height) * px : 0
    readonly property real opened: bar?.opened ?? 0

    component Feed: Item {
        required property NowBar bar
    }

    sourceComponent: Feed {
        id: feed
        bar: nowBar

        property Topic nowTopic: Topic { name: "media.now" }
        property Topic lyricsTopic: Topic { name: "media.lyrics" }
        property Topic wave: Topic { name: nowBar.playing ? "media.wave" : "" }
        property PlayClock clock: PlayClock { source: feed.nowTopic; following: true }

        width: slot.width
        height: slot.height

        NowBar {
            id: nowBar
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            width: slot.canvas.width
            height: slot.canvas.height
            scale: slot.px
            transformOrigin: Item.Bottom
            now: feed.nowTopic.data
            lyrics: feed.lyricsTopic.data
            levels: feed.wave.value ?? []
            position: feed.clock.position
            canSeek: feed.clock.canSeek
            onActed: cmd => Core.call("media.control", { cmd: cmd }, Core.logged("lock: " + cmd))
            onScrubbed: seconds => feed.clock.scrub(seconds)
            onReleased: seconds => feed.clock.seekTo(seconds, true)
        }
    }
}
