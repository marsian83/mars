#include "chooser.hpp"
#include "halves.hpp"
#include "keys.hpp"
#include "minimize.hpp"
#include "modes.hpp"
#include "outline.hpp"

#include <hyprland/src/managers/input/InputManager.hpp>

#include <chrono>

namespace mars_float::chooser {

    namespace {

        using outline::eWhich;
        using keys::modifierOf;
        using keys::symbolOf;

        constexpr auto                LOOK_EVERY = std::chrono::milliseconds(1000);
        constexpr Input::ModifierMask MODIFIERS  = Input::HL_MODIFIER_SHIFT | Input::HL_MODIFIER_CTRL | Input::HL_MODIFIER_ALT | Input::HL_MODIFIER_META;

        struct SChoosing {
            PHLWINDOWREF              window;
            PHLWORKSPACEREF           workspace;
            SChoice                   choice;
            Input::ModifierMask       held = Input::HL_MODIFIER_NONE;
            std::vector<PHLWINDOWREF> others;
            size_t                    picked = 0; // 0 for nobody, else a place in `others` from 1
        };

        std::optional<SChoosing> g_choosing;
        std::vector<uint32_t>    g_taken;
        bool                     g_strayKey = false;
        SP<CEventLoopTimer>      g_strayTimer;
        SP<CEventLoopTimer>      g_heldTimer;

        Input::ModifierMask heldNow() {
            return g_pInputManager->getModsFromAllKBs() & MODIFIERS;
        }

        bool canChoose(const PHLWINDOW& w) {
            return w && w->mapped() && w->isFloating() && !w->isHidden() && !isMinimized(w) && !isPinned(w) && onFloatingWorkspace(w) && w->layoutTarget() &&
                !isFullscreen(w, Fullscreen::FSMODE_FULLSCREEN) && w->m_workspace->space();
        }

        std::vector<PHLWINDOWREF> othersThan(const PHLWINDOW& w) {
            std::vector<PHLWINDOWREF> found;
            for (const auto& ref : Desktop::History::windowTracker()->historyForWorkspace(w->m_workspace) | std::views::reverse)
                if (const auto OTHER = ref.lock(); OTHER != w && canChoose(OTHER))
                    found.push_back(ref);
            return found;
        }

        Wish wishNow(const PHLWINDOW& w) {
            if (isFullscreen(w))
                return SWhole{};
            const auto PART = halves::partOf(w);
            return PART ? Wish{*PART} : Wish{SOwnPlace{}};
        }

        PHLWINDOW pickedNeighbour() {
            return isHalf(g_choosing->choice.wish) && g_choosing->picked > 0 ? g_choosing->others[g_choosing->picked - 1].lock() : nullptr;
        }

        SPart neighbourPart(const Wish& half) {
            return {.side = opposite(std::get<SPart>(half).side)};
        }

        CBox boxOfWish(const PHLWINDOW& w, const SChoice& choice) {
            if (const auto* PART = std::get_if<SPart>(&choice.wish))
                return halves::boxFor(w, w->m_workspace, *PART, choice.split);
            if (std::holds_alternative<SWhole>(choice.wish))
                return w->m_workspace->space()->workArea(true);
            return halves::outerOf(w, halves::homeOf(w).value_or(isFullscreen(w) ? w->layoutTarget()->position() : goalBox(w)));
        }

        // The neighbour's outline comes out of the line between the two.
        CBox seamOf(const CBox& box, const SPart& part) {
            constexpr double THIN = 8;
            return {part.side == eSide::LEFT ? box.x + box.w - THIN : box.x, box.y, THIN, box.h};
        }

        std::string titleOf(const PHLWINDOW& w) {
            const auto& TITLE = w->metadata().title();
            return TITLE.empty() ? w->metadata().appID() : TITLE;
        }

        void show(const PHLWINDOW& w) {
            const auto MONITOR = w->m_workspace->m_monitor.lock();
            if (!MONITOR)
                return;
            const auto PLACE = [&](const PHLWINDOW& like, const CBox& box) { return outline::placeLike(like, MONITOR, box); };
            if (!outline::shown(eWhich::WINDOW))
                outline::startFrom(eWhich::WINDOW, PLACE(w, halves::outerOf(w, w->geometricBox(Desktop::View::IGeometric::GEOMETRIC_CURRENT))));
            outline::moveTo(eWhich::WINDOW, PLACE(w, boxOfWish(w, g_choosing->choice)));

            const auto NEIGHBOUR = pickedNeighbour();
            outline::name(eWhich::WINDOW, NEIGHBOUR ? titleOf(w) : "");
            if (!NEIGHBOUR) {
                outline::hide(eWhich::NEIGHBOUR);
                return;
            }
            const auto PART = neighbourPart(g_choosing->choice.wish);
            const CBox BOX  = halves::boxFor(NEIGHBOUR, w->m_workspace, PART, g_choosing->choice.split);
            if (!outline::shown(eWhich::NEIGHBOUR))
                outline::startFrom(eWhich::NEIGHBOUR, PLACE(NEIGHBOUR, seamOf(BOX, PART)));
            outline::moveTo(eWhich::NEIGHBOUR, PLACE(NEIGHBOUR, BOX));
            outline::name(eWhich::NEIGHBOUR, titleOf(NEIGHBOUR));
        }

        void end() {
            g_choosing.reset();
            g_heldTimer->updateTimeout(std::nullopt);
            outline::hideAll();
        }

