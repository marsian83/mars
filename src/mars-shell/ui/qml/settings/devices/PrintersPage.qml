pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var told: printersTopic.data
    readonly property bool known: !!told.read
    readonly property string unavailable: told.unavailable ?? ""
    readonly property var printers: told.printers ?? []
    readonly property var jobs: told.jobs ?? []
    readonly property var active: printers.find(printer => printer.id === told.active) ?? null
    readonly property string activeId: active?.id ?? ""
    readonly property var others: printers.filter(printer => printer.id !== told.active)
    readonly property var picked: printers.find(printer => printer.id === pickedId) ?? ({})
    readonly property var whys: ({ printing: "", last: "You last printed here", found: "" })
    readonly property alias pageMenu: menu
    property string pickedId

    function openPrinter(id: string): void {
        pickedId = id
        enter("printer")
    }
    function heroWords(): string {
        return [active?.status ?? "", whys[told.why] ?? ""].filter(words => words !== "").join(" · ")
    }
    function askToRemove(printer: var): void {
        removing.askBeforeDestroying(`Remove ${printer.name}?`,
            "You can add it again with its address. You’ll be asked for your password.", "Remove",
            () => Core.call("printers.remove", { printer: printer.id }, (ok, reply) => page.removeAnswered(ok, reply)))
    }
    function removeAnswered(ok: bool, reply: var): void {
        if (ok)
            stepBack()
        else if (reply.code !== "canceled")
            showFailure("printers.remove", Format.failure(reply))
    }

    onPrintersChanged: {
        if (known && pickedId !== "" && !printers.some(printer => printer.id === pickedId))
            showMain()
    }

    Topic { id: printersTopic; name: page.visible ? "printers" : "" }

    listShown: page.known

    aside: [
        Menu { id: menu },
        AddPrinterDialog { id: adding; page: page },
        ConfirmDialog { id: removing }
    ]
    subpages: PrinterPage { page: page }

    EmptyState {
        visible: page.printers.length === 0
        glyph: Tokens.glyphPrinter
        heading: page.unavailable !== "" ? "Printing isn’t available" : "No printers found"
        text: page.unavailable !== "" ? page.unavailable
            : "Turn the printer on and join it to the same network, or plug it in with a USB cable."
        actions: Button {
            visible: page.unavailable === ""
            filled: true
            text: "Add by address…"
            onClicked: adding.ask()
        }
    }
    PrinterHero {
        visible: page.active !== null
        printer: page.active ?? ({})
        words: page.heroWords()
        onOpened: page.openPrinter(page.told.active)
    }
    Gap { visible: page.active !== null }
    Repeater {
        model: page.activeId === "" ? [] : [page.activeId]
        Column {
            width: parent?.width ?? 0
            PrinterJobs {
                page: page
                printer: page.active ?? ({})
            }
            PrinterChoices {
                page: page
                printer: page.active ?? ({})
            }
        }
    }
    Header { text: "Other printers"; visible: page.others.length > 0 }
    SettingsGroup {
        visible: page.others.length > 0
        Repeater {
            model: page.others
            SettingsRow {
                id: row
                required property var modelData
                title: modelData.name
                sub: modelData.status
                subTone: modelData.attention ? "danger" : ""
                leadControl: Component {
                    PrinterPicture {
                        look: row.modelData.look
                        picture: row.modelData.picture ?? ""
                    }
                }
                chevron: true
                clickable: true
                onClicked: page.openPrinter(modelData.id)
            }
        }
    }
    Gap { visible: page.printers.length > 0 }
    SettingsGroup {
        visible: page.printers.length > 0
        SettingsRow {
            title: "Add by address…"
            clickable: true
            onClicked: adding.ask()
        }
    }
}
