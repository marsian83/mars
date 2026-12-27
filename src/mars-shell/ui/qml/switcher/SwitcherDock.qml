pragma ComponentBehavior: Bound
import QtQuick

SwitcherDesign {
    id: row

    readonly property int count: switcher.windows.count
    readonly property var dockIcons: switcher.dock.iconCentres()
    readonly property real restingWidth: switcher.dock.slabWidth
    readonly property bool fromDock: restingWidth > 0
    readonly property bool out: switcher.presented
    readonly property real side: Tokens.dockPad
    readonly property real pitch: Math.min(Tokens.switcherPitch, (width - 2 * (Tokens.dockEdge + side)) / Math.max(count, 1))
    readonly property int iconSize: Math.round(Math.min(Tokens.dockIcon, pitch - Tokens.switcherIconRoom))
    readonly property size room: Qt.size(width * Tokens.switcherPreviewShare.width, height * Tokens.switcherPreviewShare.height)

    function centreAt(at: int): real {
        return width / 2 + (at - (count - 1) / 2) * pitch
    }

    function startOf(app: string, at: int): real {
        return dockIcons[app] ?? centreAt(at)
    }

    function fitted(window: var): size {
        if (!window)
            return Qt.size(0, 0)
        const share = Math.min(room.width / Math.max(window.w, 1), room.height / Math.max(window.h, 1), 1)
        return Qt.size(Math.round(window.w * share), Math.round(window.h * share))
    }

    function addressAt(x: real, y: real): string {
        if (within(preview, x, y))
            return switcher.selected
        const at = Math.floor((x - width / 2) / pitch + count / 2)
        return within(slab, x, y) && at >= 0 && at < count ? switcher.windows.get(at).address : ""
    }

    Spring {
        id: rise
        feel: Feels.enter
        target: row.out || row.fromDock ? 0 : Tokens.dockSlab + Tokens.dockEdge
    }
    Spring {
        id: previewCentre
        feel: Feels.fit
        target: Math.max(Tokens.dockEdge + preview.width / 2,
                         Math.min(row.centreAt(row.switcher.pickedAt), row.width - Tokens.dockEdge - preview.width / 2))
        onTargetChanged: if (!row.out) jump(target)
    }

    Glass {
        id: slab
        x: (row.width - width) / 2
        y: row.height - Tokens.dockEdge - height
        width: row.out || !row.fromDock ? row.count * row.pitch + 2 * row.side : row.restingWidth
        height: Tokens.dockSlab
        fitsContent: true
        holdAt: Qt.point(0.5, 1)
        transform: Translate { y: rise.value }
    }
    Repeater {
        model: row.switcher.windows

        SwitcherIcon {
            required property var model
            required property int index
            y: slab.y + Tokens.dockPad + rise.value
            icon: model.icon
            minimized: model.minimized
            size: row.iconSize
            centre: row.out ? row.centreAt(index) : row.startOf(model.app, index)
            stepsFromPicked: row.switcher.pickedAt - index
            resting: !row.out
        }
    }

    Glass {
        id: preview
        readonly property size picture: row.fitted(row.pickedWindow)
        x: previewCentre.value - width / 2
        y: slab.y - Tokens.switcherPreviewRise - height
        width: Math.max(picture.width, Tokens.switcherPreviewLeast) + 2 * (inset + hairline)
        height: picture.height + words.height + Tokens.gap + 2 * (inset + hairline)
        inset: Tokens.dockPopupPad
        fitsContent: row.out
        holdAt: Qt.point(0.5, 1)
        opacity: row.switcher.light

        Repeater {
            model: row.switcher.windows

            Fade {
                id: page
                required property var model
                required property int index
                readonly property size fit: row.fitted(model)
                current: index === row.switcher.pickedAt
                resizesCard: true
                anchors.horizontalCenter: words.horizontalCenter
                anchors.bottom: words.top
                anchors.bottomMargin: Tokens.gap
                width: fit.width
                height: fit.height

                WindowPicture {
                    anchors.fill: parent
                    capture: row.switcher.capture
                    window: page.model
                    still: row.switcher.stillOf(page.index)
                }
            }
        }
        WindowTitle {
            id: words
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            most: parent.width
            window: row.pickedWindow
        }
    }
}
