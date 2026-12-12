#include "hold.hpp"
#include "aim.hpp"
#include "corners.hpp"
#include "shader.hpp"

#include <hyprland/src/managers/SeatManager.hpp>
#include <hyprland/src/managers/input/InputManager.hpp>
#include <hyprland/src/pointer/cursor/CursorShapeOverrideController.hpp>

#include <linux/input-event-codes.h>
#include <xkbcommon/xkbcommon-keysyms.h>

namespace mars_float::controls {

    namespace {

        using Pointer::Cursor::overrideController;

        constexpr auto     CURSOR_GROUP = Pointer::Cursor::CURSOR_OVERRIDE_SPECIAL_ACTION;
        constexpr auto     HOLD_TIME    = std::chrono::milliseconds(200);
        constexpr uint32_t XKB_OFFSET   = 8;

        enum class eHold : uint8_t {
            IDLE,
            WAITING,
            SHOWING,
        };

        struct SPress {
            PHLWINDOWREF window;
            eButton      button = eButton::CLOSE;
            bool         armed  = true;
        };

        struct SHold {
            eHold                  state = eHold::IDLE;
            SP<CEventLoopTimer>    wait;
            SP<CEventLoopTimer>    nudge;
            PHLWINDOWREF           target;
            std::optional<eButton> over;
            std::optional<SPress>  press;
        };

        std::optional<SHold> g_hold;

        Vector2D pointer() {
            return g_pInputManager->getMouseCoordsInternal();
        }

        bool isSuper(uint32_t keycode) {
            return std::ranges::any_of(g_pInputManager->m_keyboards, [&](const auto& keyboard) {
                if (!keyboard->m_xkbState)
                    return false;
                const auto SYM = xkb_state_key_get_one_sym(keyboard->m_xkbState, keycode + XKB_OFFSET);
                return SYM == XKB_KEY_Super_L || SYM == XKB_KEY_Super_R;
            });
        }

        bool onlySuperHeld() {
            using namespace Input;
            const ModifierMask HELD = g_pInputManager->getModsFromAllKBs();
            return (HELD & HL_MODIFIER_META) && !(HELD & (HL_MODIFIER_SHIFT | HL_MODIFIER_CTRL | HL_MODIFIER_ALT));
        }

        void nudgePointerSoon() {
            g_hold->nudge->updateTimeout(std::chrono::milliseconds(0));
        }

        void followMovedWindow() {
            if (g_hold->state == eHold::SHOWING)
                nudgePointerSoon();
        }

        void aimAt(const PHLWINDOW& w) {
            const auto BEFORE = g_hold->target.lock();
            if (BEFORE == w)
                return;
            hideCorner(BEFORE);
            g_hold->target = w;
            if (w)
                showCorner(w);
        }

        bool pressing(const PHLWINDOW& w, std::optional<eButton> button) {
            const auto& PRESS = g_hold->press;
            return PRESS && PRESS->armed && PRESS->window == w && PRESS->button == button;
        }

        void pointAt(std::optional<eButton> over) {
            if (over && !g_hold->over) {
                overrideController->setOverride("left_ptr", CURSOR_GROUP);
                g_pSeatManager->setPointerFocus(nullptr, {});
            }
            if (!over && g_hold->over) {
                overrideController->unsetOverride(CURSOR_GROUP);
                nudgePointerSoon();
            }
            g_hold->over = over;
            const auto W = g_hold->target.lock();
            pointCorner(W, over, pressing(W, over));
        }

        void follow(const Vector2D& pos) {
            const auto W = windowUnder(pos);
            if (W != g_hold->target.lock())
                pointAt(std::nullopt);
            aimAt(W);
            pointAt(W ? buttonAt(W, pos) : std::nullopt);
        }

        void waitForHold() {
            if (g_hold->state != eHold::IDLE)
                return;
            g_hold->state = eHold::WAITING;
            g_hold->wait->updateTimeout(HOLD_TIME);
        }

        void rest() {
            g_hold->state = eHold::IDLE;
            g_hold->wait->updateTimeout(std::nullopt);
            pointAt(std::nullopt);
            aimAt(nullptr);
        }

