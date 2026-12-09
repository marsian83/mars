pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: viewerSize

    required property var details
    required property PdfDocument pdf
    required property real screenWidth
    required property real screenHeight
    readonly property bool known: details !== null && (!isPdf(details) || (pdf !== null && pdf.status !== PdfDocument.Loading))
    readonly property real widest: screenWidth * Tokens.viewerOfOutput
    readonly property real tallest: screenHeight * Tokens.viewerOfOutput

    function isPdf(shown: var): bool {
        return (shown?.kind ?? "") === "pdf"
    }
    function fitted(): size {
        const wanted = isPdf(details) ? pdfSize() : pictureSize()
        return Qt.size(Math.round(Math.max(Tokens.viewerSmallest, Math.min(widest, wanted.width))),
                       Math.round(Math.max(Tokens.viewerSmallest, Math.min(tallest, wanted.height))))
    }
    function pictureSize(): size {
        if (!details?.width || !details?.height)
            return Qt.size(widest, tallest)
        const room = Qt.size(widest - Tokens.viewerSideRoom, tallest - Tokens.viewerChromeRoom)
        const scale = Math.min(1, room.width / details.width, room.height / details.height)
        return Qt.size(details.width * scale + Tokens.viewerSideRoom, details.height * scale + Tokens.viewerChromeRoom)
    }
    function pdfSize(): size {
        const page = pdf?.widestPage ?? Qt.size(0, 0)
        if (page.width <= 0 || page.height <= 0)
            return Qt.size(widest, tallest)
        const pageHeight = tallest - Tokens.viewerChromeRoom
        return Qt.size(pageHeight * page.width / page.height + 2 * Tokens.pdfSide, tallest)
    }
}
