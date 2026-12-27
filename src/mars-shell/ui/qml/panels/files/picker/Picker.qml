pragma ComponentBehavior: Bound
import QtQuick

AppWindow {
    id: picker
    appId: "com.marslinux.picker"

    readonly property string mappedTitle: "File Picker"
    property var request: ({})
    readonly property bool isOpen: shown
    readonly property string mode: request.mode ?? "open"
    readonly property bool saving: mode === "save"
    readonly property bool savingMany: mode === "save_many"
    readonly property bool choosingFolder: mode === "folder" || mode === "save_many"
    property bool grown: true
    property bool folding: false
    property bool titled: false
    readonly property var filters: request.filters ?? []
    property int filterIndex: 0
    readonly property var appChoices: request.choices ?? []
    property var choiceValues: ({})
    readonly property var room: Tokens.shadowRoom
    readonly property real browserWidth: width - 2 * room[0]
    readonly property real browserHeight: height - room[1] - room[2]
    readonly property SaveBox saveBox: saveLoader.item as SaveBox
    readonly property bool answered: prompts.ready && request.id !== undefined && !prompts.list.some(row => row.id === picker.request.id)
    readonly property string acceptWord: request.accept ?? ""
    readonly property list<string> choice: chosenPaths()
    readonly property string savedTo: saving ? `${choice[0] ?? ""}\n${saveBox?.name ?? ""}` : savingMany ? choice[0] ?? "" : ""
    readonly property bool filesPickable: fileBrowser.pickable && !fileBrowser.chosenFiles.some(row => fileBrowser.opensAsFolder(row))
    readonly property var folderToOpen: !saving && !choosingFolder && fileBrowser.chosen.length === 1 && fileBrowser.chosenFiles.length === 1
                                        && fileBrowser.opensAsFolder(fileBrowser.chosenFiles[0]) ? fileBrowser.chosenFiles[0] : null
    readonly property bool acceptable: saving ? (saveBox?.savable ?? false)
                                     : choosingFolder ? choice.length === 1 && choice[0] !== "" && (fileBrowser.chosen.length === 0 || fileBrowser.pickable)
                                     : filesPickable || folderToOpen !== null
    readonly property string acceptText: {
        if (saving)
            return acceptWord
        if (choosingFolder)
            return choice[0] ? `${acceptWord} “${Format.baseName(choice[0])}”` : acceptWord
        return fileBrowser.chosen.length > 1 ? `${acceptWord} ${fileBrowser.chosen.length} files` : acceptWord
    }
    signal gone()

    name: "picker"
    title: mappedTitle
    cardOnly: true
    onShownChanged: {
        if (shown)
            return
        if (!answered)
            cancel()
        gone()
    }
    onAnsweredChanged: if (answered && shown) close()
    onSavedToChanged: pickerFooter.confirm.withdraw()
    onActiveChanged: {
        if (!active || titled)
            return
        titled = true
        title = request.title || mappedTitle
    }

    function open(a: var): void {
        if (shown) {
            raise()
            return
        }
        request = a[0]
        grown = !saving
        filterIndex = request.filter ?? 0
        choiceValues = appChoices.reduce((values, choice) => (values[choice.id] = choice.value, values), {})
        startClean()
        fitToFocusedOutput(Qt.size(request.width ?? Tokens.pickerFirst.width, request.height ?? Tokens.pickerFirst.height),
                           Tokens.pickerMin, Tokens.pickerMostOfOutput, Qt.size(2 * room[0], room[1] + room[2]))
        shown = true
        Shell.setShown(name, true)
    }
    function startClean(): void {
        pickerFooter.confirm.forget()
        forever.forget()
        toast.forget()
        fileBrowser.notice = ""
        fileBrowser.history.startOver()
    }
    function fold(wanted: bool): void {
        if (wanted === grown)
            return
        folding = true
        grown = wanted
        folding = card.resizing
    }
    function chosenPaths(): list<string> {
        if (saving)
            return saveBox ? [saveBox.folder] : []
        if (!choosingFolder)
            return fileBrowser.chosen
        const rows = fileBrowser.chosenFiles
        return [rows.length === 1 && rows[0].kind === "folder" ? rows[0].path : fileBrowser.folder]
    }
    function endedIn(): var {
        const folder = saving && saveBox ? saveBox.folder : fileBrowser.target
        const ending = { id: request.id, width: browserWidth, height: browserHeight }
        if (folder !== "")
            ending.folder = folder
        return ending
    }
    function answerArgs(paths: list<string>): var {
        const reply = Object.assign(endedIn(), { paths: paths })
        if (filters.length > 0)
            reply.filter = filterIndex
        if (appChoices.length > 0)
            reply.choices = appChoices.map(choice => [choice.id, choiceValues[choice.id]])
        return reply
    }
    function answer(paths: list<string>): void {
        fileBrowser.notice = ""
        Core.call("prompt.answer", answerArgs(paths), (ok, refusal) => {
            if (!ok)
                picker.showRefusal(picker.answerRefusal(refusal))
        })
    }
    function save(paths: list<string>, replace: bool): void {
        const target = savedTo
        const reply = Object.assign(answerArgs(paths), { replace: replace })
        if (saving)
            reply.name = saveBox.name
        Core.call("prompt.answer", reply, (ok, refusal) => {
            if (ok || picker.savedTo !== target)
                return
            if (refusal.code === "exists")
                picker.askReplace(paths, refusal.detail.names)
            else
                picker.showRefusal(picker.answerRefusal(refusal))
        })
    }
    function answerRefusal(refusal: var): string {
        const named = `“${Format.baseName(refusal.detail?.path ?? "")}”`
        const names = refusal.detail?.names ?? []
        const folders = names.length > 1 ? `“${names[0]}” and ${names.length - 1} more are folders` : `“${names[0]}” is a folder`
        const words = {
            missing: () => `${named} isn't there any more`,
            is_folder: () => `${named} is a folder. Open it to choose what's inside.`,
            not_folder: () => `${named} isn't a folder`,
            filtered: () => `${named} isn't a kind of file this app can open`,
            one_only: () => "Choose just one item here",
            read_only: () => fileBrowser.cantSaveIn(refusal.detail?.path ?? ""),
            name_problem: () => fileBrowser.nameProblem(refusal.detail?.problem ?? ""),
            folder_clash: () => `${folders} here, so ${names.length > 1 ? "they" : "it"} can't be replaced`,
            timeout: () => "That place didn't answer in time. Try again."
        }[refusal.code]
        return words ? words() : refusal.msg ?? refusal.code ?? ""
    }
    function showRefusal(words: string): void {
        if (saveBox)
            saveBox.refusal = words
        else
            fileBrowser.notice = words
    }
    function saveOrAsk(): void {
        if (saveBox.replaces)
            askReplace(choice, [saveBox.name])
        else
            save(choice, false)
    }
    function askReplace(paths: list<string>, names: list<string>): void {
        const folder = paths[0]
        const named = names.length > 1 ? `“${names[0]}” and ${names.length - 1} more already exist` : `“${names[0]}” already exists`
        pickerFooter.confirm.ask(`${named} in ${fileBrowser.placeName(folder)}. Replace ${names.length > 1 ? "them" : "it"}?`, "Replace",
                                 () => picker.save(paths, true), () => picker.saving ? picker.saveBox?.focusName() : fileBrowser.focusList())
    }
    function askToDelete(paths: list<string>): void {
        if (paths.length > 0)
            foreverAsk.askToSkipTrash(paths.length, Format.baseName(paths[0]),
                                     () => fileBrowser.run("fileops.delete", { paths: paths, window: fileBrowser.windowToken }, started => {
                                         fileBrowser.letGo(paths)
                                         forever.followDeleting(started.job)
                                     }))
    }
    function tellTrouble(row: var): void {
        const trouble = forever.ends.trouble(row, "")
        if (trouble)
            fileBrowser.notice = trouble
    }
    function accept(): void {
        if (saving)
            saveBox?.submit()
        else if (folderToOpen)
            fileBrowser.goTo(folderToOpen.path)
        else if (acceptable && savingMany)
            save(choice, false)
        else if (acceptable)
            answer(choice)
    }
    function cancel(): void { Core.call("prompt.cancel", endedIn(), Core.logged("picker: cancel")) }
    function stepBack(): void {
        if (pickerFooter.confirming)
            pickerFooter.confirm.answer(false)
        else
            cancel()
    }
    function chooseActivated(path: string): void {
        if (saving)
            return
        answer(fileBrowser.multiple && filesPickable && fileBrowser.chosen.indexOf(path) >= 0 ? fileBrowser.chosen : [path])
    }
    function takeDrop(drop: var): void {
        if (drop.source?.browser === fileBrowser)
            return
        const paths = drop.urls.map(url => Shell.localPath(url)).filter(path => path !== "")
        if (paths.length > 0)
            answer(fileBrowser.multiple ? paths : paths.slice(0, 1))
    }

    Topic { id: prompts; name: "prompts" }

    Glass {
        id: card
        x: (picker.width - width) / 2
        y: picker.room[1]
        width: picker.grown ? picker.browserWidth : Tokens.pickerSaveBox
        height: picker.grown ? picker.browserHeight : (picker.saveBox?.compactHeight ?? 0) + pickerFooter.height + 2 * hairline
        fitsContent: picker.folding
        onSettled: picker.folding = false
        holdAt: Qt.point(0.5, 0)
        fitFeel: picker.grown ? Tokens.springy(Feels.fit) : Feels.leave

        FocusScope {
            id: content
            x: (card.width - picker.browserWidth) / 2
            width: picker.browserWidth - 2 * card.hairline
            height: picker.browserHeight - 2 * card.hairline
            focus: true
            Keys.onEscapePressed: picker.stepBack()

            DragHandler {
                target: null
                onActiveChanged: if (active) picker.window.startSystemMove()
            }
            DropArea {
                anchors.fill: parent
                enabled: picker.mode === "open"
                onDropped: drop => picker.takeDrop(drop)
            }

            Loader {
                id: saveLoader
                active: picker.saving
                x: (content.width - Tokens.pickerSaveColumn) / 2
                width: Tokens.pickerSaveColumn
                focus: picker.saving
                sourceComponent: SaveBox {
                    request: picker.request
                    browser: fileBrowser
                    grown: picker.grown
                    onGrownWanted: wanted => picker.fold(wanted)
                    onSubmitted: picker.saveOrAsk()
                    Component.onCompleted: focusName()
                }
            }

            Fade {
                id: shownBrowser
                current: picker.grown
                resizesCard: true
                y: picker.saving ? (picker.saveBox?.headHeight ?? 0) : 0
                width: content.width
                height: content.height - y - pickerFooter.height

                FileBrowser {
                    id: fileBrowser
                    anchors.fill: parent
                    focus: !picker.saving
                    mode: picker.mode
                    filter: picker.filters.length > 0 ? `${picker.request.id}.${picker.filterIndex}` : picker.choosingFolder ? "folders" : "all"
                    folder: picker.request.folder ?? ""
                    multiple: picker.request.multiple ?? false
                    lifts: true
                    asker: picker.saving ? ({}) : { name: picker.request.app?.name ?? "", icon: picker.request.app?.icon ?? "", title: picker.request.title ?? "" }
                    order: picker.request.order ?? "name"
                    hiddenShown: picker.request.hidden ?? false
                    onActivated: path => picker.chooseActivated(path)
                    onAcceptAsked: if (!pickerFooter.confirming) picker.accept()
                    windowToken: `picker-${picker.request.id}`
                    onTrashStarted: (job, paths) => {
                        toast.follow(job, paths)
                        forever.follow(job)
                    }
                    onAskedToDelete: paths => picker.askToDelete(paths)
                }
                TrashToast {
                    id: toast
                    browser: fileBrowser
                    anchors.horizontalCenter: parent.horizontalCenter
                    anchors.bottom: parent.bottom
                    anchors.bottomMargin: Tokens.pad
                }
            }

            ForeverOffer {
                id: forever
                browser: fileBrowser
                window: fileBrowser.windowToken
                asking: foreverAsk
                onDeleted: row => picker.tellTrouble(row)
            }
            DeleteForever {
                id: foreverAsk
                confirm: pickerFooter.confirm
            }
            PickerFooter {
                id: pickerFooter
                browser: fileBrowser
                acceptText: picker.acceptText
                acceptable: picker.acceptable
                filters: picker.filters
                filterIndex: picker.filterIndex
                choices: picker.appChoices
                choiceValues: picker.choiceValues
                width: card.shownWidth - 2 * card.hairline
                x: (content.width - width) / 2
                y: card.shownHeight - 2 * card.hairline - height
                onAccepted: picker.accept()
                onCancelled: picker.cancel()
                onFilterChosen: index => picker.filterIndex = index
                onChoiceMade: (id, value) => picker.choiceValues = Object.assign({}, picker.choiceValues, { [id]: value })
            }

            ResizeGrip {
                visible: picker.grown && !card.resizing
                x: content.width - width - Tokens.relatedGap
                y: content.height - height - Tokens.relatedGap
            }
        }
    }
}
