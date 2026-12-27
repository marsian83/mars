pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: shimmer

    property real radius: Tokens.control
    readonly property real band: 0.08

    clip: true

    RoundedBox {
        anchors.fill: parent
        radius: shimmer.radius
        color: Theme.alpha(Theme.fg, Tokens.fill)
    }
    Rectangle {
        id: sweep
        visible: !Tokens.reducedMotion
        width: shimmer.width
        height: shimmer.height
        gradient: Gradient {
            orientation: Gradient.Horizontal
            GradientStop { position: 0.3; color: Theme.alpha(Theme.fg, 0) }
            GradientStop { position: 0.5; color: Theme.alpha(Theme.fg, shimmer.band) }
            GradientStop { position: 0.7; color: Theme.alpha(Theme.fg, 0) }
        }
        XAnimator on x {
            from: -shimmer.width
            to: shimmer.width
            duration: Tokens.shimmerMs
            loops: Animation.Infinite
            running: shimmer.OnScreen.decorates
        }
    }
}
