#include "videostream.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QMutexLocker>
#include <QStringList>
#include <array>
#include <chrono>
#include <cstdio>
#include <fcntl.h>
#include <unistd.h>
#include <utility>

#include <gst/video/video.h>

namespace {

constexpr std::chrono::milliseconds kRetryAfterError{500};
constexpr const char *kCameraPreviewCaps =
    "video/x-raw,format=NV12,width=960,height=1080,framerate=0/1";
constexpr std::chrono::milliseconds kCodeStaysFor{1500};
constexpr const char *kCodeReader =
    "tee name=both both. ! queue leaky=downstream max-size-buffers=1 ! videorate drop-only=true ! "
    "video/x-raw,framerate=8/1 ! videocrop bottom=540 ! zbar ! "
    "fakesink sync=false enable-last-sample=false "
    "both. ! queue leaky=downstream max-size-buffers=1 ! ";
constexpr std::array<QLatin1StringView, 4> kOpaqueRgbFourccs{
    QLatin1StringView("XB24"), QLatin1StringView("AB24"), QLatin1StringView("XR24"),
    QLatin1StringView("AR24")};

void startGstreamer()
{
    static const bool started = [] {
        gst_init(nullptr, nullptr);
        return true;
    }();
    Q_UNUSED(started);
}

const char *directionName(VideoStream::Direction direction)
{
    switch (direction) {
    case VideoStream::Direction::Upright:
        return "identity";
    case VideoStream::Direction::TurnedLeft:
        return "90l";
    case VideoStream::Direction::UpsideDown:
        return "180";
    case VideoStream::Direction::TurnedRight:
        return "90r";
    case VideoStream::Direction::Mirrored:
        return "horiz";
    }
    return "identity";
}

bool hasElement(const char *name)
{
    GstElementFactory *factory = gst_element_factory_find(name);
    if (!factory)
        return false;
    gst_object_unref(factory);
    return true;
}

QStringList opaqueRgbDrmFormats(const GstStructure *structure)
{
    const GValue *listed = gst_structure_get_value(structure, "drm-format");
    if (!listed || !GST_VALUE_HOLDS_LIST(listed))
        return {};
    QStringList found;
    for (guint i = 0; i < gst_value_list_get_size(listed); ++i) {
        const QString format =
            QString::fromLatin1(g_value_get_string(gst_value_list_get_value(listed, i)));
        const QString fourcc = format.section(u':', 0, 0);
        for (const QLatin1StringView opaque : kOpaqueRgbFourccs)
            if (fourcc == opaque)
                found << u'"' + format + u'"';
    }
    return found;
}

QByteArray gpuFrameCaps()
{
    if (!hasElement("vah264dec"))
        return {};
    GstElementFactory *factory = gst_element_factory_find("vapostproc");
    if (!factory)
        return {};
    QStringList formats;
    for (const GList *item = gst_element_factory_get_static_pad_templates(factory); item;
         item = item->next) {
        auto *pad = static_cast<GstStaticPadTemplate *>(item->data);
        if (pad->direction != GST_PAD_SRC)
            continue;
        GstCaps *caps = gst_static_pad_template_get_caps(pad);
        for (guint i = 0; i < gst_caps_get_size(caps); ++i)
            formats += opaqueRgbDrmFormats(gst_caps_get_structure(caps, i));
        gst_caps_unref(caps);
    }
    gst_object_unref(factory);
    if (formats.isEmpty())
        return {};
    return "video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format=(string){" +
           formats.join(QStringLiteral(", ")).toLatin1() + "}";
}

const QByteArray &gpuCaps()
{
    static const QByteArray caps = gpuFrameCaps();
    return caps;
}

}

