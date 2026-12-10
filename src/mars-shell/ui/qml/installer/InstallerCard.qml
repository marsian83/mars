pragma ComponentBehavior: Bound
import QtQuick

Glass {
    id: card
    objectName: "installer.card"

    required property InstallerFlow flow
    readonly property real pageHeight: height - 2 * hairline - footer.height
    readonly property InstallStep shown: (pageStack.currentPage as InstallStepSlot)?.item ?? null
    readonly property bool hello: card.flow.step === "hello"

    width: Tokens.welcomeWidth
    height: Tokens.welcomeHeight
    corner: Tokens.window
    blurred: false
    Accessible.role: Accessible.Dialog
    Accessible.name: InstallerWords.windowTitle

    function settle(): void {
        if (card.shown)
            card.shown.settleFocus()
    }

    onShownChanged: Qt.callLater(card.settle)

    Connections {
        target: card.flow
        function onMoved(to: string, forward: bool): void {
            pageStack.step(to, forward)
        }
    }

    backdrop: [
        Planet {
            anchors.fill: parent
            folder: Catalog.dataFolder + "welcome/"
            live: card.hello
            turning: !Host.softwareRendering && !Tokens.reducedMotion
        }
    ]

    Pages {
        id: pageStack
        width: parent.width
        height: card.pageHeight
        Component.onCompleted: startAt(card.flow.step)

        InstallStepSlot {
            name: "unfinished"
            pageHeight: card.pageHeight
            face: InstallUnfinished { flow: card.flow }
        }
        InstallStepSlot {
            name: "hello"
            pageHeight: card.pageHeight
            face: InstallHello { flow: card.flow }
        }
        InstallStepSlot {
            name: "disk"
            pageHeight: card.pageHeight
            face: InstallDisk { flow: card.flow }
        }
        InstallStepSlot {
            name: "confirm"
            pageHeight: card.pageHeight
            face: InstallConfirm { flow: card.flow }
        }
        InstallStepSlot {
            name: "keyboard"
            pageHeight: card.pageHeight
            face: InstallKeyboard { flow: card.flow }
        }
        InstallStepSlot {
            name: "account"
            pageHeight: card.pageHeight
            face: InstallAccount { flow: card.flow }
        }
        InstallStepSlot {
            name: "passphrase"
            pageHeight: card.pageHeight
            face: InstallPassphrase { flow: card.flow }
        }
        InstallStepSlot {
            name: "recovery"
            pageHeight: card.pageHeight
            face: InstallRecovery { flow: card.flow }
        }
        InstallStepSlot {
            name: "wifi"
            pageHeight: card.pageHeight
            face: InstallWifi { flow: card.flow }
        }
        InstallStepSlot {
            name: "zone"
            pageHeight: card.pageHeight
            face: InstallZone { flow: card.flow }
        }
        InstallStepSlot {
            name: "copilot"
            pageHeight: card.pageHeight
            face: InstallCopilot { flow: card.flow }
        }
        InstallStepSlot {
            name: "look"
            pageHeight: card.pageHeight
            face: InstallLook { flow: card.flow }
        }
        InstallStepSlot {
            name: "review"
            pageHeight: card.pageHeight
            face: InstallReview { flow: card.flow }
        }
        InstallStepSlot {
            name: "finish"
            pageHeight: card.pageHeight
            face: InstallFinish { flow: card.flow }
        }
        InstallStepSlot {
            name: "repair"
            pageHeight: card.pageHeight
            face: InstallRepair { flow: card.flow }
        }
        InstallStepSlot {
            name: "repairUnlock"
            pageHeight: card.pageHeight
            face: InstallRepairUnlock { flow: card.flow }
        }
        InstallStepSlot {
            name: "repairActions"
            pageHeight: card.pageHeight
            face: InstallRepairActions { flow: card.flow }
        }
        InstallStepSlot {
            name: "repairUndo"
            pageHeight: card.pageHeight
            face: InstallRepairUndo { flow: card.flow }
        }
        InstallStepSlot {
            name: "repairReinstall"
            pageHeight: card.pageHeight
            face: InstallRepairReinstall { flow: card.flow }
        }
        InstallStepSlot {
            name: "repairTask"
            pageHeight: card.pageHeight
            face: InstallRepairTask { flow: card.flow }
        }
    }

    StepFooter {
        id: footer
        y: card.height - 2 * card.hairline - height
        inset: Tokens.welcomeInset
        count: card.flow.steps.length - 1 - card.flow.dotOffset
        current: Math.min(card.flow.index - card.flow.dotOffset, count - 1)
        dotted: card.flow.dotted
        lined: !card.hello
        backText: InstallerWords.back
        backShown: card.shown?.backShown ?? false
        nextText: card.shown?.nextText ?? InstallerWords.next
        nextPrimary: card.shown?.nextPrimary ?? true
        nextShown: card.shown?.nextShown ?? false
        nextEnabled: (card.shown?.nextEnabled ?? false) && !(card.shown?.busy ?? true)
        nextTone: card.shown?.nextTone ?? ""
        nextButton.tip: card.shown && !card.shown.nextEnabled ? card.shown.nextWhy : ""
        leading: [
            Button {
                id: languageButton
                visible: card.hello
                glyph: Tokens.glyphLanguage
                text: card.flow.language.name
                tip: InstallerWords.hello.language
                Accessible.name: `${InstallerWords.hello.language}: ${card.flow.language.name}`
                onClicked: card.flow.menu.under(languageButton, card.flow.languages.map(entry => [entry.name, () => card.flow.chooseLanguage(entry.locale),
                                                                                       entry.locale === card.flow.locale ? "checked" : "unchecked"]),
                                                InstallerWords.hello.language)
            }
        ]
        extras: [
            Button {
                id: extraButton
                visible: (card.shown?.extraText ?? "") !== ""
                filled: true
                text: card.shown?.extraText ?? ""
                onClicked: card.shown?.extraClicked(extraButton)
            }
        ]
        onSteppedBack: card.flow.back()
        onContinued: card.shown?.proceed()
        onPicked: index => {
            const at = index + card.flow.dotOffset
            if (card.flow.reachable(at))
                card.flow.go(card.flow.steps[at])
        }
    }
}
