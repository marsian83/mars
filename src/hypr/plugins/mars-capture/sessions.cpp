// mars-capture: Hyprland says when a capture starts or stops sharing, but not whose, and it calls a
// capture stopped half a second after its last frame even while the client waits for the next one
// (a recorder on a still screen). So the manager's sessions are compared with the ones announced:
// a capture is live while it shares or holds a frame waiting for a redraw, and while one only
// waits, a check runs every second to see the client let go.
#include "sessions.hpp"

#include <algorithm>
#include <format>

namespace mars_capture {
    using SSessions = mars_hypr::SPrivate<struct Sessions, std::vector<WP<Screenshare::CScreenshareSession>> Screenshare::CScreenshareManager::*>;
    using SPending  = mars_hypr::SPrivate<struct Pending, std::vector<WP<Screenshare::CScreenshareFrame>> Screenshare::CScreenshareManager::*>;
    using SSharing  = mars_hypr::SPrivate<struct Sharing, bool Screenshare::CScreenshareSession::*>;
    using SStopped  = mars_hypr::SPrivate<struct Stopped, bool Screenshare::CScreenshareSession::*>;
    using SClient   = mars_hypr::SPrivate<struct Client, wl_client* Screenshare::CScreenshareSession::*>;
    using SType     = mars_hypr::SPrivate<struct Type, Screenshare::eScreenshareType Screenshare::CScreenshareSession::*>;
    using SName     = mars_hypr::SPrivate<struct Name, std::string Screenshare::CScreenshareSession::*>;
    using SOwner    = mars_hypr::SPrivate<struct Owner, WP<Screenshare::CScreenshareSession> Screenshare::CScreenshareFrame::*>;
    using SShared   = mars_hypr::SPrivate<struct Shared, bool Screenshare::CScreenshareFrame::*>;
}

template struct mars_hypr::SReach<mars_capture::SSessions, &Screenshare::CScreenshareManager::m_sessions>;
template struct mars_hypr::SReach<mars_capture::SPending, &Screenshare::CScreenshareManager::m_pendingFrames>;
template struct mars_hypr::SReach<mars_capture::SSharing, &Screenshare::CScreenshareSession::m_sharing>;
template struct mars_hypr::SReach<mars_capture::SStopped, &Screenshare::CScreenshareSession::m_stopped>;
template struct mars_hypr::SReach<mars_capture::SClient, &Screenshare::CScreenshareSession::m_client>;
template struct mars_hypr::SReach<mars_capture::SType, &Screenshare::CScreenshareSession::m_type>;
template struct mars_hypr::SReach<mars_capture::SName, &Screenshare::CScreenshareSession::m_name>;
template struct mars_hypr::SReach<mars_capture::SOwner, &Screenshare::CScreenshareFrame::m_session>;
template struct mars_hypr::SReach<mars_capture::SShared, &Screenshare::CScreenshareFrame::m_shared>;

namespace mars_capture {

    namespace {

        constexpr std::chrono::seconds WAITING_CHECK_EVERY{1};

        using Session = Screenshare::CScreenshareSession;

        void post(std::string data) {
            if (const auto& s = IPC::Socket2::sock())
                s->postEvent({.event = EVENT, .data = std::move(data)});
        }

        bool sharing(const WP<Session>& session) {
            return !session.expired() && !(session.get()->*reach(SStopped{})) && session.get()->*reach(SSharing{});
        }

        bool waitingForFrame(const WP<Session>& session) {
            const auto& manager = Screenshare::mgr();
            if (!manager || session.expired() || session.get()->*reach(SStopped{}))
                return false;
            return std::ranges::any_of(manager.get()->*reach(SPending{}), [&session](const WP<Screenshare::CScreenshareFrame>& frame) {
                if (frame.expired() || frame->done() || !(frame.get()->*reach(SShared{})))
                    return false;
                const auto& owner = frame.get()->*reach(SOwner{});
                return !owner.expired() && owner.get() == session.get();
            });
        }

        bool live(const SCapture& capture) {
            return sharing(capture.session) || waitingForFrame(capture.session);
        }

        std::string oneLine(std::string text) {
            std::ranges::replace(text, '\n', ' ');
            std::ranges::replace(text, '\r', ' ');
            return text;
        }

        std::string described(const SCapture& capture) {
            const auto& process = capture.process;
            return std::format("{},{},{},{},{},{}", capture.id, process.pid, process.started, process.parent, capture.kind, capture.target);
        }

        bool announced(const Session* session) {
            return std::ranges::any_of(g_captures.live, [session](const SCapture& c) { return !c.session.expired() && c.session.get() == session; });
        }

        void forgetEnded() {
            std::erase_if(g_captures.live, [](const SCapture& capture) {
                if (live(capture))
                    return false;
                post(std::format("stop,{}", capture.id));
                return true;
            });
        }

        void addStarted() {
            const auto& manager = Screenshare::mgr();
            if (!manager)
                return;
            for (const auto& session : manager.get()->*reach(SSessions{})) {
                if (!(sharing(session) || waitingForFrame(session)) || announced(session.get()))
                    continue;
                const auto* s       = session.get();
                const auto& capture = g_captures.live.emplace_back(SCapture{
                    .id      = g_captures.nextId++,
                    .session = session,
                    .process = processOf(s->*reach(SClient{})),
                    .kind    = std::format("{}", s->*reach(SType{})),
                    .target  = oneLine(s->*reach(SName{})),
                });
                post("start," + described(capture));
            }
        }

        void checkWhileWaiting() {
            const bool anyWaiting = std::ranges::any_of(g_captures.live, [](const SCapture& c) { return !sharing(c.session); });
            g_captures.waitingCheck->updateTimeout(anyWaiting ? std::optional<Time::steady_dur>{WAITING_CHECK_EVERY} : std::nullopt);
        }

        void refresh() {
            if (g_broken)
                return;
            guarded("following captures", [] {
                forgetEnded();
                addStarted();
                checkWhileWaiting();
            });
        }

    }

    void followSessions() {
        g_captures.waitingCheck = makeShared<CEventLoopTimer>(std::nullopt, [](SP<CEventLoopTimer>, void*) { refresh(); }, nullptr);
        g_pEventLoopManager->addTimer(g_captures.waitingCheck);
        g_captures.stateListener = Event::bus()->m_events.screenshare.state.listen([](bool, uint8_t, const std::string&) { refresh(); });
        refresh();
    }

    std::string liveLines() {
        refresh();
        std::string lines;
        for (const auto& capture : g_captures.live)
            lines += "start," + described(capture) + "\n";
        return lines;
    }

    bool stopCapture(uint64_t id) {
        const auto found = std::ranges::find(g_captures.live, id, &SCapture::id);
        if (found == g_captures.live.end() || found->session.expired())
            return false;
        const auto session = found->session;
        session->stop();
        refresh();
        return true;
    }

    void stopFollowing() {
        g_captures.stateListener.reset();
        if (g_captures.waitingCheck) {
            g_pEventLoopManager->removeTimer(g_captures.waitingCheck);
            g_captures.waitingCheck.reset();
        }
        g_captures.live.clear();
        post("gone");
    }

}
