pragma ComponentBehavior: Bound
import QtQuick
import Mars.Calculator

FocusScope {
    id: calculator

    required property CalculatorState saved
    readonly property list<string> angleNames: ["Deg", "Rad", "Grad"]
    readonly property list<string> angleWords: ["Degrees", "Radians", "Gradians"]
    readonly property list<string> formatNames: ["Normal", "Fixed", "Sci", "Eng"]
    readonly property list<string> formatWords: ["Normal", "Fixed", "Scientific", "Engineering"]
    readonly property string answerName: "Ans"
    property string answerSavedAs

    focus: true

    Component.onCompleted: {
        Engine.angle = saved.angle
        Engine.numberFormat = saved.numberFormat
    }

    function setAngle(angle: int): void {
        Engine.angle = angle
        saved.angle = angle
        entry.refresh()
    }
    function setFormat(numberFormat: int): void {
        Engine.numberFormat = numberFormat
        saved.numberFormat = numberFormat
        entry.refresh()
    }
    function setKeypad(scientific: bool): void {
        if (scientific === saved.scientific)
            return
        saved.scientific = scientific
        keyboard.fadeIn()
    }

    function pressed(event: KeyEvent): void {
        keys.light(event.key, event.text)
        if (!(event.modifiers & Qt.ControlModifier) && wordCompletion.steer(event.key)) {
            event.accepted = true
            return
        }
        event.accepted = event.modifiers & Qt.ControlModifier ? controlled(event) : entry.typed(event.key, event.text)
    }
    function controlled(event: KeyEvent): bool {
        if (event.key === Qt.Key_1 || event.key === Qt.Key_2)
            setKeypad(event.key === Qt.Key_2)
        else if (event.key === Qt.Key_V)
            entry.paste(Shell.clipboardText())
        else if (event.key === Qt.Key_C && display.edit.selectedText === "")
            copyResult()
        else
            return false
        return true
    }
    function showHistory(button: Item): void {
        menu.overChoices = historyChoices
        menu.under(button, [], "")
    }
    function copyResult(): void {
        if (entry.clipboardText !== "")
            Core.call("clipboard.copy", { text: entry.clipboardText }, Core.logged("calculator: copy"))
    }

    function offerStore(): void {
        menu.overChoices = storeChoices
        menu.under(keyboard.keyNamed("store") ?? display, [], "")
    }
    function storeAs(name: string): void {
        menu.leave()
        Engine.store(name, entry.valueToStore())
    }
    function saveAnswer(): void {
        answerSavedAs = variableNaming.matrixName
        Engine.store(answerSavedAs, answerName)
    }
    function offerVariableChoices(chip: VariableChip, x: real, y: real): void {
        const name = chip.variableName
        menu.held = chip
        menu.popup(chip, x, y, [[[Tokens.glyphDelete, "Delete"], () => calculator.deleteVariable(name), "danger"]], "")
    }
    function deleteVariable(name: string): void {
        Engine.deleteVariable(name)
        if (name === answerSavedAs)
            answerSavedAs = ""
        entry.refresh()
    }
    function changeMemory(expression: string, adding: bool): void {
        if (adding)
            Engine.addToMemory(expression)
        else
            Engine.subtractFromMemory(expression)
    }
    function stored(name: string): void {
        if (!matrixSheet.isOpen || name !== matrixSheet.saving)
            return
        const fresh = matrixSheet.editing === ""
        matrixSheet.close()
        if (fresh)
            entry.insert(name)
    }
    function storeRefused(name: string, reason: string): void {
        if (matrixSheet.isOpen && name === matrixSheet.saving)
            matrixSheet.refuse(reason)
        else
            entry.showRefusal(reason)
    }

    function settingsChoices(): var {
        return [
            [["", "Angle", angleWords[Engine.angle]],
             ["Angle", angleWords.map((word, angle) => [word, () => calculator.setAngle(angle), angle === Engine.angle ? "current" : ""])]],
            [["", "Number format", formatWords[Engine.numberFormat]],
             ["Number format", formatWords.map((word, format) => [word, () => calculator.setFormat(format), format === Engine.numberFormat ? "current" : ""])]],
            null,
            ["Units", () => browse.show("units")],
            ["Constants", () => browse.show("constants")],
            ["Functions", () => browse.show("functions")],
            null,
            [["", "Clear history", ""], ["Clear all history?", [["Clear history", () => calculations.clear(), "danger"]]]]
        ]
    }

    History {
        id: calculations
        monthFirst: Format.monthFirst
        onInsertAsked: text => entry.insert(text)
    }

    Completion {
        id: wordCompletion
        vocabulary: Engine.vocabulary
        text: display.edit.text
        caret: display.edit.cursorPosition
        active: !entry.committed && display.edit.selectedText === ""
        onChangeAsked: change => display.apply(change)
    }

    Keypad {
        id: keys
        scientific: calculator.saved.scientific
        windowSize: Qt.size(calculator.width, calculator.height)
        doublePressInterval: Application.styleHints.mouseDoubleClickInterval
        onChosen: struck => entry.press(struck)
    }

    Entry {
        id: entry
        text: display.edit.text
        selectionStart: display.edit.selectionStart
        selectionEnd: display.edit.selectionEnd
        live: Engine.live
        monthFirst: Format.monthFirst
        onChangeAsked: change => display.apply(change)
        onEvaluateAsked: expression => Engine.evaluate(expression)
        onCommitAsked: expression => Engine.commit(expression)
        onCancelAsked: Engine.cancel()
        onRefused: display.refuse()
        onLanded: display.settle()
        onStoreAsked: calculator.offerStore()
        onMatrixAsked: matrixSheet.openNew(variableNaming.matrixName)
        onMemoryChangeAsked: (expression, adding) => calculator.changeMemory(expression, adding)
        onGridChanged: calculator.answerSavedAs = ""
    }

    VariableNaming {
        id: variableNaming
        freeLetters: Engine.freeLetters
        variableNames: Engine.variables.names
    }

    Connections {
        target: Clock
        function onDayChanged(): void { calculations.followToday() }
    }

    Connections {
        target: DesktopApplication
        function onActionActivated(action: string, parameter: string): void {
            if (action === "open-expression")
                entry.open(parameter)
        }
    }

    Connections {
        target: Engine
        function onCommitted(reply: answer): void {
            entry.answered(reply)
            calculations.record(reply)
        }
        function onCommitRenewed(reply: answer): void { entry.renewed(reply) }
        function onStored(name: string): void { calculator.stored(name) }
        function onStoreFailed(name: string, reason: string): void { calculator.storeRefused(name, reason) }
        function onDeleteFailed(reason: string): void { entry.showRefusal(reason) }
    }

    CalculatorHeader {
        id: header
        width: calculator.width
        scientific: calculator.saved.scientific
        historyButton: !keyboard.historyBeside
        onKeypadPicked: scientific => calculator.setKeypad(scientific)
        onSettingsAsked: button => menu.under(button, calculator.settingsChoices(), "")
        onHistoryAsked: button => calculator.showHistory(button)
    }

    CalculatorDisplay {
        id: display
        y: header.height
        width: calculator.width
        focus: true
        wraps: keys.arrangement === Keypad.Stacked
        angleName: calculator.angleNames[Engine.angle]
        formatName: calculator.formatNames[Engine.numberFormat]
        memory: Engine.memory
        dimmed: entry.committed
        live: !entry.committed
        lead: entry.lead
        other: entry.other
        full: entry.full
        error: entry.error
        note: entry.ratesNote
        echo: entry.echo
        onAngleCycled: calculator.setAngle((Engine.angle + 1) % calculator.angleNames.length)
        onFormatCycled: calculator.setFormat((Engine.numberFormat + 1) % calculator.formatNames.length)
        grid: entry.grid
        saveName: entry.committed && calculator.answerSavedAs === "" ? variableNaming.matrixName : ""
        onSaveAsked: calculator.saveAnswer()
        onVariableInserted: name => entry.insert(name)
        onMatrixPicked: (name, rows, columns, cells) => matrixSheet.openFor(name, rows, columns, cells)
        onVariableMenuAsked: (chip, x, y) => calculator.offerVariableChoices(chip, x, y)
        onMemoryPicked: entry.insert("M")
        onSwapAsked: entry.exactLeads = !entry.exactLeads
        onBackAsked: entry.backspace()
        onKeyPressed: event => calculator.pressed(event)
        onKeyReleased: event => keys.unlight(event.key, event.text)
    }

    KeyBoard {
        id: keyboard
        x: Tokens.pad
        y: display.y + display.height
        width: calculator.width - 2 * Tokens.pad
        height: calculator.height - y - Tokens.pad
        keypad: keys
        history: calculations
    }

    WordSuggestions {
        x: Tokens.pad
        y: display.y + display.height
        z: 1
        width: calculator.width - 2 * Tokens.pad
        completion: wordCompletion
    }

    Menu { id: menu }

    Component {
        id: historyChoices
        HistoryList {
            width: Tokens.calculatorHistoryPopWidth
            height: Math.min(implicitHeight, Tokens.calculatorHistoryPopMost)
            history: calculations
            onPicked: menu.leave()
        }
    }

    BrowseSheet {
        id: browse
        room: calculator.width
        roomHeight: calculator.height
        onInsertAsked: text => entry.insert(text)
    }

    Component {
        id: storeChoices
        StoreChoices {
            value: display.edit.selectedText !== "" ? display.edit.selectedText : entry.lead
            naming: variableNaming
            onChosen: name => calculator.storeAs(name)
        }
    }

    MatrixSheet {
        id: matrixSheet
        room: calculator.width
        onSaveAsked: (name, expression) => Engine.store(name, expression)
        onInsertAsked: name => {
            matrixSheet.close()
            entry.insert(name)
        }
    }
}
