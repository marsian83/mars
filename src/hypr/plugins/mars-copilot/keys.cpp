// mars-copilot: the key path (keys.hpp; the facts it rests on are in CONTEXT.md).
#include "keys.hpp"
#include "mars_hypr/hooks.hpp"
#include "mars_hypr/status.hpp"

#include <algorithm>
#include <chrono>
#include <stdexcept>
#include <vector>

namespace mars_copilot {

    namespace {

        using FKey = void (*)(CInputManager*, const IKeyboard::SKeyEvent&, SP<IKeyboard>);
        using FXkb = void (*)(IKeyboard*, uint32_t, bool);

        // the keyboard's own xkb update that follows a swallowed key, skipped so its modifiers don't change either
        struct SSkip {
            IKeyboard* keyboard = nullptr;
            uint32_t   xkbKey   = 0;
            bool       pressed  = false;
        };

        // what onLater() has to do, after the event loop's current batch
        struct SLater {
            bool timedOut     = false; // the timer ran out
            bool buttonUp     = false; // a mouse button was let go, and Hyprland has handled it by then
            bool keyboardGone = false; // the recorded keyboard was destroyed
        };

        CFunctionHook*                g_keyHook = nullptr; // CInputManager::onKeyboardKey
        CFunctionHook*                g_xkbHook = nullptr; // IKeyboard::updateXkbStateWithKey
        bool                          g_hooked  = false;
        std::optional<CSequence>      g_sequence;
        std::string                   g_device;
        WP<IKeyboard>                 g_keyboard; // the recorded keyboard, as last seen
        CHyprSignalListener           g_keyboardGone; // its destroy
        SSkip                         g_skip;
        SLater                        g_later;
        SP<CEventLoopTimer>           g_timer; // exists while hooked, armed only while sequence.wait() says
        SP<CEventLoopTimer>           g_laterTimer; // exists while hooked, armed at 0 ms by later()
        CHyprSignalListener           g_mouseListener; // only while sequence.wantsMouse()

        uint32_t nowMs() {
            return uint32_t(Time::millis(Time::steadyNow()));
        }

        // Hyprland's own functions: through the hooks' trampolines while hooked, so a delivered key
        // never comes back through this plugin
        void passKey(const IKeyboard::SKeyEvent& event, const SP<IKeyboard>& keyboard) {
            if (g_hooked)
                rc<FKey>(g_keyHook->m_original)(g_pInputManager.get(), event, keyboard);
            else
                g_pInputManager->onKeyboardKey(event, keyboard);
        }

        struct SPressed : IKeyboard {
            static bool set(IKeyboard* keyboard, uint32_t code, bool pressed) {
                return (keyboard->*(&SPressed::updatePressed))(code, pressed);
            }
        };

        void passXkb(IKeyboard* keyboard, uint32_t xkbKey, bool pressed) {
            if (g_hooked)
                rc<FXkb>(g_xkbHook->m_original)(keyboard, xkbKey, pressed);
            else
                keyboard->updateXkbStateWithKey(xkbKey, pressed);
        }

        IKeyboard::SKeyEvent eventOf(const SStep& step) {
            return {.timeMs = step.timeMs, .keycode = step.code, .state = step.pressed ? WL_KEYBOARD_KEY_STATE_PRESSED : WL_KEYBOARD_KEY_STATE_RELEASED};
        }

        // what CKeyboard does with a key, so binds, the focused app or input method, other keyboards'
        // shared state and the modifiers all see a key like any other
        void deliver(const SP<IKeyboard>& keyboard, const SStep& step) {
            if (keyboard == g_keyboard.lock())
                SPressed::set(keyboard.get(), step.code, step.pressed);
            passKey(eventOf(step), keyboard);
            passXkb(keyboard.get(), step.code + 8, step.pressed);
        }

        void deliverAll(const std::vector<SStep>& steps, SP<IKeyboard> keyboard = nullptr) {
            const auto KEYBOARD = keyboard ? keyboard : g_keyboard.lock();
            if (!KEYBOARD)
                return;
            for (const auto& step : steps)
                if (!step.current)
                    deliver(KEYBOARD, step);
        }

        void later();

