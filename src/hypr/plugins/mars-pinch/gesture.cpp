// mars-pinch: four- and five-finger pinches taken from Hyprland, where they settle when let go, and the socket2 events.
#include "gesture.hpp"
#include "draw.hpp"
#include "spaces.hpp"
#include "state.hpp"
#include "mars_hypr/release_speed.hpp"

#include <chrono>
#include <cstring>
#include <format>

namespace mars_pinch {

    namespace {

        constexpr uint32_t                  MIN_FINGERS  = 4;
        constexpr std::chrono::milliseconds HANDOFF_WAIT = std::chrono::milliseconds(1500);

        mars_hypr::CReleaseSpeed g_speed;
        bool                     g_taking = false;
        double                   g_reach;
        SP<CEventLoopTimer>      g_handOffWait;

        void post(const std::string& data) {
            if (const auto& socket = IPC::Socket2::sock())
                socket->postEvent({.event = "marspinch", .data = data});
        }

        double seconds(uint32_t timeMs) {
            return timeMs / 1000.0;
        }

        void sample(uint32_t timeMs) {
            g_speed.add({g_data.z, 0}, seconds(timeMs));
        }

        bool spreading() {
            return g_data.phase == ePhase::SPREAD_HELD;
        }

        bool fingersDown() {
            return g_data.phase == ePhase::HELD || spreading();
        }

        void stopHandOffWait() {
            if (g_handOffWait)
                g_handOffWait->updateTimeout(std::nullopt);
        }

        void begin(const PHLMONITOR& mon, uint32_t timeMs) {
            stopDrawing();
            stopHandOffWait();
            g_speed.clear();

            const bool     SPREAD = overviewShown(mon);
            const uint32_t SERIAL = g_data.serial + 1;
            const SVec     CURSOR = toVec(g_pInputManager->getMouseCoordsInternal() - mon->m_position);

            g_reach       = std::max<double>(cfg.reach->value(), 0.05);
            g_data        = {};
            g_data.serial = SERIAL;
            g_data.phase  = SPREAD ? ePhase::SPREAD_HELD : ePhase::HELD;
            g_data.z      = SPREAD ? 1 : 0;
            g_data.from   = CURSOR;
            g_data.at     = CURSOR;
            std::strncpy(g_data.monitor, mon->m_name.c_str(), sizeof(g_data.monitor) - 1);
            publish();

            post(std::format("{},{},{}", SPREAD ? "spread" : "begin", SERIAL, mon->m_name));
            if (!SPREAD)
                startDrawing(mon);
            sample(timeMs);
        }

        void update(const IPointer::SPinchUpdateEvent& e) {
            if (spreading())
                g_data.z = std::clamp(1 - (e.scale - 1) / g_reach, 0.0, 1.0);
            else if (g_data.phase == ePhase::HELD) {
                g_data.z  = pinch::stretched((1 - e.scale) / g_reach);
                g_data.at = g_data.at + toVec(e.delta);
            } else
                return;
            publish();
            redraw();
            sample(e.timeMs);
        }

        void settle(ePhase phase, double ms) {
            pinch::settle(g_data, phase, ms, pinch::nowNs());
        }

        void end(const IPointer::SPinchEndEvent& e) {
            const double SPEED = g_speed.at(seconds(e.timeMs)).x;
            const double Z     = g_data.z;
            g_speed.clear();

            if (g_data.phase == ePhase::HELD) {
                const bool OPEN = !e.cancelled && (SPEED > pinch::FLICK || (Z >= pinch::OPEN_AT && SPEED > -pinch::FLICK));
                if (OPEN)
                    settle(ePhase::OPENING, pinch::openMs(Z));
                else
                    settle(ePhase::CLOSING, pinch::closeMs(Z));
            } else if (spreading()) {
                const bool ENTER = !e.cancelled && (SPEED < -pinch::FLICK || (Z <= pinch::CLOSE_AT && SPEED < pinch::FLICK));
                if (ENTER)
                    settle(ePhase::SPREAD_ENTER, pinch::closeMs(Z));
                else
                    settle(ePhase::SPREAD_REOPEN, pinch::openMs(Z));
            }
            publish();
            redraw();
            post(std::format("end,{}", g_data.serial));
        }

        void closeUnclaimed() {
            if (g_data.phase != ePhase::OPEN || g_data.handedOff)
                return;
            g_data.z = 1;
            settle(ePhase::CLOSING, pinch::closeMs(1));
            publish();
            redraw();
        }

    }

    void onPinchBegin(const IPointer::SPinchBeginEvent& e, Event::SCallbackInfo& info) {
        if (g_broken || e.fingers < MIN_FINGERS || !cfg.enabled->value())
            return;
        guarded("pinch begin", [&] {
            const auto MON = State::monitorState()->query().vec(g_pInputManager->getMouseCoordsInternal()).run();
            if (!MON)
                return;
            info.cancelled = true;
            if (fingersDown())
                end({.timeMs = e.timeMs, .cancelled = true});
            g_taking = true;
            begin(MON, e.timeMs);
        });
    }

    void onPinchUpdate(const IPointer::SPinchUpdateEvent& e, Event::SCallbackInfo& info) {
        if (!g_taking || e.fingers < MIN_FINGERS)
            return;
        info.cancelled = true;
        if (!g_broken)
            guarded("pinch update", [&] { update(e); });
    }

    void onPinchEnd(const IPointer::SPinchEndEvent& e, Event::SCallbackInfo& info) {
        if (!g_taking && !fingersDown())
            return;
        info.cancelled = true;
        g_taking       = false;
        if (!g_broken)
            guarded("pinch end", [&] { end(e); });
    }

    void advance(int64_t now) {
        switch (g_data.phase) {
            case ePhase::OPENING:
                if (!pinch::settled(g_data, now))
                    return;
                g_data.phase = ePhase::OPEN;
                publish();
                g_handOffWait->updateTimeout(HANDOFF_WAIT);
                return;
            case ePhase::CLOSING:
                if (!pinch::settled(g_data, now))
                    return;
                g_data.phase = ePhase::IDLE;
                publish();
                stopDrawing();
                return;
            default: return;
        }
    }

    void handOff() {
        stopHandOffWait();
        g_data.handedOff = 1;
        publish();
    }

    void dropGesture() {
        stopDrawing();
        stopHandOffWait();
        g_speed.clear();
        if (fingersDown())
            end({.timeMs = 0, .cancelled = true});
        const bool DRAWN = g_data.phase >= ePhase::HELD && g_data.phase <= ePhase::OPEN;
        if (DRAWN && !g_data.handedOff) {
            g_data.phase = ePhase::IDLE;
            publish();
        }
    }

    void initGesture() {
        g_handOffWait = makeShared<CEventLoopTimer>(
            std::nullopt,
            [](SP<CEventLoopTimer>, void*) {
                if (!g_broken)
                    guarded("hand-off wait", closeUnclaimed);
            },
            nullptr);
        g_pEventLoopManager->addTimer(g_handOffWait);
    }

    void exitGesture() {
        if (g_handOffWait) {
            g_pEventLoopManager->removeTimer(g_handOffWait);
            g_handOffWait.reset();
        }
        dropGesture();
    }

}
