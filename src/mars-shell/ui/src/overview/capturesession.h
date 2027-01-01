#pragma once

#include <QString>
#include <array>
#include <chrono>
#include <cstdint>
#include <optional>
#include <sys/types.h>
#include <vector>

#include "dmabufplanes.h"

struct ext_image_capture_source_v1;
struct ext_image_copy_capture_session_v1;
struct ext_image_copy_capture_frame_v1;
struct gbm_bo;
struct wl_buffer;
class CaptureClient;

class CaptureSession
{
public:
    using Clock = std::chrono::steady_clock;

    CaptureSession(CaptureClient &client, const QString &key, ext_image_capture_source_v1 *source,
                   std::optional<std::chrono::milliseconds> interval);
    ~CaptureSession();
    CaptureSession(const CaptureSession &) = delete;
    CaptureSession &operator=(const CaptureSession &) = delete;

    const QString &key() const { return m_key; }
    std::optional<Clock::time_point> dueAt() const;
    void captureIfDue();
    void release(quint32 id);

    void dmabufDevice(dev_t device);
    void bufferSize(quint32 width, quint32 height);
    void dmabufFormat(quint32 fourcc, const uint64_t *modifiers, size_t count);
    void constraintsDone();
    void stopped();
    void frameReady();
    void frameFailed(bool constraintsChanged);

private:
    struct Buffer
    {
        quint32 id = 0;
        gbm_bo *bo = nullptr;
        wl_buffer *wl = nullptr;
        bool lent = false;
    };
    static constexpr int kBuffers = 3;

    static bool isFree(const Buffer &buffer);
    bool allocate(Buffer &buffer);
    void destroy(Buffer &buffer);
    void retireBuffers();
    void cancelFrame();
    void giveUp(const char *why);
    void startNewConstraints();

    CaptureClient &m_client;
    QString m_key;
    ext_image_capture_source_v1 *m_source;
    ext_image_copy_capture_session_v1 *m_session = nullptr;
    ext_image_copy_capture_frame_v1 *m_frame = nullptr;
    Buffer *m_capturing = nullptr;
    std::optional<std::chrono::milliseconds> m_interval;
    quint32 m_width = 0, m_height = 0, m_fourcc = 0;
    std::vector<uint64_t> m_modifiers;
    bool m_newBatch = true;
    bool m_ready = false;
    std::array<Buffer, kBuffers> m_buffers{};
    std::vector<Buffer> m_retired;
    bool m_gone = false;
    bool m_shotTaken = false;
    std::optional<Clock::time_point> m_lastReady;
};
