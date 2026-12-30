pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: layout

    required property Emoji panel

    function cellFor(kind: string, item: var, byBase: var, kaoNames: var): var {
        if (kind === "emoji") {
            const e = byBase.get(item) ?? { glyph: item, name: "", tones: [] }
            return { kind: "emoji", key: item, text: e.glyph, name: e.name, tones: e.tones ?? [], mix: !!e.mix }
        }
        if (kind === "kao")
            return { kind: "kao", key: item, text: item, name: kaoNames.get(item) ?? "" }
        return { kind: "mix", key: item.path, text: "", name: item.name, partner: item.partner }
    }

    function build(sections: var, byBase: var, kaoNames: var): var {
        const rows = [], cells = [], tops = [0]
        for (const s of sections) {
            if (!s.items || !s.items.length)
                continue
            rows.push({ kind: "header", title: s.title, start: cells.length, cells: [] })
            const perLine = s.kind === "kao" ? layout.panel.kaoCols : layout.panel.cols
            for (let i = 0; i < s.items.length; i += perLine) {
                const line = { kind: s.kind, title: s.title, start: cells.length, cells: [] }
                for (const item of s.items.slice(i, i + perLine)) {
                    const cell = cellFor(s.kind, item, byBase, kaoNames)
                    cell.row = rows.length
                    cell.col = line.cells.length
                    line.cells.push(cell)
                    cells.push(cell)
                }
                rows.push(line)
            }
        }
        for (const row of rows)
            tops.push(tops[tops.length - 1] + layout.panel.lineHeight(row.kind))
        return { rows: rows, cells: cells, tops: tops }
    }
}
