pragma ComponentBehavior: Bound
import QtQuick

UnfoldingRow {
    id: row

    required property SettingsPage page
    readonly property var fonts: fontsTopic.data
    readonly property var pointer: pointerTopic.data
    readonly property var usualFont: catalogTopic.data.text?.[0] ?? null
    readonly property var easyFont: (catalogTopic.data.text ?? []).find(font => font.easy_to_read) ?? null
    readonly property string fontName: fonts.text?.family ?? ""
    readonly property string textChanged: {
        const size = (fonts.size?.steps ?? []).find(step => step.factor === fonts.size.factor)
        return size && size.factor !== 1 ? `${size.name} text` : ""
    }
    readonly property string fontChanged: usualFont && fonts.text && fonts.text.id !== usualFont.id ? fontName : ""
    readonly property string pointerChanged: {
        const size = pointer.in_effect?.size
        return size === undefined || size === pointer.sizes?.default ? "" : `${size} px pointer`
    }

    key: "bigger"
    title: "Bigger text and pointer"
    holds: ["Text size", "Font", "Pointer size", "Shake pointer to find it", "Make everything bigger"]
    changed: [textChanged, fontChanged, pointerChanged]

    Topic { id: fontsTopic; name: "fonts" }
    Topic { id: catalogTopic; name: "fonts.catalog" }
    Topic { id: pointerTopic; name: "pointer" }
    Topic { id: windowsTopic; name: row.detailMade ? "windows" : "" }

    detail: Component {
        Column {
            TextSizeRow {
                nested: true
                visible: steps.length > 0
                page: row.page
                textSize: row.fonts.size
            }
            SettingsRow {
                nested: true
                title: "Font"
                sub: row.easyFont === null ? "" : `${row.easyFont.family} has letters that are hard to mix up`
                subLines: 2
                value: row.fontName
                chevron: true
                clickable: true
                onClicked: row.page.run("settings.open", { page: "fonts", row: row.fontName !== "" ? row.fontName : "Text" }, null)
            }
            PointerSizeRow {
                nested: true
                title: "Pointer size"
                page: row.page
                pointer: row.pointer
            }
            ShakeRow {
                nested: true
                page: row.page
                windows: windowsTopic
            }
            SettingsRow {
                nested: true
                title: "Make everything bigger"
                sub: "On the Arrangement page"
                chevron: true
                clickable: true
                onClicked: row.page.run("settings.open", { page: "arrangement", row: "Size" }, null)
            }
        }
    }
}