VideoStream::VideoStream(QObject *parent) : QObject(parent)
{
    startGstreamer();
    m_retry.setSingleShot(true);
    connect(&m_retry, &QTimer::timeout, this, &VideoStream::open);
    m_codeInView.setSingleShot(true);
    m_codeInView.setInterval(kCodeStaysFor);
    connect(&m_codeInView, &QTimer::timeout, this, &VideoStream::codeGone);
    connect(&m_pipeWatch, &QFileSystemWatcher::directoryChanged, this, [this] {
        if (!m_pipeline && QFileInfo::exists(m_path))
            open();
    });
    connect(&m_want, &CameraWant::offered, this, &VideoStream::previewOffered);
    connect(&m_want, &CameraWant::withdrawn, this, &VideoStream::previewWithdrawn);
}

VideoStream::~VideoStream()
{
    stop();
}

void VideoStream::play(const QString &source)
{
    const bool camera = source.startsWith(kCameraSource);
    if (source == m_source && (m_pipeline || camera))
        return;
    stop();
    m_source = source;
    m_camera = camera;
    if (m_camera) {
        m_want.hold(source.mid(kCameraSource.size()));
        return;
    }
    m_path = source;
    open();
}

void VideoStream::stop()
{
    close();
    m_source.clear();
    m_path.clear();
    m_camera = false;
    m_want.letGo();
    if (!m_pipeWatch.directories().isEmpty())
        m_pipeWatch.removePaths(m_pipeWatch.directories());
}

void VideoStream::previewOffered(const QString &path)
{
    if (!m_camera)
        return;
    close();
    m_path = path;
    open();
}

void VideoStream::previewWithdrawn()
{
    close();
    m_path.clear();
    if (!m_pipeWatch.directories().isEmpty())
        m_pipeWatch.removePaths(m_pipeWatch.directories());
}

void VideoStream::setPaused(bool paused)
{
    if (paused == m_paused)
        return;
    m_paused = paused;
    if (m_pipeline)
        gst_element_set_state(m_pipeline, m_paused ? GST_STATE_PAUSED : GST_STATE_PLAYING);
}

void VideoStream::setDirection(Direction direction)
{
    if (direction == m_direction)
        return;
    m_direction = direction;
    if (!m_pipeline)
        return;
    GstElement *turn = gst_bin_get_by_name(GST_BIN(m_pipeline), "turn");
    gst_util_set_object_arg(G_OBJECT(turn), "video-direction", directionName(m_direction));
    gst_object_unref(turn);
}

void VideoStream::setReadsCodes(bool readsCodes)
{
    if (readsCodes == m_readsCodes)
        return;
    m_readsCodes = readsCodes;
    if (!m_pipeline)
        return;
    close();
    open();
}

GstSample *VideoStream::takeNewest()
{
    const QMutexLocker locked(&m_newestLock);
    m_told = false;
    return std::exchange(m_newest, nullptr);
}

QByteArray VideoStream::pipelineFrom(const QByteArray &source, bool paced) const
{
    const QByteArray sink = QByteArray(" ! appsink name=sink max-buffers=1 drop=true sync=") +
                            (paced ? "true" : "false") + " enable-last-sample=false";
    const QByteArray direction = directionName(m_direction);
    if (!gpuCaps().isEmpty())
        return source + "vapostproc name=turn video-direction=" + direction + " ! " + gpuCaps() +
               sink;
    return source + "videoconvert ! videoflip name=turn video-direction=" + direction +
           " ! videoconvert ! video/x-raw,format=RGBx" + sink;
}

bool VideoStream::openPipe()
{
    m_fd = ::open(QFile::encodeName(m_path).constData(), O_RDWR | O_NONBLOCK | O_CLOEXEC);
    if (m_fd < 0) {
        waitForPipe();
        return false;
    }
    ::fcntl(m_fd, F_SETFL, ::fcntl(m_fd, F_GETFL) & ~O_NONBLOCK);
    return true;
}

bool VideoStream::previewThere()
{
    if (QFileInfo::exists(m_path))
        return true;
    waitForPipe();
    return false;
}

