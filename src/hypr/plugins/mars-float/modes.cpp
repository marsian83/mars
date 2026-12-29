#include "modes.hpp"
#include "filled.hpp"
#include "minimize.hpp"
#include "windows.hpp"

namespace mars_float {

    namespace {

        SWorkspaceMode* entryOf(const PHLWORKSPACE& ws) {
            const auto IT = std::ranges::find_if(g_modes, [&](const SWorkspaceMode& e) { return e.workspace == ws; });
            return IT == g_modes.end() ? nullptr : &*IT;
        }

        eMode chosenMode(const PHLWORKSPACE& ws) {
            return g_floating.includes(ws) ? eMode::FLOATING : eMode::TILED;
        }

        void enter(const PHLWORKSPACE& ws) {
            floatInPlace(windowsOn(ws));
            const auto FOCUSED = Desktop::focusState()->window();
            if (FOCUSED && FOCUSED->m_workspace == ws && FOCUSED->isFloating())
                Desktop::windowState()->raise(FOCUSED);
        }

        void leave(const PHLWORKSPACE& ws) {
            restoreMinimizedOn(ws);
            keepFrontOnly(ws);
            for (const auto& w : windowsOn(ws))
                tileAgain(w);
        }

    }

    eMode modeOf(const PHLWORKSPACE& ws) {
        if (const auto* ENTRY = entryOf(ws))
            return ENTRY->mode;
        return chosenMode(ws);
    }

    void transition(const PHLWORKSPACE& ws, eMode wanted) {
        if (!ws)
            return;
        std::erase_if(g_modes, [](const SWorkspaceMode& e) { return e.workspace.expired(); });

        auto*       entry = entryOf(ws);
        const eMode FROM  = entry ? entry->mode : eMode::TILED;
        if (entry)
            entry->mode = wanted;
        else
            g_modes.push_back({.workspace = ws, .mode = wanted});

        if (FROM == wanted)
            return;
        if (wanted == eMode::FLOATING)
            enter(ws);
        else
            leave(ws);
    }

    void followChoice(const PHLWORKSPACE& ws) {
        transition(ws, chosenMode(ws));
    }

    bool onFloatingWorkspace(const PHLWINDOW& w) {
        return w->m_workspace && modeOf(w->m_workspace) == eMode::FLOATING;
    }

    void followChoiceEverywhere() {
        for (const auto& ws : State::Workspace::state()->workspacesCopy())
            followChoice(ws);
    }

    void leaveEverywhere() {
        const auto MODES = g_modes;
        for (const auto& entry : MODES)
            if (const auto WS = entry.workspace.lock(); WS && entry.mode == eMode::FLOATING)
                transition(WS, eMode::TILED);
        g_modes.clear();
    }

    void forgetWorkspace(const PHLWORKSPACEREF& ws) {
        std::erase_if(g_modes, [&](const SWorkspaceMode& e) { return e.workspace.expired() || e.workspace == ws; });
    }

}