        void fill(const PHLWINDOW& w, const SPart& part, const SSplit& split) {
            if (isFullscreen(w))
                setFilled(w, false);
            halves::put(w, part, split);
        }

        void apply(const SChoosing& chosen, const PHLWINDOW& w, const PHLWINDOW& neighbour) {
            const auto WAS = wishNow(w);
            if (std::holds_alternative<SWhole>(chosen.choice.wish)) {
                if (!isFullscreen(w))
                    setFilled(w, true);
                return;
            }
            const auto* PART = std::get_if<SPart>(&chosen.choice.wish);
            if (!PART) {
                if (isFullscreen(w))
                    setFilled(w, false);
                halves::putBack(w);
                return;
            }
            const auto* FROM   = std::get_if<SPart>(&WAS);
            const auto  SWAPS  = FROM && *FROM != *PART && !neighbour ? halves::windowIn(w->m_workspace, *PART, w) : nullptr;
            fill(w, *PART, chosen.choice.split);
            if (SWAPS)
                fill(SWAPS, *FROM, chosen.choice.split);
            if (neighbour) {
                fill(neighbour, neighbourPart(chosen.choice.wish), chosen.choice.split);
                Desktop::windowState()->raise(neighbour);
            }
            Desktop::windowState()->raise(w);
        }

        void finish() {
            const auto W         = g_choosing->window.lock();
            const auto NEIGHBOUR = pickedNeighbour();
            const auto CHOSEN    = *g_choosing;
            end();
            if (canChoose(W) && W->m_workspace == CHOSEN.workspace)
                apply(CHOSEN, W, NEIGHBOUR && canChoose(NEIGHBOUR) ? NEIGHBOUR : nullptr);
        }

        void pickNext(const PHLWINDOW& w) {
            if (!isHalf(g_choosing->choice.wish))
                return;
            g_choosing->picked = (g_choosing->picked + 1) % (g_choosing->others.size() + 1);
            show(w);
        }

        // Its own key arrives here too, before the shortcut that calls press().
        void noteStrayKey() {
            g_strayKey = true;
            g_strayTimer->updateTimeout(std::chrono::milliseconds(0));
        }

        SP<CEventLoopTimer> timer(const char* where, void (*run)()) {
            auto made = makeShared<CEventLoopTimer>(std::nullopt, [where, run](SP<CEventLoopTimer>, void*) {
                if (!g_broken)
                    guarded(where, run);
            }, nullptr);
            g_pEventLoopManager->addTimer(made);
            return made;
        }

        void onStray() {
            if (std::exchange(g_strayKey, false))
                cancel();
        }

        // A release can stay away: a keyboard unplugged, a lock screen.
        void onLook() {
            if (!g_choosing)
                return;
            if ((heldNow() & g_choosing->held) != g_choosing->held)
                cancel();
            else
                g_heldTimer->updateTimeout(LOOK_EVERY);
        }

    }

    void start() {
        if (g_strayTimer)
            return;
        g_strayTimer = timer("another key while choosing a place", onStray);
        g_heldTimer  = timer("looking whether the keys are still held", onLook);
    }

    void stop() {
        g_choosing.reset();
        g_taken.clear();
        for (auto* made : {&g_strayTimer, &g_heldTimer}) {
            if (*made)
                g_pEventLoopManager->removeTimer(*made);
            made->reset();
        }
    }

    bool press(eArrow arrow) {
        const auto W = Desktop::focusState()->window();
        if (!g_strayTimer || !canChoose(W) || g_layoutManager->dragController()->target())
            return false;
        g_strayKey = false;
        if (!g_choosing || g_choosing->window != W) {
            outline::hideAll();
            outline::drawUnder(nullptr);
            g_choosing = SChoosing{
                .window    = W,
                .workspace = W->m_workspace,
                .choice    = {.wish = wishNow(W), .split = halves::splitOn(W->m_workspace)},
                .held      = heldNow(),
                .others    = othersThan(W),
            };
            g_heldTimer->updateTimeout(LOOK_EVERY);
        }
        g_choosing->choice = step(g_choosing->choice, arrow);
        if (!isHalf(g_choosing->choice.wish))
            g_choosing->picked = 0;
        // run from the launcher or a lone key: there is nothing to let go of
        if (!g_choosing->held)
            finish();
        else
            show(W);
        return true;
    }

    bool onKey(const IKeyboard::SKeyEvent& e) {
        if (e.state != WL_KEYBOARD_KEY_STATE_PRESSED) {
            if (std::erase(g_taken, e.keycode) > 0)
                return true;
            if (g_choosing && (modifierOf(symbolOf(e.keycode)) & g_choosing->held))
                finish();
            return false;
        }
        std::erase(g_taken, e.keycode);
        if (!g_choosing)
            return false;
        const auto W   = g_choosing->window.lock();
        const auto SYM = symbolOf(e.keycode);
        if (!W || modifierOf(SYM))
            return false;
        if (SYM == XKB_KEY_Tab || SYM == XKB_KEY_ISO_Left_Tab)
            pickNext(W);
        else if (SYM == XKB_KEY_Escape)
            cancel();
        else {
            noteStrayKey();
            return false;
        }
        g_taken.push_back(e.keycode);
        return true;
    }

    void cancel() {
        if (g_choosing)
            end();
    }

    void cancelUnless(const PHLWINDOW& focused) {
        if (g_choosing && g_choosing->window != focused)
            cancel();
    }

    void cancelFor(const PHLWINDOW& w) {
        if (g_choosing && (g_choosing->window == w || pickedNeighbour() == w))
            cancel();
    }

}