        // the timer and the mouse listener are there only while the sequence waits for them; never
        // called from inside the mouse listener's own call
        void sync() {
            if (!g_hooked)
                return;
            const auto WAIT = g_sequence ? g_sequence->wait() : std::nullopt;
            if (WAIT)
                g_timer->updateTimeout(std::chrono::milliseconds(*WAIT));
            else if (g_timer->armed())
                g_timer->updateTimeout(std::nullopt);
            if (!g_sequence || !g_sequence->wantsMouse())
                g_mouseListener.reset();
            else if (!g_mouseListener)
                g_mouseListener = Event::bus()->m_events.input.mouse.button.listen([](IPointer::SButtonEvent event, Event::SCallbackInfo&) {
                    if (g_broken || !g_sequence)
                        return;
                    const bool PRESSED = event.state == WL_POINTER_BUTTON_STATE_PRESSED;
                    guarded("a mouse button", [PRESSED] {
                        g_skip = {};
                        deliverAll(g_sequence->mouseButton(PRESSED));
                        g_later.buttonUp = g_later.buttonUp || !PRESSED;
                        later();
                    });
                });
        }

        // The recorded keyboard went away holding keys down: the seat lets go of them through its
        // keyboard now (destroyKeyboard has made another one the seat's, with its modifiers), if
        // onKeyboardKey would take keys from it. Releases only: held-back presses go with the keyboard.
        void keyboardGone() {
            g_later.keyboardGone = false;
            auto steps           = g_sequence->stop(nowMs());
            g_sequence.emplace(SSetup{g_sequence->setup()});
            g_keyboard.reset();
            g_keyboardGone.reset();
            std::erase_if(steps, [](const SStep& step) { return step.current || step.pressed; });
            const auto SEAT = g_pSeatManager->m_keyboard.lock();
            if (!SEAT || !SEAT->m_enabled || !SEAT->m_allowed)
                return;
            // one that keyboard has down too is its own to let go
            std::erase_if(steps, [&SEAT](const SStep& step) { return SEAT->getPressed(step.code); });
            deliverAll(steps, SEAT);
        }

        // A 0 ms timer: its timerfd is set from the idle callback after the current batch
        // (scheduleRecalc), so it fires at the next epoll_wait, after every source ready with what
        // asked for it. So a hold-back timeout never comes between keys libinput already has (a
        // stalled loop wakes to the timer and the keyboard at once), and a button's release has
        // reached the app before the one-shot lets go. A removed timer is never called.
        void onLater() {
            if (g_broken || !g_sequence)
                return;
            guarded("a later step", [] {
                if (g_later.keyboardGone)
                    keyboardGone();
                const auto WHAT = std::exchange(g_later, {});
                g_skip          = {};
                if (WHAT.buttonUp)
                    deliverAll(g_sequence->afterMouseButton(nowMs()));
                // a key since the timer fired armed it again: it is the keys' to decide
                if (WHAT.timedOut && !g_timer->armed())
                    deliverAll(g_sequence->timeout(nowMs()));
                sync();
            });
        }

        void later() {
            if (g_laterTimer && !g_laterTimer->armed())
                g_laterTimer->updateTimeout(std::chrono::milliseconds(0));
        }

        void watchKeyboard(const SP<IKeyboard>& keyboard) {
            if (g_keyboard.lock() == keyboard)
                return;
            // the old one's destroy not handled yet (a new keyboard of that name already typing):
            // let go of what it held first, so the flag can't land on the new one
            if (g_later.keyboardGone)
                keyboardGone();
            g_keyboard     = keyboard;
            g_keyboardGone = keyboard->m_events.destroy.listen([] {
                g_later.keyboardGone = true;
                later();
            });
        }

        void onKeyboardKey(CInputManager*, const IKeyboard::SKeyEvent& event, SP<IKeyboard> keyboard) {
            g_skip = {};
            if (g_broken || !g_sequence || !keyboard || !keyboard->m_enabled || !keyboard->m_allowed) {
                passKey(event, keyboard);
                return;
            }
            const bool         OWN     = !keyboard->isVirtual() && keyboard->m_hlName == g_device;
            const bool         PRESSED = event.state == WL_KEYBOARD_KEY_STATE_PRESSED;
            std::vector<SStep> steps;
            if (OWN)
                watchKeyboard(keyboard);
            if (!guarded("a key", [&] { steps = g_sequence->key(event.keycode, PRESSED, event.timeMs, OWN); })) {
                passKey(event, keyboard);
                return;
            }
            bool passed = false;
            for (const auto& step : steps) {
                if (step.current) {
                    passed = true;
                    // a key held back until now wasn't down for CKeyboard, so it leaves its xkb update out
                    const bool LEFT_OUT = OWN && SPressed::set(keyboard.get(), event.keycode, PRESSED);
                    passKey(event, keyboard);
                    if (LEFT_OUT)
                        passXkb(keyboard.get(), event.keycode + 8, PRESSED);
                } else if (const auto TARGET = OWN ? keyboard : g_keyboard.lock())
                    deliver(TARGET, step);
            }
            if (!passed) {
                // CKeyboard noted the swallowed key before this ran: what is down is what went on
                if (OWN && g_sequence)
                    SPressed::set(keyboard.get(), event.keycode, g_sequence->holdsDown(event.keycode));
                g_skip = {.keyboard = keyboard.get(), .xkbKey = event.keycode + 8, .pressed = PRESSED};
            }
            sync();
        }

