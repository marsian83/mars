pragma ComponentBehavior: Bound
import QtQuick

AppSurface {
    id: app

    property bool cardOnly: false
    property bool _opaque: false
    blurAreasOnly: cardOnly
    Concentric.radius: Tokens.window

    function open(): void {
        if (shown)
            raise()
        shown = true
        Shell.setShown(name, true)
    }
    function close(): void {
        shown = false
        Shell.setShown(name, false)
    }
    function toggle(): void { shown ? close() : open() }
    onClosed: Shell.setShown(name, false)
    onWindowChanged: _opaque = false

    readonly property Topic focusedWindow: Topic {
        name: app.active && !app.cardOnly ? "hypr.active" : ""
        onChanged: {
            const focused = data
            if (ready && focused.pid === Shell.pid && focused.title === app.title)
                app._opaque = focused.opaque
        }
    }

    GlassFace {
        visible: !app.cardOnly
        width: app.width
        height: app.height
        radius: Tokens.window
        edgeAlpha: 0
        ground: app._opaque ? 1 : Tokens.windowGlassAlpha
        rim: Theme.dark ? Tokens.windowGlassRimDark : Tokens.windowGlassRimLight
    }

    WindowRim {
        visible: !app.cardOnly
        z: 1000
        width: app.width
        height: app.height
        radius: Tokens.window
        thickness: 2
        from: Theme.role("fg")
        to: Theme.role("border_glow")
        idle: Qt.alpha(Theme.role("overlay"), 0.667)
        lit: app.active ? 1 : 0
        Behavior on lit { NumberAnimation { duration: 539; easing.type: Easing.OutQuint } }
    }

    onPressedAt: (at) => {
        if (app.cardOnly)
            return
        dent.at = at
        press.restart()
    }

    Item {
        id: dent
        property point at
        property real amount: 0
        readonly property bool pressing: press.running
        parent: app.contentItem.parent
        x: app.contentItem.x
        y: app.contentItem.y
        z: app.contentItem.z + 0.5
        width: app.contentItem.width
        height: app.contentItem.height
        visible: pressing && app.contentItem.visible

        ShaderEffectSource {
            id: grab
            sourceItem: dent.pressing ? app.contentItem : null
            hideSource: dent.pressing
            live: true
            visible: false
        }

        ShaderEffect {
            anchors.fill: parent
            property variant source: grab
            property size size: Qt.size(width, height)
            property point center: dent.at
            property real reach: 80
            property real amount: dent.amount
            property real depth: 0.03
            fragmentShader: "qrc:/shaders/dent.frag.qsb"
        }

        SequentialAnimation {
            id: press
            NumberAnimation { target: dent; property: "amount"; from: 0; to: 1; duration: 58; easing.type: Easing.OutCubic }
            NumberAnimation { target: dent; property: "amount"; to: 0; duration: 183; easing.type: Easing.InOutQuad }
        }
    }
}