QByteArray VideoStream::sourceElements(bool file) const
{
    if (m_camera)
        return QByteArray("shmsrc name=shm is-live=true do-timestamp=true ! ") +
               kCameraPreviewCaps + " ! " + (m_readsCodes ? kCodeReader : "");
    if (file)
        return "filesrc name=file ! decodebin ! ";
    const QByteArray pipeDecoder = gpuCaps().isEmpty() ? "decodebin ! " : "vah264dec ! ";
    return "fdsrc fd=" + QByteArray::number(m_fd) + " ! h264parse ! " + pipeDecoder;
}

void VideoStream::open()
{
    if (m_path.isEmpty() || m_pipeline)
        return;
    const bool file = !m_camera && QFileInfo(m_path).isFile();
    if (m_camera ? !previewThere() : !file && !openPipe())
        return;
    GError *error = nullptr;
    m_pipeline = gst_parse_launch(pipelineFrom(sourceElements(file), file).constData(), &error);
    if (error) {
        std::fprintf(stderr, "mars-ui: video: %s\n", error->message);
        g_error_free(error);
    }
    if (!m_pipeline) {
        close();
        return;
    }
    ++m_generation;
    if (file) {
        GstElement *source = gst_bin_get_by_name(GST_BIN(m_pipeline), "file");
        g_object_set(source, "location", QFile::encodeName(m_path).constData(), nullptr);
        gst_object_unref(source);
    }
    if (m_camera) {
        GstElement *shm = gst_bin_get_by_name(GST_BIN(m_pipeline), "shm");
        g_object_set(shm, "socket-path", QFile::encodeName(m_path).constData(), nullptr);
        gst_object_unref(shm);
    }
    GstElement *sink = gst_bin_get_by_name(GST_BIN(m_pipeline), "sink");
    GstAppSinkCallbacks callbacks{};
    callbacks.new_sample = &VideoStream::sampleReady;
    callbacks.new_preroll = &VideoStream::prerollReady;
    callbacks.propose_allocation = &VideoStream::allocationAsked;
    gst_app_sink_set_callbacks(GST_APP_SINK(sink), &callbacks, this, nullptr);
    gst_object_unref(sink);
    GstBus *bus = gst_element_get_bus(m_pipeline);
    gst_bus_set_sync_handler(bus, &VideoStream::busMessage, this, nullptr);
    gst_object_unref(bus);
    gst_element_set_state(m_pipeline, m_paused ? GST_STATE_PAUSED : GST_STATE_PLAYING);
}

void VideoStream::waitForPipe()
{
    const QString folder = QFileInfo(m_path).absolutePath();
    if (!m_camera)
        QDir().mkpath(folder);
    if (!m_pipeWatch.directories().contains(folder) && !m_pipeWatch.addPath(folder))
        m_retry.start(kRetryAfterError);
}

void VideoStream::close()
{
    m_retry.stop();
    if (m_codeInView.isActive()) {
        m_codeInView.stop();
        Q_EMIT codeGone();
    }
    if (m_pipeline) {
        gst_element_set_state(m_pipeline, GST_STATE_NULL);
        gst_object_unref(m_pipeline);
        m_pipeline = nullptr;
    }
    if (m_fd >= 0) {
        ::close(m_fd);
        m_fd = -1;
    }
    ++m_generation;
    if (GstSample *dropped = takeNewest())
        gst_sample_unref(dropped);
}

void VideoStream::failed(quint64 generation, const QString &why)
{
    if (generation != m_generation || m_path.isEmpty())
        return;
    std::fprintf(stderr, "mars-ui: video %s: %s\n", qPrintable(m_path), qPrintable(why));
    close();
    if (!QFileInfo(m_path).isFile())
        m_retry.start(kRetryAfterError);
}

