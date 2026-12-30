#pragma once

#include <memory>

#include <QObject>
#include <QQmlParserStatus>
#include <QQuickItem>
#include <QQuickWindow>
#include <QtQml/qqmlregistration.h>

#include "surfaceitems.h"

class BackgroundEffect;

class AppSurface : public SurfaceItems, public QQmlParserStatus
{
    Q_OBJECT
    QML_ELEMENT
    Q_INTERFACES(QQmlParserStatus)
    Q_PROPERTY(QString name READ name WRITE setName NOTIFY nameChanged)
    Q_PROPERTY(QString appId MEMBER m_appId NOTIFY appIdChanged)
    Q_PROPERTY(QString title READ title WRITE setTitle NOTIFY titleChanged)
    Q_PROPERTY(int implicitWidth READ implicitWidth WRITE setImplicitWidth NOTIFY sizeChanged)
    Q_PROPERTY(int implicitHeight READ implicitHeight WRITE setImplicitHeight NOTIFY sizeChanged)
    Q_PROPERTY(
        bool blurAreasOnly READ blurAreasOnly WRITE setBlurAreasOnly NOTIFY blurAreasOnlyChanged)
    Q_PROPERTY(int minimumWidth READ minimumWidth WRITE setMinimumWidth NOTIFY limitsChanged)
    Q_PROPERTY(int minimumHeight READ minimumHeight WRITE setMinimumHeight NOTIFY limitsChanged)
    Q_PROPERTY(int maximumWidth READ maximumWidth WRITE setMaximumWidth NOTIFY limitsChanged)
    Q_PROPERTY(int maximumHeight READ maximumHeight WRITE setMaximumHeight NOTIFY limitsChanged)
    Q_PROPERTY(int moveBand MEMBER m_moveBand NOTIFY moveBandChanged)
    Q_PROPERTY(bool incubatesInFrames MEMBER m_incubatesInFrames NOTIFY incubatesInFramesChanged)
    Q_PROPERTY(int width READ width NOTIFY sizeChanged)
    Q_PROPERTY(int height READ height NOTIFY sizeChanged)
    Q_PROPERTY(bool shown READ shown WRITE setShown NOTIFY shownChanged)
    Q_PROPERTY(bool active READ active NOTIFY activeChanged)
    Q_PROPERTY(QQuickWindow *window READ window NOTIFY windowChanged)
public:
    explicit AppSurface(QObject *parent = nullptr);
    ~AppSurface() override;

    QString name() const { return m_name; }
    void setName(const QString &n);
    QString title() const { return m_title; }
    void setTitle(const QString &t);
    int implicitWidth() const { return m_size.width(); }
    int implicitHeight() const { return m_size.height(); }
    void setImplicitWidth(int w);
    void setImplicitHeight(int h);
    bool blurAreasOnly() const { return m_blurAreasOnly; }
    void setBlurAreasOnly(bool only);
    int minimumWidth() const { return m_minimum.width(); }
    int minimumHeight() const { return m_minimum.height(); }
    int maximumWidth() const { return m_maximum.width(); }
    int maximumHeight() const { return m_maximum.height(); }
    void setMinimumWidth(int w);
    void setMinimumHeight(int h);
    void setMaximumWidth(int w);
    void setMaximumHeight(int h);
    int width() const;
    int height() const;
    bool shown() const { return m_shown; }
    void setShown(bool s);
    bool active() const;
    QQuickWindow *window() const { return m_window; }

    Q_INVOKABLE void raise(const QString &activationToken = {});
    Q_INVOKABLE void fitToFocusedOutput(QSize wanted, QSize least, double mostShare, QSize room);

    void classBegin() override {}
    void componentComplete() override;

Q_SIGNALS:
    void nameChanged();
    void appIdChanged();
    void titleChanged();
    void sizeChanged();
    void limitsChanged();
    void blurAreasOnlyChanged();
    void moveBandChanged();
    void incubatesInFramesChanged();
    void shownChanged();
    void activeChanged();
    void windowChanged();
    void closed();
    void menuAsked(QPointF at);
#if defined(Q_OS_WASM)
    void pressedAt(QPointF at);
#endif

protected:
    bool eventFilter(QObject *o, QEvent *e) override;

private:
    void sync();
    void createWindow();
    void destroyWindow();
    void setLimit(int &member, int value);

    QString m_name, m_appId, m_title;
    QSize m_size{800, 600};
    QSize m_last;
    QSize m_minimum{0, 0};
    static constexpr int kLargestWindowSide = (1 << 24) - 1;
    QSize m_maximum{kLargestWindowSide, kLargestWindowSide};
    int m_moveBand = 0;
    bool m_shown = false, m_complete = false, m_blurAreasOnly = false;
    bool m_incubatesInFrames = false;
    QQuickWindow *m_window = nullptr;
    std::unique_ptr<BackgroundEffect> m_background;
};