        void onUpdateXkbStateWithKey(IKeyboard* self, uint32_t xkbKey, bool pressed) {
            const bool SKIP = g_skip.keyboard == self && g_skip.xkbKey == xkbKey && g_skip.pressed == pressed;
            g_skip          = {};
            if (!SKIP)
                passXkb(self, xkbKey, pressed);
        }

        bool hookIn() {
            if (!mars_hypr::hookSet({g_keyHook, g_xkbHook}))
                return false;
            g_hooked = true;
            // added first, so a timer pass that the hold-back timeout arms it in has already gone by it
            g_laterTimer = makeShared<CEventLoopTimer>(std::nullopt, [](SP<CEventLoopTimer>, void*) { onLater(); }, nullptr);
            g_pEventLoopManager->addTimer(g_laterTimer);
            g_timer = makeShared<CEventLoopTimer>(
                std::nullopt,
                [](SP<CEventLoopTimer>, void*) {
                    g_later.timedOut = true;
                    later();
                },
                nullptr);
            g_pEventLoopManager->addTimer(g_timer);
            mars_hypr::status::announce(PLUGIN);
            return true;
        }

        void forgetKeyboard() {
            g_keyboardGone.reset();
            g_keyboard.reset();
        }

        void hookOut() {
            g_mouseListener.reset();
            g_later = {};
            for (auto* timer : {&g_timer, &g_laterTimer}) {
                if (!*timer)
                    continue;
                g_pEventLoopManager->removeTimer(*timer);
                timer->reset();
            }
            forgetKeyboard();
            g_skip = {};
            if (!g_hooked)
                return;
            mars_hypr::unhookSet({g_keyHook, g_xkbHook});
            g_hooked = false;
            mars_hypr::status::announce(PLUGIN);
        }

        // held keys go on and the target's keys are let go, while the hooks are still in; answers
        // the swallowed releases still owed
        std::vector<uint32_t> stopSequence() {
            if (!g_sequence)
                return {};
            g_skip           = {};
            const auto STEPS = g_sequence->stop(nowMs());
            auto       owed  = g_sequence->takeOwed();
            g_sequence.reset();
            deliverAll(STEPS);
            return owed;
        }

    } // namespace

    void createHooks() {
        g_keyHook = mars_hypr::createHook(PHANDLE, PLUGIN, "onKeyboardKey", "CInputManager::onKeyboardKey(", rc<void*>(&onKeyboardKey));
        g_xkbHook = mars_hypr::createHook(PHANDLE, PLUGIN, "updateXkbStateWithKey", "IKeyboard::updateXkbStateWithKey(", rc<void*>(&onUpdateXkbStateWithKey));
        // hooked once now, so a function that can't be hooked fails the load rather than the first time the key is rewritten
        if (!mars_hypr::hookSet({g_keyHook, g_xkbHook}))
            throw std::runtime_error("[mars-copilot] hooking Hyprland's key path failed");
        mars_hypr::unhookSet({g_keyHook, g_xkbHook});
    }

    // Another setup for the same keyboard takes over the releases the old one still owed, so
    // changing it while the key is down doesn't let the firmware's releases through to binds.
    bool rewrite(const std::string& device, std::optional<SSetup> setup) {
        if (setup && g_hooked && g_sequence && g_sequence->setup() == *setup && g_device == device)
            return true;
        auto owed = stopSequence();
        if (!setup) {
            hookOut();
            return true;
        }
        if (!g_hooked && !hookIn())
            return false;
        if (device != g_device) {
            owed.clear();
            forgetKeyboard();
        }
        g_device = device;
        g_sequence.emplace(std::move(*setup));
        g_sequence->owe(std::move(owed));
        sync();
        return true;
    }

    bool rewriting() {
        return g_hooked;
    }

    void removeHooks() {
        stopSequence();
        if (g_keyHook && g_xkbHook)
            hookOut();
        for (auto* hook : {g_xkbHook, g_keyHook})
            if (hook)
                HyprlandAPI::removeFunctionHook(PHANDLE, hook);
        g_keyHook = g_xkbHook = nullptr;
        g_hooked              = false;
    }

}
