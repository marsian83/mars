#pragma once

#include <QByteArray>
#include <QFileSystemWatcher>
#include <QLocalSocket>
#include <QObject>
#include <QString>
#include <QTimer>
#include <chrono>

class CameraWant : public QObject
{
    Q_OBJECT
public:
    explicit CameraWant(QObject *parent = nullptr);

    void hold(const QString &camera);
    void letGo();

Q_SIGNALS:
    void offered(const QString &previewPath);
    void withdrawn();

private:
    void reach();
    void asked();
    void heard();
    void dropped();
    void backOff();
    void watchService();

    QString m_camera;
    QLocalSocket m_link;
    QFileSystemWatcher m_folderWatch;
    QTimer m_retry;
    std::chrono::milliseconds m_retryAfter;
    QByteArray m_unread;
    bool m_connected = false;
    bool m_controlThere = false;
    bool m_offered = false;
};
