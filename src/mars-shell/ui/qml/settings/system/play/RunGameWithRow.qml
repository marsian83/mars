pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property PictureRows rows
    readonly property var game: rows.game

    nested: rows.nested
    nestedInset: rows.nestedInset
    title: "Run with"
    sub: restarting.shown ? "Restarting Steam"
       : game?.pinned !== null ? "Only for this game"
       : rows.onLinux ? "Made for Linux, so it needs no Proton" : "Same as every game"
    busy: restarting.shown
    value: rows.facts.toolName(rows.tool)
    pickMenu: rows.menu
    pickOptions: game === null ? [] : rows.facts.toolsFor(game)
    pickChosen: game?.pinned ?? null
    onPickMade: tool => rows.changes.runWith(game, tool, () => {})

    Pending { id: restarting; active: row.rows.changes.restartsFor(row.game, "run_with") }
}
