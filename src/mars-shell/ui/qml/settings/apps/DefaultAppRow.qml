pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property var role
    required property string kind
    required property string mixedWords
    required property var act

    readonly property string forAll: "*for-all"
    readonly property var apps: role.choices ?? []
    readonly property var currentApp: role.app ?? null
    readonly property string current: currentApp ? currentApp.id : ""
    readonly property var elsewhere: role.elsewhere ?? []
    readonly property bool mixed: elsewhere.length > 0 && current !== "" && !appPick.holding && !spreading.holding
    readonly property var shownApp: appPick.holding ? apps.find(app => app.id === appPick.shown) ?? null : currentApp
    readonly property string appWords: !shownApp ? "No app for this yet" : shownApp.installed === false ? "Not installed" : shownApp.name

    function spread(): void {
        spreading.choose(true, (_, done) => row.act(row.current, done))
    }

    lead: Tokens.glyphApps
    leadSize: Tokens.appRowIcon
    iconNames: shownApp && shownApp.icon ? [shownApp.icon] : null
    sub: mixed ? `${appWords} · ${mixedWords}` : appWords
    value: apps.length === 0 ? "" : shownApp ? "Change" : "Choose"
    enabled: apps.length > 0
    busy: appPick.holding || spreading.holding
    pickOptions: apps.map(app => [app.name, app.id, "", app.icon ? [app.icon] : null])
        .concat(mixed ? [null, [`Use ${currentApp?.name ?? ""} for all ${kind}`, forAll]] : [])
    pickChosen: appPick.shown
    onPickMade: id => id === forAll ? spread() : appPick.choose(id, row.act)

    HeldPick { id: appPick; inEffect: row.current }
    HeldPick { id: spreading; inEffect: row.elsewhere.length === 0 }
}
