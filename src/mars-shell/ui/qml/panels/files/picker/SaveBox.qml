pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: box

    required property var request
    required property FileBrowser browser
    required property bool grown
    signal grownWanted(bool grown)
    signal submitted()

    property string saveFolder: request.folder ?? ""
    property var check: ({})
    property bool checkCurrent: false
    property bool submitWanted: false
    property string refusal: ""
    readonly property string folder: grown && browser.target !== "" ? browser.target : saveFolder
    readonly property string name: field.text.trim()
    readonly property int pathCut: name.lastIndexOf("/")
    readonly property bool typedPath: pathCut >= 0
    readonly property string typedFolder: name.slice(0, pathCut + 1)
    readonly property string typedName: name.slice(pathCut + 1)
    property var typedPlace: null
    property string namedAfter: ""
    readonly property bool writable: check.writable ?? true
    readonly property bool replaces: (check.exists ?? false) && !(check.is_folder ?? false)
    readonly property bool savable: typedPath ? (typedPlace ?? "") !== "" && typedName !== ""
                                              : name !== "" && !check.problem && !(check.is_folder ?? false) && writable
    readonly property real headHeight: column.height + Tokens.pad
    readonly property real compactHeight: folderRow.y + folderRow.height + Tokens.pad
    readonly property string extensionNote: {
        const change = check.extension
        if (!change || change.was === "")
            return ""
        return change.now !== "" ? `Saves as .${change.now} instead of .${change.was}` : `Saves without .${change.was} at the end`
    }
    readonly property string folderNote: {
        if (refusal !== "")
            return refusal
        if (typedPath && typedPlace !== null)
            return typedPlace === "" ? `There's no folder ${typedFolder.replace(/\/+$/, "") || "/"}` : `Saves in “${folderLabel(typedPlace)}”`
        if (typedPath)
            return ""
        if (!writable)
            return browser.cantSaveIn(folder)
        if (check.problem && check.problem !== "empty")
            return browser.nameProblem(check.problem)
        if (check.is_folder)
            return `There's a folder called “${name}” in ${browser.placeName(folder)}`
        return replaces ? `“${name}” is already in ${browser.placeName(folder)}` : ""
    }
    readonly property bool noteQuiet: refusal === "" && (typedPath ? typedPlace !== "" : writable && replaces)
    readonly property string hiddenNote: !typedPath && name.startsWith(".") && name.length > 1 && !check.problem && !replaces
                                         ? "Names starting with a dot are hidden" : ""

    implicitWidth: Tokens.pickerSaveColumn
    implicitHeight: compactHeight

    function keepExtension(): void {
        const change = check.extension
        const stem = change.now !== "" ? name.slice(0, name.length - change.now.length - 1) : name
        field.setText(`${stem}.${change.was}`)
    }
    function recheck(): void {
        refusal = ""
        checkCurrent = false
        submitWanted = false
        typedPlace = null
        if (folder === "")
            return
        if (typedPath) {
            findTypedFolder()
            return
        }
        const asked = { folder: folder, name: name, original: request.name ?? "" }
        Core.call("files.check_name", asked, (ok, reply) => {
            if (asked.name !== box.name || asked.folder !== box.folder)
                return
            box.check = ok ? reply : ({})
            box.checkCurrent = true
            if (box.submitWanted)
                box.submit()
        })
    }
    function findTypedFolder(): void {
        const asked = { name: name, folder: folder }
        const typed = typedFolder.startsWith("/") || typedFolder.startsWith("~/") ? { text: typedFolder } : { under: folder, text: typedFolder }
        Core.call("files.resolve", typed, (ok, reply) => {
            if (asked.name !== box.name || asked.folder !== box.folder)
                return
            box.check = ({})
            box.typedPlace = ok && reply.folder !== null && reply.rest === "" ? reply.folder : ""
            box.checkCurrent = true
            if (box.submitWanted)
                box.submit()
        })
    }
    function moveToTypedFolder(thenSave: bool): void {
        const place = typedPlace
        const rest = typedName
        saveFolder = place
        if (grown)
            browser.goTo(place)
        field.setText(rest)
        focusName()
        submitWanted = thenSave
    }
    function submit(): void {
        submitWanted = !checkCurrent
        if (checkCurrent && typedPath && (typedPlace ?? "") !== "")
            moveToTypedFolder(typedName !== "")
        else if (checkCurrent && savable)
            submitted()
    }
    function folderSections(): list<var> {
        return browser.sections.filter(section => ["recent", "pinned"].indexOf(section.kind) >= 0 && section.places.length > 0)
    }
    function folderLabel(path: string): string {
        const name = browser.placeName(path)
        const listed = folderSections().reduce((all, section) => all.concat(Array.from(section.places)), browser.home ? [browser.home] : [])
        const twin = listed.some(place => place.path !== path && place.name === name)
        return twin ? `${name} — ${Format.baseName(Shell.parentPath(path))}` : name
    }
    function folderChoices(): list<var> {
        const choice = place => [box.folderLabel(place.path), () => box.saveFolder = place.path].concat(place.path === saveFolder ? ["current"] : [])
        const out = []
        for (const section of folderSections())
            out.push([section.title, null, "disabled"], ...section.places.map(choice), null)
        if (browser.home)
            out.push(choice(browser.home))
        out.push(["Another folder…", () => box.grownWanted(true)])
        return out
    }
    function focusName(): void { field.focusField() }

    onNameChanged: recheck()
    onFolderChanged: recheck()
    onGrownChanged: {
        if (grown)
            browser.goTo(saveFolder)
        else if (browser.target !== "")
            saveFolder = browser.target
    }
    Component.onCompleted: {
        field.setText(request.name ?? "")
        recheck()
    }

    Connections {
        target: box.browser
        function onChosenFilesChanged(): void {
            const file = box.browser.chosen.length === 1 ? box.browser.chosenFiles.find(row => row.kind !== "folder") ?? null : null
            if (file && file.path !== box.namedAfter)
                field.setText(file.name)
            box.namedAfter = file?.path ?? ""
        }
        function onActivated(path: string): void {
            field.setText(Format.baseName(path))
            box.submit()
        }
    }

    Column {
        id: column
        width: box.width
        topPadding: Tokens.pad
        spacing: Tokens.fieldGap

        AskingAppLine {
            most: box.width
            name: box.request.app?.name ?? ""
            icon: box.request.app?.icon ?? ""
            title: box.request.title ?? ""
        }
        Row {
            spacing: Tokens.controlGap
            Txt {
                width: Tokens.pickerSaveLabel
                height: field.height
                horizontalAlignment: Text.AlignRight
                verticalAlignment: Text.AlignVCenter
                role: "sub"
                text: "Name"
            }
            Field {
                id: field
                width: box.width - Tokens.pickerSaveLabel - grow.width - 2 * Tokens.controlGap
                onFocusedChanged: if (focused) Qt.callLater(field.selectStem)
                onAccepted: box.submit()
            }
            GlyphButton {
                id: grow
                anchors.verticalCenter: field.verticalCenter
                glyph: box.grown ? Tokens.glyphUp : Tokens.glyphDown
                swap: GlyphSwap { among: [Tokens.glyphUp, Tokens.glyphDown] }
                tip: box.grown ? "Back to the small box" : "Show every folder"
                onClicked: box.grownWanted(!box.grown)
            }
        }
        ActionLine {
            visible: box.extensionNote !== ""
            x: Tokens.pickerSaveLabel + Tokens.controlGap
            width: box.width - x
            text: box.extensionNote
            action: box.extensionNote !== "" ? `Keep .${box.check.extension.was}` : ""
            onActed: box.keepExtension()
        }
        Txt {
            visible: box.folderNote !== ""
            x: Tokens.pickerSaveLabel + Tokens.controlGap
            width: box.width - x
            wrapMode: Text.Wrap
            role: box.noteQuiet ? "sub" : "danger"
            text: box.folderNote
        }
        Txt {
            visible: box.hiddenNote !== "" && box.folderNote === ""
            x: Tokens.pickerSaveLabel + Tokens.controlGap
            width: box.width - x
            wrapMode: Text.Wrap
            role: "sub"
            text: box.hiddenNote
        }
    }

    Fade {
        id: folderRow
        current: !box.grown
        y: column.height
        width: box.width
        height: folderButton.height

        Txt {
            width: Tokens.pickerSaveLabel
            height: folderButton.height
            horizontalAlignment: Text.AlignRight
            verticalAlignment: Text.AlignVCenter
            role: "sub"
            text: "Folder"
        }
        Button {
            id: folderButton
            x: Tokens.pickerSaveLabel + Tokens.controlGap
            most: box.width - x
            glyph: Tokens.glyphFolder
            text: box.folderLabel(box.saveFolder)
            onClicked: box.browser.menu.under(folderButton, box.folderChoices(), "")
        }
    }
}
