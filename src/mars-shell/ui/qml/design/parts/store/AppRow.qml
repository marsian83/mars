pragma ComponentBehavior: Bound
import QtQuick

Nudge {
    id: appRow

    required property var row
    property string line: row.summary ?? ""
    property bool selected: false
    property bool held: false
    property alias iconSize: lockup.iconSize
    property string pill: ""
    signal aimed(Item source, list<Item> parts, real corner, string id)
    signal picked(Item source, list<Item> parts, real corner, string id)
    signal installAsked(string id)
    signal menuAsked(real x, real y)
    readonly property list<Item> parts: [lockup.iconItem, lockup.nameItem, lockup.summaryItem, trailing]
    readonly property string appId: row.id
    readonly property bool loaded: (row.state ?? "") !== ""
    readonly property bool narrow: width < Tokens.storeRowLeast
    readonly property real trailTop: narrow ? Tokens.storeRowPad + lockup.implicitHeight + Tokens.gap : Tokens.storeRowPad
    readonly property real trailHeight: narrow ? trailing.implicitHeight : height - 2 * Tokens.storeRowPad
    readonly property Item trailing: statePill.visible ? statePill : button

    function aim(): void {
        aimed(appRow, parts, ground.radius, row.id)
    }
    function pick(): void {
        picked(appRow, parts, ground.radius, row.id)
    }

    onAppIdChanged: {
        settle()
        button.settle()
    }

    pressed: tap.pressed
    implicitHeight: (narrow ? lockup.implicitHeight + Tokens.gap + trailing.implicitHeight : Math.max(lockup.implicitHeight, trailing.implicitHeight)) + 2 * Tokens.storeRowPad
    activeFocusOnTab: true
    Keys.onPressed: event => {
        if (ListKeys.activates(event)) {
            event.accepted = true
            appRow.pick()
        } else if (ListKeys.asksMenu(event)) {
            event.accepted = true
            appRow.menuAsked(Tokens.pad, appRow.height)
        }
    }
    Accessible.role: Accessible.Button
    Accessible.name: row.name
    Accessible.onPressAction: appRow.pick()

    Tint {
        id: ground
        width: appRow.width
        height: appRow.height
        Concentric.minimum: Tokens.control
        radius: Concentric.largest
        level: hover.hovered ? Tokens.hover : 0
        firm: tap.pressed || appRow.selected || appRow.held ? Tokens.selected : 0
    }

    AppLockup {
        id: lockup
        x: Tokens.storeRowPad
        y: appRow.narrow ? Tokens.storeRowPad : Math.round((appRow.height - height) / 2)
        width: (appRow.trailing.visible && !appRow.narrow ? appRow.trailing.x - Tokens.storeLockupGap : appRow.width - Tokens.storeRowPad) - x
        height: implicitHeight
        icon: appRow.row.icon ?? ""
        glyph: appRow.row.glyph ?? ""
        name: appRow.row.name
        ink: appRow.loaded ? Theme.fg : Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
        summary: button.note !== "" ? button.note : appRow.line
        summaryError: button.failure !== ""
    }

    AppButton {
        id: button
        x: appRow.width - width - Tokens.storeRowPad
        y: appRow.trailTop + Math.round((appRow.trailHeight - height) / 2)
        row: appRow.row
        replaced: appRow.pill !== ""
        onInstallAsked: id => appRow.installAsked(id)
    }
    Spinner {
        x: appRow.width - width - Tokens.storeRowPad
        y: appRow.trailTop + Math.round((appRow.trailHeight - height) / 2)
        visible: !appRow.loaded
        spinning: !appRow.loaded && waitingTopic.data.online !== false
    }
    Topic { id: waitingTopic; name: appRow.loaded ? "" : "store" }
    StatusPill {
        id: statePill
        x: appRow.width - width - Tokens.storeRowPad
        y: appRow.trailTop + Math.round((appRow.trailHeight - height) / 2)
        visible: appRow.pill !== "" && !button.visible
        text: appRow.pill
    }

    TipHover { id: hover; parent: appRow.hits }
    TapHandler {
        id: tap
        parent: appRow.hits
        enabled: appRow.loaded
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onPressedChanged: if (pressed) appRow.aim()
        onTapped: appRow.pick()
    }
    SecondaryTap {
        parent: appRow.hits
        onAsked: (x, y) => appRow.menuAsked(x, y)
    }

    FocusRing {
        visible: appRow.activeFocus
        around: ground
        cornerRadius: ground.radius
    }
}
