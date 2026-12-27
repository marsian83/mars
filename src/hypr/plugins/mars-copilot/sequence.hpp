// mars-copilot: the Copilot key's sequence turned into the chosen keys. Key events in, the steps to
// take out; std only, so test/sequence_test.cpp runs it without Hyprland.
#pragma once

#include <cstdint>
#include <optional>
#include <vector>

namespace mars_copilot {

    // evdev codes (not linux/input-event-codes.h's names: those are macros)
    constexpr uint32_t CODE_LEFT_CTRL   = 29;
    constexpr uint32_t CODE_LEFT_SHIFT  = 42;
    constexpr uint32_t CODE_RIGHT_SHIFT = 54;
    constexpr uint32_t CODE_LEFT_ALT    = 56;
    constexpr uint32_t CODE_RIGHT_CTRL  = 97;
    constexpr uint32_t CODE_RIGHT_ALT   = 100;
    constexpr uint32_t CODE_LEFT_META   = 125;
    constexpr uint32_t CODE_RIGHT_META  = 126;

    // the shortest hold-back, for a record whose sequence came in one report (burst_ms 0)
    constexpr uint32_t MIN_WINDOW_MS = 8;
    // the largest burst_ms a record may give
    constexpr uint32_t MAX_BURST_MS = 1000;
    // a one-shot nobody uses is let go after this long without a key or a button
    constexpr uint32_t ONE_SHOT_MS = 5000;

    enum class eTarget : uint8_t {
        RIGHT_CTRL,
        SUPER,
        SUPER_SHIFT,
    };

    struct SSetup {
        std::vector<uint32_t> press; // evdev codes in arrival order; the last is the trigger, the rest its modifiers
        bool                  holds   = true;
        uint32_t              burstMs = 0;
        eTarget               target  = eTarget::RIGHT_CTRL;

        bool                  operator==(const SSetup&) const = default;
    };

    // One thing to do, in order: the event being handled goes on (`current`), or a key is delivered.
    // An event no step names is swallowed.
    struct SStep {
        bool     current = false;
        uint32_t code    = 0;
        bool     pressed = false;
        uint32_t timeMs  = 0;

        bool     operator==(const SStep&) const = default;
    };

    bool                  isModifier(uint32_t code);
    std::vector<uint32_t> targetCodes(eTarget target);
    // how long a key of the sequence is held back for the next one
    uint32_t              windowMs(uint32_t burstMs);

    class CSequence {
      public:
        explicit CSequence(SSetup setup);

        // `own`: from the recorded keyboard; any other keyboard's keys flush what is held back and
        // can end a one-shot
        std::vector<SStep> key(uint32_t code, bool pressed, uint32_t timeMs, bool own);
        // wait() ran out: what is held back goes on, or an unused one-shot is let go
        std::vector<SStep> timeout(uint32_t timeMs);
        // a mouse button, before Hyprland handles it: what is held back goes on
        std::vector<SStep> mouseButton(bool pressed);
        // after Hyprland handled a button release: a one-shot a button was pressed in ends, as with a key
        std::vector<SStep> afterMouseButton(uint32_t timeMs);
        // flushes what is held back and lets go of what it holds down (unload, another setup, the
        // keyboard gone); the swallowed releases still owed stay, for takeOwed()
        std::vector<SStep> stop(uint32_t timeMs);
        // the releases still to swallow, handed from one setup to the next while the key is down
        std::vector<uint32_t> takeOwed();
        void                  owe(std::vector<uint32_t> codes);

        bool                    holdingBack() const;
        // how long until timeout(), when anything is waiting for one
        std::optional<uint32_t> wait() const;
        // whether mouse buttons matter now (a key held back, a one-shot)
        bool                    wantsMouse() const;
        // whether `code` is down as this plugin's
        bool                    holdsDown(uint32_t code) const;
        uint32_t                window() const;
        const SSetup&           setup() const;

      private:
        enum class ePhase : uint8_t {
            IDLE,
            HELD, // a holding key is down: the target is down until its trigger comes up
            ONE_SHOT, // a non-holding key was tapped: the target is down until the next key is let go
        };

        std::vector<SStep> onPress(uint32_t code, uint32_t timeMs);
        std::vector<SStep> onRelease(uint32_t code, uint32_t timeMs);
        // where `code` comes in the sequence, past the keys of it that are down already
        std::optional<size_t> place(uint32_t code) const;
        void               pass(std::vector<SStep>& out, uint32_t code);
        void               triggered(std::vector<SStep>& out, uint32_t timeMs);
        void               flush(std::vector<SStep>& out);
        void               letGo(std::vector<SStep>& out, uint32_t timeMs);
        void               afterPassed(std::vector<SStep>& out, uint32_t code, bool pressed, uint32_t timeMs);
        bool               passesAtOnce(uint32_t code) const;
        bool               wentOn(uint32_t code) const;
        bool               endsHold(uint32_t code) const;

        SSetup                  m_setup;
        std::vector<uint32_t>   m_target;
        uint32_t                m_window = MIN_WINDOW_MS;

        ePhase                  m_phase   = ePhase::IDLE;
        size_t                  m_matched = 0; // keys of the sequence seen so far, in order
        uint32_t                m_lastMs  = 0; // when the last of them came
        std::vector<SStep>      m_held; // presses held back, in order
        std::vector<uint32_t>   m_arrived; // keys the keyboard has down, whatever became of them
        std::vector<uint32_t>   m_down; // target keys down that are this plugin's to let go
        std::vector<uint32_t>   m_swallowUp; // keys whose release doesn't go on: their press never did, or the target took them over
        std::optional<uint32_t> m_oneShotKey; // the key whose release ends the one-shot
        bool                    m_oneShotButton = false; // a mouse button pressed during the one-shot
    };

}
