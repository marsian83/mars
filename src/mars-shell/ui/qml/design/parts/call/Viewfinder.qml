pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: viewfinder

    required property Item behind
    property string cameraKey
    property bool shown: false
    property bool recording: false
    property bool busy: false
    property bool video: false
    property string said
    readonly property bool showing: feed.showing
    property int recordedSeconds: 0
    signal shutterPressed()
    signal dismissed()

    readonly property string recordedTime: Format.clock(recordedSeconds)

    visible: shown || cover.moving
    onShownChanged: shown ? cover.enter() : cover.leave()
    onRecordingChanged: if (recording) recordedSeconds = 0

    function press(): void {
        if (!showing || busy)
            return
        if (!video) {
            flash.jump(Tokens.viewfinderFlashAlpha)
            flash.target = 0
        }
        shutterPressed()
    }

    Keys.onPressed: event => {
        if (event.key === Qt.Key_Escape)
            dismissed()
        else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space)
            press()
        event.accepted = true
    }

    Spring { id: flash; feel: Feels.fade; target: 0 }
    Timer {
        interval: Tokens.clockTickMs
        repeat: true
        running: viewfinder.recording
        onTriggered: viewfinder.recordedSeconds += 1
    }

    BlurredCover {
        id: cover
        anchors.fill: parent
        behind: viewfinder.behind
        MediaStage {
            id: stage
            anchors.fill: parent
            said: viewfinder.said
            fingersTurn: false
            keptOpen: viewfinder.recording
            media: Qt.rect(frame.x, frame.y, frame.width, frame.height)
            strip: controls
            actions: [{ name: "viewfinder.close", glyph: Tokens.glyphClose, tip: "Close (Escape)", then: () => viewfinder.dismissed() }]
            onDismissed: viewfinder.dismissed()

            Item {
                id: place
                anchors.fill: parent
                readonly property real aspect: feed.frameSize.width > 0 ? feed.frameSize.width / feed.frameSize.height : Tokens.viewfinderAspect
                readonly property real widest: Math.max(0, width - 2 * stage.gutter)

                Item {
                    id: frame
                    anchors.centerIn: parent
                    width: Math.round(Math.min(place.widest, place.height * place.aspect))
                    height: Math.round(width / place.aspect)
                    DarkStage {
                        anchors.fill: parent
                        Concentric.minimum: Tokens.control
                        takesPresses: false
                    }
                    VideoFeed {
                        id: feed
                        anchors.fill: parent
                        source: viewfinder.visible && viewfinder.cameraKey !== "" ? `camera:${viewfinder.cameraKey}` : ""
                        fill: true
                        Concentric.minimum: Tokens.control
                        radius: Concentric.largest
                    }
                    RoundedBox {
                        anchors.fill: parent
                        Concentric.minimum: Tokens.control
                        color: "white"
                        opacity: flash.value
                        visible: opacity > 0
                    }
                }
            }
            Item {
                id: controls
                parent: stage.stripPlace
                width: stage.width
                height: Tokens.shutter + 2 * Tokens.gap

                Shutter {
                    id: shutter
                    objectName: "viewfinder.shutter"
                    anchors.centerIn: parent
                    ready: viewfinder.showing
                    video: viewfinder.video
                    recording: viewfinder.recording
                    tip: viewfinder.recording ? "Stop and attach (Enter)" : viewfinder.video ? "Start recording (Enter)" : "Take a photo (Enter)"
                    onClicked: viewfinder.press()
                }
                Fade {
                    anchors.left: shutter.right
                    anchors.leftMargin: Tokens.shutterSideGap
                    anchors.verticalCenter: shutter.verticalCenter
                    width: modes.implicitWidth
                    height: modes.implicitHeight
                    current: !viewfinder.recording
                    Segmented {
                        id: modes
                        Accessible.name: "Camera mode"
                        anchors.fill: parent
                        onStage: true
                        choices: [{ key: "photo", name: "Photo" }, { key: "video", name: "Video" }]
                        chosen: viewfinder.video ? "video" : "photo"
                        onPicked: key => viewfinder.video = key === "video"
                    }
                }
                Fade {
                    anchors.left: shutter.right
                    anchors.leftMargin: Tokens.shutterSideGap
                    anchors.verticalCenter: shutter.verticalCenter
                    width: time.implicitWidth
                    height: time.implicitHeight
                    current: viewfinder.recording
                    StageLabel {
                        id: time
                        role: "strong"
                        num: true
                        text: viewfinder.recordedTime
                    }
                }
            }
        }
    }
}
