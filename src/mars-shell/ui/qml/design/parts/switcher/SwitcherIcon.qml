pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: switcherIcon

    required property string icon
    required property real centre
    required property int stepsFromPicked
    property bool resting: false
    property bool minimized: false
    property int size: Tokens.dockIcon
    readonly property bool picked: !resting && stepsFromPicked === 0

    width: size
    height: Tokens.dockIcon
    z: picked ? 1 : 0
    opacity: light.value
    transform: [
        Scale {
            origin.x: switcherIcon.width / 2
            origin.y: switcherIcon.height
            xScale: swell.value
            yScale: swell.value
        },
        Translate { x: place.value - switcherIcon.width / 2 }
    ]

    Spring {
        id: place
        feel: Tokens.springy(Feels.fit)
        target: switcherIcon.centre - (switcherIcon.resting || Tokens.reducedMotion ? 0 : Math.sign(switcherIcon.stepsFromPicked) * Tokens.switcherLean)
    }
    Spring {
        id: swell
        feel: Tokens.springy(Feels.fit)
        target: switcherIcon.picked && !Tokens.reducedMotion ? Tokens.switcherPickedScale : 1
    }
    Spring {
        id: light
        feel: Feels.fade
        target: switcherIcon.resting || switcherIcon.picked ? 1 : switcherIcon.minimized ? Tokens.switcherMinimizedAlpha : Tokens.switcherWaitingAlpha
    }

    AppIcon {
        anchors.bottom: parent.bottom
        size: switcherIcon.size
        names: switcherIcon.icon !== "" ? [switcherIcon.icon] : null
    }
}
