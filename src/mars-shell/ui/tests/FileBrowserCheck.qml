pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: check
    width: Tokens.explorerWidth
    height: Tokens.explorerHeight
    property string stage: "Recents"
    readonly property string downloads: browser.homeFolder + "/Downloads"
    readonly property string report: downloads + "/report.txt"
    readonly property string alpha: downloads + "/alpha.txt"

    FileBrowser {
        id: browser
        anchors.fill: parent
        multiple: true
        previewShown: false
        justNowShown: false
        fileVerbs: ({
            inTrash: false, canOpenInNewWindows: () => false,
            canPaste: () => false, openWith: { ask: () => {} }
        })
        onHomeChanged: Qt.callLater(check.advance)
        onRowsChanged: Qt.callLater(check.advance)
        onFileCountChanged: Qt.callLater(check.advance)
        onChosenFilesChanged: Qt.callLater(check.advance)
        onCursorChanged: Qt.callLater(check.advance)
    }

    function expect(ok: bool, why: string): void {
        if (!ok)
            throw new Error(stage + " — " + why)
    }
    function action(row: var): var {
        return browser.fileMenu.choicesFor(row).find(entry => entry?.[0] === "Show in Folder")
    }
    function shown(path: string): bool {
        expect(browser.folder === downloads && !browser.searching, "the folder should replace search")
        expect(browser.chosen.length === 1 && browser.chosen[0] === path, "wrong choice")
        if (browser.revealing !== "")
            return false
        expect(browser.rowAt(browser.cursor)?.path === path && browser.pickable, "cursor missed the listed row")
        return true
    }
    function showReport(): void {
        const row = browser.rowAt(browser.rows?.indexOf(report) ?? -1)
        if (!row)
            return
        if (stage === "Recents") {
            if (browser.rows.indexOf(alpha) < 0)
                return
            browser.chosen = [report, alpha]
            expect(!action(row), "multiple files offered Show in Folder")
        }
        browser.chosen = [report]
        const show = action(row)
        expect(Boolean(show), "missing Show in Folder")
        stage = stage === "Recents" ? "folder" : "search result"
        show[1]()
        Qt.callLater(advance)
    }
    function advance(): void {
        if (!browser.home)
            return
        try {
            if (stage === "Recents" || stage === "search") {
                showReport()
            } else if (stage === "folder" && shown(report)) {
                expect(!action(browser.rowAt(browser.cursor)), "redundant action in the folder")
                browser.query = "report"
                browser.goTo(downloads)
                expect(browser.searching, "ordinary same-folder navigation cleared search")
                stage = "search"
                Qt.callLater(advance)
            } else if (stage === "search result" && shown(report)) {
                stage = "Go to Path"
                browser.query = "report"
                browser.goToFile(downloads, alpha)
                Qt.callLater(advance)
            } else if (stage === "Go to Path" && shown(alpha)) {
                stage = "open window"
                browser.query = "alpha"
                browser.showChosen([report])
                Qt.callLater(advance)
            } else if (stage === "open window" && shown(report)) {
                stage = "done"
                console.info("Files navigation checks passed")
                Qt.quit()
            }
        } catch (error) {
            console.error(error)
            Qt.exit(1)
        }
    }
}
