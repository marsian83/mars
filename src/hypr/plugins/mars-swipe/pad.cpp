// Reads the touchpad straight from evdev for finger-exact swipes: device discovery, slots, frames.
#include "pad.hpp"
#include "drive.hpp"

namespace mars_swipe {

bool padDriving() {
    return g_swipe.evdev && g_pad.fd >= 0 && (g_swipe.onStrip ? g_swipe.active : sessionLive());
}

void padWatch(bool on) {
    if (g_pad.source)
        wl_event_source_fd_update(g_pad.source, on ? WL_EVENT_READABLE : 0);
}

void closePad() {
    if (g_pad.source)
        wl_event_source_remove(g_pad.source);
    if (g_pad.fd >= 0)
        close(g_pad.fd);
    g_pad = {};
}

std::vector<STouch> padTouches() {
    std::vector<STouch> out;
    for (const auto& s : g_pad.slots) {
        if (s.id >= 0)
            out.push_back(s);
    }
    return out;
}

bool resyncPad() {
    std::vector<int32_t> buf(g_pad.slots.size() + 1);
    for (const auto& [code, member] : std::array<std::pair<int, int STouch::*>, 3>{{{ABS_MT_TRACKING_ID, &STouch::id}, {ABS_MT_POSITION_X, &STouch::x}, {ABS_MT_POSITION_Y, &STouch::y}}}) {
        buf[0] = code;
        if (ioctl(g_pad.fd, EVIOCGMTSLOTS(buf.size() * sizeof(int32_t)), buf.data()) < 0)
            return false;
        for (size_t i = 0; i < g_pad.slots.size(); i++)
            g_pad.slots[i].*member = buf[i + 1];
    }
    input_absinfo slot{};
    if (ioctl(g_pad.fd, EVIOCGABS(ABS_MT_SLOT), &slot) < 0)
        return false;
    g_pad.slot    = slot.value;
    g_pad.dropped = false;
    g_pad.last    = padTouches();
    return true;
}

void padFrame(uint32_t timeUs) {
    auto now = padTouches();
    if (padDriving() && g_swipe.gain != Vector2D{}) {
        std::vector<Vector2D> moves;
        for (const auto& n : now) {
            for (const auto& l : g_pad.last) {
                if (n.id == l.id)
                    moves.emplace_back((n.x - l.x) / g_pad.resX, (n.y - l.y) / g_pad.resY);
            }
        }
        const size_t KEEP = g_swipe.fingers ? std::min<size_t>(g_swipe.fingers, moves.size()) : moves.size();
        std::ranges::partial_sort(moves, moves.begin() + KEEP, std::ranges::greater{}, [](const Vector2D& v) { return v.size(); });
        Vector2D mean;
        for (size_t i = 0; i < KEEP; i++)
            mean = mean + moves[i] / KEEP;
        if (KEEP)
            follow((g_swipe.gain.x * mean.x + g_swipe.gain.y * mean.y) / pageMm() * swipeDistance(), timeUs);
    }
    g_pad.last = std::move(now);
}

void padEvent(const input_event& ev) {
    if (ev.type == EV_SYN) {
        if (ev.code == SYN_DROPPED)
            g_pad.dropped = true;
        else if (ev.code == SYN_REPORT && g_pad.dropped)
            resyncPad();
        else if (ev.code == SYN_REPORT)
            padFrame(sc<uint32_t>(sc<uint64_t>(ev.input_event_sec) * 1000000U + ev.input_event_usec));
        return;
    }
    if (g_pad.dropped || ev.type != EV_ABS)
        return;
    if (ev.code == ABS_MT_SLOT) {
        g_pad.slot = ev.value;
        return;
    }
    if (g_pad.slot < 0 || sc<size_t>(g_pad.slot) >= g_pad.slots.size())
        return;
    auto& s = g_pad.slots[g_pad.slot];
    if (ev.code == ABS_MT_TRACKING_ID)
        s.id = ev.value;
    else if (ev.code == ABS_MT_POSITION_X)
        s.x = ev.value;
    else if (ev.code == ABS_MT_POSITION_Y)
        s.y = ev.value;
}

bool drainPad() {
    std::array<input_event, 64> buf;
    while (g_pad.fd >= 0) {
        const ssize_t N = read(g_pad.fd, buf.data(), sizeof(buf));
        if (N < 0 && errno == EINTR)
            continue;
        if (N < 0 && errno == EAGAIN)
            return true;
        if (N <= 0) {
            closePad();
            return false;
        }
        for (ssize_t i = 0; i < N / sc<ssize_t>(sizeof(input_event)) && g_pad.fd >= 0; i++)
            padEvent(buf[i]);
    }
    return false;
}

int onPadReadable(int, uint32_t mask, void*) {
    if (mask & (WL_EVENT_HANGUP | WL_EVENT_ERROR)) {
        closePad();
        return 0;
    }
    if (drainPad() && !padDriving())
        padWatch(false);
    return 0;
}

bool hasBit(const std::vector<unsigned long>& bits, int n) {
    constexpr int W = sizeof(unsigned long) * 8;
    return sc<size_t>(n / W) < bits.size() && (bits[n / W] >> (n % W)) & 1UL;
}

bool openPad(const std::string& node) {
    const int FD = open(node.c_str(), O_RDONLY | O_NONBLOCK | O_CLOEXEC);
    if (FD < 0)
        return false;

    std::vector<unsigned long> abs((ABS_MAX + 1 + sizeof(unsigned long) * 8 - 1) / (sizeof(unsigned long) * 8));
    input_absinfo              x{}, y{}, slot{};
    clockid_t                  clock = CLOCK_MONOTONIC;
    const bool OK = ioctl(FD, EVIOCGBIT(EV_ABS, abs.size() * sizeof(unsigned long)), abs.data()) >= 0 && hasBit(abs, ABS_MT_SLOT) && hasBit(abs, ABS_MT_TRACKING_ID) &&
        hasBit(abs, ABS_MT_POSITION_X) && hasBit(abs, ABS_MT_POSITION_Y) && ioctl(FD, EVIOCGABS(ABS_MT_POSITION_X), &x) >= 0 && ioctl(FD, EVIOCGABS(ABS_MT_POSITION_Y), &y) >= 0 &&
        ioctl(FD, EVIOCGABS(ABS_MT_SLOT), &slot) >= 0 && x.resolution > 0 && y.resolution > 0 && slot.maximum >= 1 && slot.maximum < 64 && ioctl(FD, EVIOCSCLOCKID, &clock) >= 0;
    auto* source = OK ? wl_event_loop_add_fd(g_pCompositor->m_wlEventLoop, FD, 0, onPadReadable, nullptr) : nullptr;
    if (!source) {
        close(FD);
        return false;
    }

    g_pad        = {};
    g_pad.fd     = FD;
    g_pad.source = source;
    g_pad.node   = node;
    g_pad.slots.resize(slot.maximum + 1);
    g_pad.resX = x.resolution;
    g_pad.resY = y.resolution;
    return true;
}

std::vector<std::string> padNodes() {
    std::vector<std::string> nodes;
    if (g_pad.fd >= 0)
        nodes.push_back(g_pad.node);
    for (const auto& p : g_pInputManager->m_pointers) {
        if (!p || !p->m_isTouchpad || p->isVirtual())
            continue;
        const auto  AQ   = p->aq();
        auto* const DEV  = AQ ? AQ->getLibinputHandle() : nullptr;
        const char* NAME = DEV ? libinput_device_get_sysname(DEV) : nullptr;
        if (NAME && std::ranges::find(nodes, std::string{"/dev/input/"} + NAME) == nodes.end())
            nodes.push_back(std::string{"/dev/input/"} + NAME);
    }
    return nodes;
}

bool padBegin() {
    for (const auto& node : padNodes()) {
        if (g_pad.node != node) {
            closePad();
            if (!openPad(node))
                continue;
        }
        if (!drainPad())
            continue;
        if (!resyncPad()) {
            closePad();
            continue;
        }
        if (g_pad.last.size() >= 2) {
            padWatch(true);
            return true;
        }
    }
    return false;
}

}
