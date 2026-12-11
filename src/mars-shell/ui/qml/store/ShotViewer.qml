pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: viewer

    required property Item covered
    property string appName
    property var shots: []
    property int at: -1
    property bool shown: false
    property Item returnTo: null

    readonly property ZoomableShot shownPicture: (stage.current as ShotPage)?.picture ?? null
    readonly property var current: shots[at] ?? ({})
    readonly property bool currentFailed: StoreShots.failed(current.url ?? "")

    parent: covered.parent
    x: covered.x
    y: covered.y
    width: covered.width
    height: covered.height
    visible: shown || cover.moving

    function pathOf(shot: var): string {
        return StoreShots.pathOf(shot?.url ?? "")
    }
    function keyAt(index: int): string {
        return `${index} ${shots[index]?.url ?? ""}`
    }
    function openAt(name: string, appShots: var, index: int): void {
        appName = name
        shots = appShots
        at = index
        shownPicture?.fit()
        returnTo = Window.activeFocusItem
        shown = true
        cover.enter()
        forceActiveFocus()
        appShots.forEach(shot => StoreShots.fetch(shot.url))
    }
    function close(): void {
        if (!shown)
            return
        shown = false
        cover.leave()
        returnTo?.forceActiveFocus()
    }
    function step(by: int): void {
        const next = at + by
        if (next < 0 || next >= shots.length)
            return
        at = next
    }

    Keys.onPressed: event => {
        if (event.key === Qt.Key_Escape)
            close()
        else if (event.key === Qt.Key_Left)
            stage.turn(-1)
        else if (event.key === Qt.Key_Right)
            stage.turn(1)
        else if (event.key === Qt.Key_Home)
            step(-at)
        else if (event.key === Qt.Key_End)
            step(shots.length - 1 - at)
        else
            shownPicture?.zoomedByKey(event)
        event.accepted = true
    }

    BlurredCover {
        id: cover
        anchors.fill: parent
        behind: viewer.covered
        MediaStage {
            id: stage
            objectName: "store.viewer"
            anchors.fill: parent
            title: viewer.appName
            sub: viewer.shots.length > 1 ? `${viewer.at + 1} of ${viewer.shots.length}` : ""
            said: viewer.currentFailed ? "This screenshot couldn't be loaded" : ""
            entries: viewer.shots
            currentKey: viewer.keyAt(viewer.at)
            keyOf: (shot, index) => viewer.keyAt(index)
            page: ShotPage { gutter: stage.gutter }
            fingersTurn: viewer.shown && (viewer.shownPicture?.zoom ?? 1) <= 1
            media: viewer.shownPicture?.shownRect ?? Qt.rect(0, 0, 0, 0)
            strip: shotsStrip
            actions: [{ glyph: Tokens.glyphClose, tip: "Close (Escape)", then: () => viewer.close() }]
            onStepped: by => viewer.step(by)
            onScrolled: (pixels, angle, phased, at) => viewer.shownPicture?.scrolled(pixels, angle, phased, at)
            onDismissed: viewer.close()
            MediaStrip {
                id: shotsStrip
                objectName: "store.viewer.strip"
                parent: stage.stripPlace
                width: stage.width
                stills: viewer.shots.map(shot => viewer.pathOf(shot))
                at: viewer.at
                towardNext: stage.towardNext
                waits: viewer.shownPicture?.loading ?? false
                onPicked: index => viewer.step(index - viewer.at)
            }
        }
    }
}