void VideoStream::playAgain(quint64 generation)
{
    if (generation != m_generation || !m_pipeline)
        return;
    gst_element_seek_simple(m_pipeline, GST_FORMAT_TIME,
                            GstSeekFlags(GST_SEEK_FLAG_FLUSH | GST_SEEK_FLAG_KEY_UNIT), 0);
}

void VideoStream::sawFrame(quint64 generation, QSize size)
{
    if (generation == m_generation)
        Q_EMIT frameArrived(size);
}

void VideoStream::sawCode(quint64 generation, const QString &text)
{
    if (generation != m_generation)
        return;
    m_codeInView.start();
    Q_EMIT codeSeen(text);
}

QString VideoStream::codeIn(GstMessage *message)
{
    const GstStructure *found = gst_message_get_structure(message);
    if (!found || !gst_structure_has_name(found, "barcode") ||
        qstrcmp(gst_structure_get_string(found, "type"), "QR-Code") != 0)
        return {};
    return QString::fromUtf8(gst_structure_get_string(found, "symbol"));
}

void VideoStream::keep(GstSample *sample)
{
    const GstStructure *shape = gst_caps_get_structure(gst_sample_get_caps(sample), 0);
    int width = 0;
    int height = 0;
    gst_structure_get_int(shape, "width", &width);
    gst_structure_get_int(shape, "height", &height);
    bool tell = false;
    {
        const QMutexLocker locked(&m_newestLock);
        if (m_newest)
            gst_sample_unref(m_newest);
        m_newest = sample;
        tell = !std::exchange(m_told, true);
    }
    if (!tell)
        return;
    const quint64 generation = m_generation;
    QMetaObject::invokeMethod(
        this, [this, generation, size = QSize(width, height)] { sawFrame(generation, size); },
        Qt::QueuedConnection);
}

GstFlowReturn VideoStream::sampleReady(GstAppSink *sink, gpointer self)
{
    if (GstSample *sample = gst_app_sink_pull_sample(sink))
        static_cast<VideoStream *>(self)->keep(sample);
    return GST_FLOW_OK;
}

GstFlowReturn VideoStream::prerollReady(GstAppSink *sink, gpointer self)
{
    if (GstSample *sample = gst_app_sink_pull_preroll(sink))
        static_cast<VideoStream *>(self)->keep(sample);
    return GST_FLOW_OK;
}

gboolean VideoStream::allocationAsked(GstAppSink *, GstQuery *query, gpointer)
{
    gst_query_add_allocation_meta(query, GST_VIDEO_META_API_TYPE, nullptr);
    return TRUE;
}

GstBusSyncReply VideoStream::busMessage(GstBus *, GstMessage *message, gpointer self)
{
    auto *stream = static_cast<VideoStream *>(self);
    if (GST_MESSAGE_TYPE(message) == GST_MESSAGE_EOS) {
        const quint64 generation = stream->m_generation;
        QMetaObject::invokeMethod(
            stream, [stream, generation] { stream->playAgain(generation); }, Qt::QueuedConnection);
        return GST_BUS_DROP;
    }
    if (GST_MESSAGE_TYPE(message) == GST_MESSAGE_ELEMENT) {
        const quint64 generation = stream->m_generation;
        if (const QString text = codeIn(message); !text.isEmpty())
            QMetaObject::invokeMethod(
                stream, [stream, generation, text] { stream->sawCode(generation, text); },
                Qt::QueuedConnection);
        return GST_BUS_DROP;
    }
    if (GST_MESSAGE_TYPE(message) != GST_MESSAGE_ERROR)
        return GST_BUS_DROP;
    GError *error = nullptr;
    gst_message_parse_error(message, &error, nullptr);
    const QString why = QString::fromUtf8(error ? error->message : "decoding stopped");
    g_clear_error(&error);
    const quint64 generation = stream->m_generation;
    QMetaObject::invokeMethod(
        stream, [stream, generation, why] { stream->failed(generation, why); },
        Qt::QueuedConnection);
    return GST_BUS_DROP;
}
