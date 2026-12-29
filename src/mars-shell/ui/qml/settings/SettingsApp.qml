pragma ComponentBehavior: Bound
import QtQuick

AppWindow {
    id: app
    name: "settings"
    title: "Settings"
    incubatesInFrames: true
    onClosed: Qt.quit()
    Component.onCompleted: {
        fitToFocusedOutput(Qt.size(Tokens.settingsWidth, Tokens.settingsHeight), Tokens.settingsMin,
                           Tokens.settingsMostOfOutput, Qt.size(0, 0))
        shown = true
    }

    property string current: "theme"

    Loader {
        active: Shell.dev
        sourceComponent: AppHands { surface: app.contentItem }
    }
    property SettingsPage shownPage: null
    property bool saving: false
    property real pageOpens: 0
    property string pageSession: ""
    property string wantedRow: ""
    property string wantedApp: ""
    readonly property bool trying: themeTopic.data.trying === true
    readonly property var sections: [
        { key: "theme", name: "Theme", glyph: Tokens.glyphPalette, heading: "Look & Feel", page: themePage },
        { key: "fonts", name: "Fonts", glyph: Tokens.glyphFont, heading: "Look & Feel", page: fontsPage },
        { key: "pointer", name: "Pointer", glyph: Tokens.glyphPointer, heading: "Look & Feel", page: pointerPage },
        { key: "sounds", name: "Sounds", glyph: Tokens.glyphSound, heading: "Look & Feel", page: soundsPage },
        { key: "terminal", name: "Terminal", glyph: Tokens.glyphPrompt, heading: "Look & Feel", page: terminalPage },
        { key: "windows", name: "Windows", glyph: Tokens.glyphWindows, heading: "Desktop", page: windowsPage },
        { key: "bar", name: "Bar & Panels", glyph: Tokens.glyphBar, heading: "Desktop", page: barPage },
        { key: "notifications", name: "Notifications", glyph: Tokens.glyphBell, heading: "Desktop", page: notificationsPage },
        { key: "shortcuts", name: "Shortcuts", glyph: Tokens.glyphKeyboard, heading: "Desktop", page: shortcutsPage },
        { key: "arrangement", name: "Arrangement", glyph: Tokens.glyphArrangement, heading: "Devices", page: arrangementPage },
        { key: "camera", name: "Camera", glyph: Tokens.glyphCamera, heading: "Devices", page: cameraPage },
        { key: "phones", name: "Phones & Tablets", glyph: Tokens.glyphPhones, heading: "Devices", page: phonesPage },
        { key: "printers", name: "Printers", glyph: Tokens.glyphPrinter, heading: "Devices", page: printersPage },
        { key: "input", name: "Keyboard & Mouse", glyph: Tokens.glyphMouse, heading: "Devices", page: keyboardPage },
        { key: "drivers", name: "Drivers", glyph: Tokens.glyphChip, heading: "Devices", page: driversPage },
        { key: "apps", name: "All Apps", glyph: Tokens.glyphApps, heading: "Apps", page: appsPage },
        { key: "game", name: "Games", glyph: Tokens.glyphGame, heading: "Apps", page: gamePage },
        { key: "extensions", name: "Extensions", glyph: Tokens.glyphExtensions, heading: "Apps", page: extensionsPage },
        { key: "lock", name: "Lock & Sleep", glyph: Tokens.glyphLocked, heading: "Security", page: lockPage },
        { key: "fingerprint", name: "Fingerprint", glyph: Tokens.glyphFingerprint, heading: "Security", needs: "fingerprint.reader", page: fingerprintPage },
        { key: "users", name: "Users", glyph: Tokens.glyphAccounts, heading: "Security", page: usersPage },
        { key: "firewall", name: "Firewall", glyph: Tokens.glyphFirewall, heading: "Security", page: firewallPage },
        { key: "secureboot", name: "Secure Boot", glyph: Tokens.glyphSecureBoot, heading: "Security", needs: "secureboot", page: secureBootPage },
        { key: "activity", name: "Activity", glyph: Tokens.glyphActivity, heading: "System", page: activityPage },
        { key: "storage", name: "Storage", glyph: Tokens.glyphStorage, heading: "System", page: storagePage },
        { key: "region", name: "Date & Language", glyph: Tokens.glyphEarth, heading: "System", page: regionPage },
        { key: "accessibility", name: "Accessibility", glyph: Tokens.glyphAccessibility, heading: "System", page: accessibilityPage },
        { key: "about", name: "About", glyph: Tokens.glyphInfo, heading: "System", page: aboutPage },
        { key: "commands", name: "Commands", glyph: Tokens.glyphTerminal, heading: "Learn", page: commandsPage }
    ]
    readonly property var needsMet: ({
        [readerTopic.name]: readerTopic.data.listed === true,
        [secureBootTopic.name]: secureBootTopic.data.listed === true
    })
    readonly property var listedKeys: sections.filter(section => !section.needs || app.needsMet[section.needs] || section.key === app.current).map(section => section.key)
    readonly property var schemes: schemesTopic.data.schemes ?? []
    readonly property string schemeId: themeTopic.data.scheme ?? ""
    readonly property var scheme: schemes.find(entry => entry.id === schemeId) ?? null

    function save(): void {
        saving = true
        shownPage.run("settings.save", {}, () => app.saving = false)
    }
    function backOut(): void {
        if (shownPage && shownPage.stepBack())
            return
        if (trying)
            revert()
        else
            Qt.quit()
    }
    function revert(): void {
        shownPage.run("settings.revert", {}, null)
    }
    function show(key: string, rowTitle: string, appId: string): void {
        open(key)
        wantedRow = rowTitle
        wantedApp = appId
        Qt.callLater(app.revealWantedRow)
    }
    function revealWantedRow(): void {
        const apps = shownPage as AppsPage
        if (apps && wantedApp !== "")
            apps.showApp(wantedApp, wantedRow)
        else if (shownPage && wantedRow !== "")
            shownPage.reveal(wantedRow)
        wantedRow = ""
        wantedApp = ""
    }
    function open(key: string): void {
        if (key === current)
            return
        if (trying)
            revert()
        const carriesKeys = shownPage?.byKeys && shownPage.activeFocus
        current = key
        if (carriesKeys)
            Qt.callLater(app.landKeys)
    }

    function landKeys(): void {
        revealWantedRow()
        shownPage?.landKeys()
    }

    Topic { id: themeTopic; name: "theme" }
    Topic { id: schemesTopic; name: "theme.schemes" }
    Topic { id: readerTopic; name: "fingerprint.reader" }
    Topic { id: secureBootTopic; name: "secureboot" }
    Topic {
        name: "settings.page"
        onChanged: {
            const opens = data.opens ?? 0
            if (opens === app.pageOpens && Core.session === app.pageSession)
                return
            app.pageOpens = opens
            app.pageSession = Core.session
            const key = data.page ?? ""
            if (app.sections.some(section => section.key === key))
                app.show(key, data.row ?? "", data.app ?? "")
        }
    }
    Topic {
        name: "settings.events"
        onEvent: name => {
            if (name === "settings.raise")
                app.raise()
            else if (name === "settings.close")
                Qt.quit()
        }
    }

    Component {
        id: themePage
        ThemePage {
            theme: themeTopic.data
            trying: app.trying
            schemes: app.schemes
            schemeId: app.schemeId
            scheme: app.scheme
            recolourCollections: schemesTopic.data.recolour ?? []
        }
    }

    Component {
        id: fontsPage
        FontsPage {}
    }

    Component {
        id: aboutPage
        AboutPage {}
    }

    Component {
        id: soundsPage
        SoundsPage {}
    }

    Component {
        id: pointerPage
        PointerPage {}
    }

    Component {
        id: windowsPage
        WindowsPage {}
    }

    Component {
        id: barPage
        BarPage {}
    }
    Component {
        id: appsPage
        AppsPage {}
    }

    Component {
        id: terminalPage
        TerminalPage {}
    }

    Component {
        id: cameraPage
        CameraPage {}
    }

    Component {
        id: arrangementPage
        ArrangementPage {}
    }

    Component {
        id: phonesPage
        PhonesPage {}
    }

    Component {
        id: printersPage
        PrintersPage {}
    }

    Component {
        id: keyboardPage
        KeyboardPage {}
    }

    Component {
        id: fingerprintPage
        FingerprintPage {}
    }

    Component {
        id: driversPage
        DriversPage {}
    }

    Component {
        id: accessibilityPage
        AccessibilityPage {}
    }

    Component {
        id: activityPage
        ActivityPage {}
    }

    Component {
        id: storagePage
        StoragePage {}
    }

    Component {
        id: extensionsPage
        ExtensionsPage {}
    }

    Component {
        id: gamePage
        GamePage {}
    }

    Component {
        id: lockPage
        LockPage {}
    }

    Component {
        id: regionPage
        RegionPage {}
    }
    Component {
        id: usersPage
        UsersPage {}
    }

    Component {
        id: notificationsPage
        NotificationsPage {}
    }

    Component {
        id: shortcutsPage
        ShortcutsPage {}
    }

    Component {
        id: firewallPage
        FirewallPage {}
    }

    Component {
        id: secureBootPage
        SecureBootPage {}
    }

    Component {
        id: commandsPage
        CommandsPage {}
    }

    FocusScope {
        objectName: "settings.app"
        width: app.width
        height: app.height
        focus: true
        Keys.onEscapePressed: app.backOut()
        Keys.onPressed: event => {
            if (event.key === Qt.Key_F && (event.modifiers & Qt.ControlModifier)) {
                side.focusSearch()
                event.accepted = true
            }
        }

        SettingsSide {
            id: side
            width: Tokens.settingsSide
            height: parent.height
            sections: app.sections
            listed: app.listedKeys
            current: app.current
            schemeName: app.scheme ? app.scheme.name : ""
            lively: app.active
            onPicked: key => app.open(key)
            onPickedRow: (key, rowTitle) => app.show(key, rowTitle, "")
        }

        Item {
            x: side.width
            width: parent.width - x
            height: parent.height
            Repeater {
                model: app.sections
                Fade {
                    id: section
                    required property var modelData
                    property bool visited: false
                    readonly property SettingsPage page: pageLoader.item as SettingsPage
                    current: modelData.key === app.current
                    onCurrentChanged: {
                        if (current && page)
                            page.showMain()
                        visited = visited || current
                        shown()
                    }
                    onPageChanged: shown()
                    function shown(): void {
                        if (current && page)
                            app.shownPage = page
                    }
                    Component.onCompleted: visited = current
                    anchors.fill: parent
                    Binding {
                        target: section.page
                        property: "saveBarShown"
                        value: app.trying
                        when: section.page !== null
                    }
                    Binding {
                        target: section.page
                        property: "fadedIn"
                        value: section.opacity === 1
                        when: section.page !== null
                    }
                    Loader {
                        id: pageLoader
                        anchors.fill: parent
                        active: section.visited
                        sourceComponent: section.modelData.page
                        onLoaded: {
                            const titled = item as SettingsPage
                            if (titled) {
                                titled.title = section.modelData.name
                                titled.glyph = section.modelData.glyph
                            }
                        }
                    }
                }
            }
            SaveBar {
                z: 1
                x: (parent.width - width) / 2
                y: parent.height - height - Tokens.saveBarBelow
                shown: app.trying
                busy: app.saving
                onSaved: app.save()
                onCancelled: app.revert()
            }
        }
    }
}
