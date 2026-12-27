pragma ComponentBehavior: Bound
import QtQuick

SettingsSubpage {
    id: subpage

    required property TerminalPage page
    readonly property var offered: page.offered
    readonly property var own: offered.own ?? null
    readonly property var sources: ({
        "zsh": "From Oh My Zsh.",
        "fish": "These come with fish.",
        "bash": "bash comes with only its own. We made the others."
    })

    name: "prompt"
    title: "Prompt"

    function ownWords(): string {
        if (own.by === "prompt_command")
            return `Your ${own.file} sets PROMPT_COMMAND, which switches these prompts off`
        return `Your ${own.file} sets its own prompt, so that one is used`
    }

    PageNote {
        visible: subpage.own !== null
        bottomPadding: Tokens.pad
        text: subpage.own ? subpage.ownWords() : ""
    }
    SettingsGroup {
        Repeater {
            model: subpage.page.prompts
            PromptRow {
                required property var modelData
                title: modelData.id
                titleStrong: true
                value: modelData.id === subpage.offered.default ? "Default" : ""
                lines: modelData.lines.slice(modelData.last ?? 0)
                columns: subpage.offered.columns ?? 0
                cursorShape: subpage.page.drawnCursor
                suggestions: subpage.page.drawnSuggestions
                colours: subpage.page.drawnColours
                chosen: modelData.id === subpage.page.shownPromptId
                applying: subpage.page.applying(modelData.id)
                onClicked: subpage.page.pickPrompt(modelData.id)
            }
        }
    }
    PageNote {
        topPadding: Tokens.pad
        text: `${subpage.sources[subpage.page.shell] ?? ""} Open terminals keep their prompt, new ones start with yours.`
    }
    PageNote {
        visible: subpage.page.shell === "bash"
        topPadding: Tokens.pad
        text: "Shows in Ghostty. Other terminals keep bash’s own prompt."
    }
}
