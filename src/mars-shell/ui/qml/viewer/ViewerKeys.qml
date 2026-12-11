pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: viewerKeys

    required property ViewerWindow window
    required property MediaStage stage
    readonly property PdfPages pages: window.shownItem?.pdf?.pages ?? null

    function pressed(event: KeyEvent): bool {
        window.wake()
        if (event.key === Qt.Key_Escape)
            window.leave()
        else if (event.key === Qt.Key_Left || event.key === Qt.Key_Right)
            stage.turn(event.key === Qt.Key_Left ? -1 : 1)
        else if (event.key === Qt.Key_Delete)
            window.trashCurrent()
        else if (pages)
            return pagesPressed(event) || (window.shownItem?.zoomedByKey(event) ?? false)
        else if (event.key === Qt.Key_Home || event.key === Qt.Key_End)
            window.step(event.key === Qt.Key_Home ? -window.pictures.at : window.pictures.items.length - 1 - window.pictures.at)
        else
            return (window.shownItem?.zoomedByKey(event) ?? false)
        return true
    }
    function pagesPressed(event: KeyEvent): bool {
        const back = event.modifiers & Qt.ShiftModifier
        if (event.key === Qt.Key_Up || event.key === Qt.Key_Down)
            pages.scrollBy((event.key === Qt.Key_Up ? -1 : 1) * Tokens.pdfLineStep)
        else if (event.key === Qt.Key_PageUp || event.key === Qt.Key_PageDown)
            pages.pageBy(event.key === Qt.Key_PageUp ? -1 : 1)
        else if (event.key === Qt.Key_Space)
            pages.pageBy(back ? -1 : 1)
        else if (event.key === Qt.Key_Home || event.key === Qt.Key_End)
            pages.toEnd(event.key === Qt.Key_End)
        else
            return false
        return true
    }
}