        void followOrRest(const Vector2D& pos) {
            if (g_hold->state != eHold::SHOWING)
                return;
            if (onlySuperHeld())
                follow(pos);
            else
                rest();
        }

        void giveUp() {
            if (g_hold->press)
                g_hold->press->armed = false;
            rest();
        }

        void onHeld() {
            if (g_hold->state != eHold::WAITING)
                return;
            if (!onlySuperHeld() || g_pInputManager->isLocked() || g_pInputManager->hasHeldButtons() || !ensureShaders()) {
                rest();
                return;
            }
            g_hold->state = eHold::SHOWING;
            follow(pointer());
        }

        bool pressAt(const Vector2D& pos) {
            follow(pos);
            if (!g_hold->over)
                return false;
            g_hold->press = SPress{.window = g_hold->target, .button = *g_hold->over};
            pointAt(g_hold->over);
            return true;
        }

        void release(const Vector2D& pos) {
            const SPress PRESS = *std::exchange(g_hold->press, std::nullopt);
            const auto   W     = PRESS.window.lock();
            if (PRESS.armed && W && windowUnder(pos) == W && buttonAt(W, pos) == PRESS.button)
                press(W, PRESS.button);
            followOrRest(pos);
            nudgePointerSoon();
        }

        SP<CEventLoopTimer> timer(const char* where, void (*run)()) {
            auto made = makeShared<CEventLoopTimer>(std::nullopt, [where, run](SP<CEventLoopTimer>, void*) {
                if (g_hold && !g_broken)
                    guarded(where, run);
            }, nullptr);
            g_pEventLoopManager->addTimer(made);
            return made;
        }

    }

    void start() {
        if (g_hold)
            return;
        g_hold.emplace();
        g_hold->wait  = timer("showing the window buttons", onHeld);
        g_hold->nudge = timer("giving the pointer back", [] { g_pInputManager->simulateMouseMovement(); });
        startCorners(followMovedWindow);
    }

    void stop() {
        if (!g_hold)
            return;
        hideAll();
        g_pEventLoopManager->removeTimer(g_hold->wait);
        g_pEventLoopManager->removeTimer(g_hold->nudge);
        g_hold.reset();
        stopCorners();
        destroyShaders();
    }

    void hideAll() {
        if (!g_hold)
            return;
        rest();
        g_hold->press.reset();
        clearCorners();
    }

    void forget(const PHLWINDOW& w) {
        if (!g_hold)
            return;
        if (g_hold->target == w) {
            pointAt(std::nullopt);
            g_hold->target.reset();
        }
        dropCorner(w);
    }

    void onKey(const IKeyboard::SKeyEvent& e) {
        const bool DOWN = e.state == WL_KEYBOARD_KEY_STATE_PRESSED;
        if (!g_hold || (g_hold->state == eHold::IDLE && !DOWN))
            return;
        if (!isSuper(e.keycode)) {
            if (DOWN && (g_hold->state != eHold::IDLE || g_hold->press))
                giveUp();
        } else if (DOWN)
            waitForHold();
        else if (!g_hold->press)
            rest();
    }

    bool onMove(const Vector2D& pos) {
        if (!g_hold)
            return false;
        if (g_hold->press)
            follow(pos);
        else
            followOrRest(pos);
        return g_hold->over || g_hold->press;
    }

    bool onButton(const IPointer::SButtonEvent& e) {
        if (!g_hold)
            return false;
        const bool DOWN = e.state == WL_POINTER_BUTTON_STATE_PRESSED;
        const bool LEFT = e.button == BTN_LEFT;
        if (g_hold->press && LEFT && DOWN) {
            g_hold->press.reset();
            followOrRest(pointer());
        }
        if (g_hold->press) {
            if (LEFT)
                release(pointer());
            else if (DOWN)
                giveUp();
            return true;
        }
        if (DOWN && LEFT && g_hold->state == eHold::SHOWING && onlySuperHeld() && pressAt(pointer()))
            return true;
        if (DOWN && g_hold->state != eHold::IDLE)
            rest();
        else if (!DOWN && onlySuperHeld())
            waitForHold();
        return false;
    }

}
