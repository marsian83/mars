pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: progressButton

    required property string label
    property string spoken: label
    property bool primary: false
    property bool squared: false
    property bool leading: false
    property bool busy: false
    property real progress: -1
    property bool cancellable: false
    property string blocked
    property string tip
    signal clicked()
    signal cancelled()

    readonly property bool moving: narrow.value !== narrow.target || shown.value !== shown.target
    readonly property bool ringed: busy && !moving
    readonly property bool mapped: OnScreen.shown
    readonly property bool offersCancel: busy && cancellable
    readonly property real cancelRoom: face.naturalHeight + Tokens.controlGap + cancel.implicitWidth
    readonly property real pillWidth: caption.implicitWidth + 2 * (primary ? face.primaryPadX : squared ? face.plainPadX : face.roundedPadX)

    function settle(): void {
        for (const spring of [narrow, shown, ringShown, measured, swept, offered])
            spring.jump(spring.target)
    }

    implicitWidth: leading && !offersCancel ? pillWidth : Math.max(pillWidth, cancelRoom)
    implicitHeight: face.naturalHeight

    Spring { id: narrow; feel: Feels.fit; target: progressButton.busy ? 1 : 0 }
    Spring { id: shown; essential: true; feel: progressButton.busy ? Feels.fade : Feels.pop; target: progressButton.busy ? 0 : 1 }
    Spring { id: ringShown; feel: Feels.fade; target: progressButton.busy ? 1 : 0 }
    Spring { id: measured; feel: Feels.fade; target: progressButton.progress >= 0 ? 1 : 0 }
    Spring { id: swept; essential: true; feel: Feels.glide; target: Tokens.unit(progressButton.progress) }
    Spring { id: offered; feel: Feels.fade; target: progressButton.offersCancel ? 1 : 0 }

    Item {
        id: pill

        readonly property real ringHalf: height / 2
        readonly property real restCorner: progressButton.primary || progressButton.squared ? Tokens.controlCorner(height) : Tokens.pillCorner(height)
        readonly property real halfWidth: width / 2 + (ringHalf - width / 2) * narrow.value

        x: progressButton.leading ? 0 : parent.width - width
        width: progressButton.pillWidth
        height: progressButton.height
        opacity: progressButton.blocked === "" ? 1 : progressButton.primary ? Tokens.disabledAlpha : 0.5
        layer.enabled: progressButton.moving || progressButton.blocked !== ""
        PixelSnap.active: layer.enabled
        layer.effect: ShaderEffect {
            property size size: Qt.size(pill.width, pill.height)
            property point boxCentre: Qt.point(progressButton.leading ? pill.halfWidth : pill.width - pill.halfWidth, pill.ringHalf)
            property size boxHalf: Qt.size(pill.halfWidth, pill.ringHalf)
            property real boxCorner: Math.max(0, Math.min(pill.restCorner + (pill.ringHalf - pill.restCorner) * narrow.value,
                                                          pill.halfWidth, pill.ringHalf))
            fragmentShader: "qrc:/shaders/roundmask.frag.qsb"
        }

        Button {
            id: face
            x: progressButton.leading ? 0 : parent.width - width
            width: progressButton.ringed ? pill.height : pill.width
            height: pill.height
            kind: progressButton.primary && !progressButton.busy ? "primary" : "plain"
            filled: true
            rounded: !(progressButton.primary || progressButton.squared) || progressButton.ringed
            tip: progressButton.busy ? "" : progressButton.tip
            Accessible.name: progressButton.spoken
            onClicked: if (!progressButton.busy && progressButton.blocked === "") progressButton.clicked()
        }

        Txt {
            id: caption
            anchors.centerIn: parent
            visible: opacity > 0
            opacity: Tokens.unit(shown.value)
            scale: Tokens.reducedMotion ? 1 : Tokens.progressButtonPop + (1 - Tokens.progressButtonPop) * shown.value
            layer.enabled: progressButton.moving
            layer.smooth: true
            text: progressButton.label
            font.weight: progressButton.primary ? Font.DemiBold : Tokens.weight
            color: progressButton.primary ? Theme.bg : Theme.fg
        }
    }

    Item {
        id: ring
        readonly property real inset: (progressButton.height - width) / 2
        x: progressButton.leading ? inset : parent.width - width - inset
        anchors.verticalCenter: parent.verticalCenter
        width: Tokens.progressButtonRing
        height: Tokens.progressButtonRing
        opacity: Tokens.unit(ringShown.value)
        visible: opacity > 0

        Loader {
            anchors.fill: parent
            active: ring.visible
            sourceComponent: Item {
                Arc {
                    anchors.fill: parent
                    color: Theme.alpha(Theme.fg, Tokens.trackAlpha)
                    line: Tokens.progressRingLine
                    sweep: 1
                }
                Arc {
                    anchors.fill: parent
                    rotation: -90
                    opacity: Tokens.unit(measured.value)
                    visible: opacity > 0
                    color: Theme.accent
                    line: Tokens.progressRingLine
                    sweep: Tokens.unit(swept.value)
                }
                Arc {
                    id: spin
                    anchors.fill: parent
                    opacity: 1 - Tokens.unit(measured.value)
                    visible: opacity > 0
                    color: Theme.accent
                    line: Tokens.progressRingLine
                    sweep: Tokens.progressButtonSpin
                    RotationAnimator on rotation {
                        from: 0
                        to: 360
                        duration: Tokens.spinMs
                        loops: Animation.Infinite
                        running: spin.visible && progressButton.mapped
                    }
                }
            }
        }
    }

    Item {
        readonly property real inset: progressButton.height + Tokens.controlGap
        x: progressButton.leading ? inset : parent.width - width - inset
        anchors.verticalCenter: parent.verticalCenter
        width: cancel.implicitWidth
        height: cancel.implicitHeight
        opacity: Tokens.unit(offered.value)
        visible: opacity > 0

        Button {
            id: cancel
            text: "Cancel"
            onClicked: if (progressButton.offersCancel) progressButton.cancelled()
        }
    }

    MouseArea {
        anchors.fill: pill
        visible: progressButton.blocked !== ""
        acceptedButtons: Qt.AllButtons
        hoverEnabled: true
        TipHover { text: progressButton.blocked }
    }
}
