// SPDX-License-Identifier: GPL-3.0-or-later
// CardSource ABI from Ryogami 5c8db9c. The installed picker owns the renderer.
#include "cardsource.h"
#include <QQmlExtensionPlugin>
#include <QQuickItem>
#include <QQuickItemGrabResult>
#include <QTemporaryDir>
#include <QStandardPaths>
#include <QFile>
#include <QImage>
#include <QGuiApplication>
#include <QPalette>
#include <QPainter>
#include <QIcon>
#include <QFileInfo>
#include <QSaveFile>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonArray>
#include <QDir>
#include <sys/file.h>

class Windows : public CardSourceNotifier, public CardSource {
    Q_OBJECT
    struct Frame { QString path; QSize size; };
    QStringList keys;
    QHash<QString, Frame> frames;
    QHash<QString, QSharedPointer<QQuickItemGrabResult>> grabs;
    QImage lastImage;
    QString lastKey;
    quint64 generation = 0, serial = 0;
    // Private, transient files in XDG_RUNTIME_DIR for Ryogami's QImageReader.
    QTemporaryDir dir{QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation)
                      + "/hypr-switch-XXXXXX"};
public:
    int cardCount() const override { return keys.size(); }
    QString cardKey(int i) const override { return keys.value(i); }
    int rowOfKey(const QString &key) const override { return keys.indexOf(key); }
    QString cardThumb(int i) const override { return frames.value(cardKey(i)).path; }
    QString cardFullImage(int i) const override { return cardThumb(i); }
    QSizeF cardImageSize(int i) const override {
        return frames.value(cardKey(i), Frame{{}, QSize(16,9)}).size;
    }
    QColor cardFill(int) const override { return {}; }
    unsigned cardBadges(int) const override { return BadgeNone; }
    QString cardPreviewVideo(int) const override { return {}; }
    quint64 cardGeneration() const override { return generation; }
    CardSourceNotifier *cardNotifier() const override { return const_cast<Windows*>(this); }

    // Serialize pointer and keyboard selection with the CLI's Alt-release handler.
    Q_INVOKABLE void selectAddress(const QString &address) {
        const auto path = qEnvironmentVariable("HYPR_SWITCH_SESSION");
        QFile lock(QFileInfo(path).dir().filePath("alt-tab.lock"));
        if (!lock.open(QIODevice::ReadWrite) || flock(lock.handle(), LOCK_EX) != 0) return;
        QFile input(path);
        if (!input.open(QIODevice::ReadOnly)) return;
        auto state = QJsonDocument::fromJson(input.readAll()).object();
        if (state["token"].toString() != qEnvironmentVariable("HYPR_SWITCH_TOKEN")) return;
        const int index = state["windows"].toArray().toVariantList().indexOf(address);
        if (index < 0 || index == state["window_index"].toInt()) return;
        state["window_index"] = index;
        const auto data = QJsonDocument(state).toJson(QJsonDocument::Compact);
        QSaveFile out(path);
        if (out.open(QIODevice::WriteOnly) && out.write(data) == data.size()) out.commit();
    }

    Q_INVOKABLE void reset(const QStringList &order, const QVariantMap &info, QColor surface, QColor text) {
        if (keys == order) return;
        // Show an app identity even when a compositor denies capture.
        for (const auto &key : order) {
            if (frames.contains(key) || !dir.isValid()) continue;
            const auto app = info.value(key).toMap().value("app").toString();
            QImage image(480, 240, QImage::Format_RGB32);
            image.fill(surface);
            QPainter painter(&image);
            const auto fallback = QIcon::fromTheme("application-x-executable");
            const auto icon = QIcon::fromTheme(app.toLower(), fallback);
            icon.paint(&painter, QRect(204, 60, 72, 72));
            auto font = painter.font();
            font.setPixelSize(18);
            painter.setFont(font);
            painter.setPen(text);
            painter.drawText(QRect(16, 144, 448, 36), Qt::AlignCenter,
                             painter.fontMetrics().elidedText(app, Qt::ElideRight, 448));
            painter.end();
            const auto path = dir.filePath(QString::number(++serial) + ".png");
            if (image.save(path)) frames.insert(key, {path, image.size()});
        }
        keys = order;
        ++generation;
        emit cardsChanged();
    }
    Q_INVOKABLE void capture(const QString &key, QQuickItem *item) {
        if (!dir.isValid() || !keys.contains(key) || grabs.contains(key) || !item) return;
        const auto grab = item->grabToImage();
        if (!grab) return;
        // Retain the result only until ready or until the picker is destroyed.
        grabs.insert(key, grab);
        connect(grab.data(), &QQuickItemGrabResult::ready, this, [this, key] {
            const auto shot = grabs.take(key);
            if (!shot || !keys.contains(key)) return;
            const auto image = shot->image();
            // Skip texture invalidation and JPEG encoding on static windows.
            if (key == lastKey && image == lastImage) return;
            const auto path = dir.filePath(QString::number(++serial) + ".jpg");
            if (image.isNull() || !image.save(path, "JPEG", 86)) return;
            lastKey = key;
            lastImage = image;
            const auto previous = frames.value(key).path;
            frames.insert(key, {path, image.size()});
            emit cardUpdated(rowOfKey(key));
            if (!previous.isEmpty()) QFile::remove(previous);
        });
    }
};

class Plugin : public QQmlExtensionPlugin {
    Q_OBJECT
    Q_PLUGIN_METADATA(IID QQmlExtensionInterface_iid)
public:
    void registerTypes(const char *uri) override { qmlRegisterType<Windows>(uri, 1, 0, "Windows"); }
};
#include "windows.moc"
