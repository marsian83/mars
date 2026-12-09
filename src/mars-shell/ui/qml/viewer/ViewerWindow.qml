pragma ComponentBehavior: Bound
import QtQuick

AppWindow {
    id: viewerWindow

    required property int key
    required property ViewerApp app
    property string path: app.asked[key]?.path ?? ""
    property string order: app.asked[key]?.order ?? ""
    property var details: null
    readonly property var shownDetails: details?.path === path ? details : null
    property bool chromeShown: true
    readonly property string folder: Shell.parentPath(path)
    readonly property ViewerFolder pictures: ViewerFolder {
        folder: viewerWindow.folder
        order: viewerWindow.order
        path: viewerWindow.path
        details: viewerWindow.shownDetails
    }
    readonly property var current: pictures.current
    readonly property ViewerShown shownItem: showing

    function showPath(asked: string, askedOrder: string): void {
        if (askedOrder !== "")
            order = askedOrder
        path = asked
        raise()
    }
    function step(by: int): void {
        const next = pictures.items[pictures.at + by]
        if (next)
            path = next.path
    }
    function wake(): void {
        chromeShown = true
        rest.restart()
    }
    function readDetails(): void {
        const asked = path
        Core.call("files.details", { path: asked }, (ok, reply) => {
            if (viewerWindow.path === asked)
                viewerWindow.details = Object.assign({ path: asked }, ok ? reply : {})
        })
    }
    function trashCurrent(): void {
        const gone = path
        const after = pictures.items[pictures.at + 1] ?? pictures.items[pictures.at - 1]
        Core.call("fileops.trash", { paths: [gone], window: name }, ok => {
            if (!ok)
                return
            trashed.offer(`“${Shell.shownPath(gone).split("/").pop()}” moved to the Trash`)
            if (after)
                viewerWindow.path = after.path
            else
                viewerWindow.leave()
        })
    }
    function leave(): void {
        close()
        app.closed(key)
    }
    function showInFiles(): void {
        Core.call("explorer.show", { items: [path] }, Core.logged("viewer: show in Files"))
    }

    name: `viewer-${Shell.pid}-${key}`
    title: current.name ?? Shell.shownPath(path).split("/").pop()
    property size openedSize: Qt.size(0, 0)
    implicitWidth: openedSize.width
    implicitHeight: openedSize.height
    shown: openedSize.width > 0
    onClosed: viewerWindow.app.closed(key)
    onPathChanged: readDetails()
    Component.onCompleted: {
        readDetails()
        wake()
    }

    ViewerSize {
        id: sizer
        details: viewerWindow.shownDetails
        pdf: viewerWindow.shownItem.pdf?.document ?? null
        screenWidth: Screen.width
        screenHeight: Screen.height
        onKnownChanged: if (known && viewerWindow.openedSize.width === 0) viewerWindow.openedSize = fitted()
    }
    Timer {
        id: rest
        interval: Tokens.viewerChromeRestMs
        onTriggered: viewerWindow.chromeShown = false
    }
    FocusScope {
        anchors.fill: parent
        focus: true
        Keys.onPressed: event => event.accepted = keys.pressed(event)

        ViewerKeys {
            id: keys
            window: viewerWindow
            stage: mediaStage
        }
        BlurredGround {
            anchors.fill: parent
            source: viewerWindow.current.kind === "pdf" ? null : showing
        }
        HoverHandler {
            property point restedAt
            onPointChanged: {
                if (point.position.x === restedAt.x && point.position.y === restedAt.y)
                    return
                restedAt = point.position
                viewerWindow.wake()
            }
        }
        MediaStage {
            id: mediaStage
            objectName: "viewer.stage"
            anchors.fill: parent
            title: viewerWindow.title
            sub: [viewerWindow.pictures.items.length > 1 ? `${viewerWindow.pictures.at + 1} of ${viewerWindow.pictures.items.length}` : "",
                  viewerWindow.details?.kind_text ?? ""].filter(part => part !== "").join(" · ")
            at: viewerWindow.pictures.at
            count: viewerWindow.pictures.items.length
            keptOpen: true
            chromeShown: viewerWindow.chromeShown
            fingersTurn: !showing.zoomedIn
            media: showing.shownRect
            strip: viewerStrip
            actions: [{ glyph: Tokens.glyphFolder, tip: "Show in Files", then: () => viewerWindow.showInFiles() },
                      { glyph: Tokens.glyphDelete, tip: "Move to the Trash (Delete)", then: () => viewerWindow.trashCurrent() },
                      { glyph: Tokens.glyphClose, tip: "Close (Escape)", then: () => viewerWindow.leave() }]
            onStepped: by => viewerWindow.step(by)
            onScrolled: (pixels, angle, phased, at, zooms) => showing.scrolled(pixels, angle, phased, at, zooms)
            onLifted: showing.lifted()
            before: ViewerShown {
                anchors.fill: parent
                gutter: mediaStage.gutter
                row: viewerWindow.pictures.items[viewerWindow.pictures.at - 1] ?? {}
            }
            after: ViewerShown {
                anchors.fill: parent
                gutter: mediaStage.gutter
                row: viewerWindow.pictures.items[viewerWindow.pictures.at + 1] ?? {}
            }
            ViewerShown {
                id: showing
                anchors.fill: parent
                gutter: mediaStage.gutter
                row: viewerWindow.current
                live: true
                chromeShown: viewerWindow.chromeShown
            }
            MediaStrip {
                id: viewerStrip
                objectName: "viewer.strip"
                parent: mediaStage.stripPlace
                width: mediaStage.width
                stills: viewerWindow.pictures.items.map(row => row.thumb ?? (row.kind === "pdf" ? "" : row.path))
                at: viewerWindow.pictures.at
                towardNext: mediaStage.towardNext
                onPicked: index => viewerWindow.step(index - viewerWindow.pictures.at)
            }
        }
        UndoToast {
            id: trashed
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            anchors.bottomMargin: Tokens.saveBarLift
            onUndone: Core.call("fileops.undo", { window: viewerWindow.name }, Core.logged("viewer: undo trash"))
        }
    }
}
