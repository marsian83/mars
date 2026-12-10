pragma ComponentBehavior: Bound
import QtQuick

LayerSurface {
    id: aside

    required property Welcome welcome
    readonly property string thing: welcome.trying !== "" ? welcome.trying : welcome.handingOff
    readonly property var about: welcome.about(thing)
    readonly property bool waiting: welcome.trying !== "" && !welcome.thingOpen
    readonly property bool pillUp: welcome.isOpen && welcome.away
    readonly property real pillHeight: pill.implicitHeight
    readonly property real pictureWidth: Math.min(width * Tokens.welcomePictureShare, Tokens.welcomePictureMost)

    function say(words: string): void {
        toast.offer(words)
    }
    function placeInput(): void {
        if (shown)
            setInputItems([pill])
    }

    name: "welcome-aside"
    layer: LayerSurface.Overlay
    anchors: LayerSurface.AnchorTop | LayerSurface.AnchorBottom | LayerSurface.AnchorLeft | LayerSurface.AnchorRight
    exclusiveZone: -1
    keyboard: LayerSurface.KeyboardNone
    shown: pillUp || pill.visible || picture.visible || toast.visible
    onShownChanged: placeInput()

    Appear {
        id: picture
        x: Math.round((aside.width - width) / 2)
        y: Math.round((aside.height - Tokens.osdBottomGap - aside.pillHeight - height) / 2)
        shown: aside.pillUp && aside.welcome.trying === "lens"

        Glass {
            corner: Tokens.window
            defaultCorner: Tokens.defaultWindow
            RoundImage {
                width: aside.pictureWidth
                height: width / Tokens.welcomePictureAspect
                radius: Tokens.window
                source: picture.visible ? aside.welcome.folder + "curiosity.webp" : ""
            }
        }
    }

    Appear {
        id: pill
        objectName: "welcome.pill"
        x: Math.round((aside.width - width) / 2)
        y: aside.height - Tokens.osdBottomGap - height
        origin: Qt.point(0.5, 1)
        shown: aside.pillUp
        onWidthChanged: aside.placeInput()
        onVisibleChanged: aside.placeInput()

        Glass {
            pill: true
            packed: true
            padded: true

            Row {
                spacing: Tokens.controlGap

                KeyCombos {
                    id: caps
                    anchors.verticalCenter: parent.verticalCenter
                    visible: aside.about.caps.length > 0
                    combos: [aside.about.caps]
                    HoverHandler {
                        enabled: aside.waiting
                        cursorShape: Qt.PointingHandCursor
                    }
                    TapHandler {
                        enabled: aside.waiting
                        gesturePolicy: TapHandler.ReleaseWithinBounds
                        onTapped: aside.welcome.openThing()
                    }
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    role: "strong"
                    text: aside.about.title
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    role: "sub"
                    text: aside.waiting || aside.welcome.handingOff !== "" ? aside.about.waiting : aside.about.opened
                }
                Button {
                    anchors.verticalCenter: parent.verticalCenter
                    filled: true
                    text: aside.waiting ? "Cancel" : "Done"
                    onClicked: {
                        if (aside.welcome.handingOff !== "")
                            aside.welcome.backFromHandOff()
                        else if (aside.waiting)
                            aside.welcome.cancelTry()
                        else
                            aside.welcome.closeThing()
                    }
                }
            }
        }
    }

    Toast {
        id: toast
        x: Math.round((aside.width - width) / 2)
        y: aside.height - Tokens.osdBottomGap - height
    }
}
