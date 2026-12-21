#include "src/cli.h"
#include "src/settings.h"
#include "src/synccontroller.h"
#include <QApplication>
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QThread>
#include <cassert>
#include <iostream>

class Wireless : public QObject {
  Q_OBJECT
Q_SIGNALS:
  void networkConnected();
};
static Wireless wireless;
static QWidget *view;
static QString errorTitle;
static int dialogs;
extern "C" void nh_log(const char *, ...) {}
MainWindowController *(*MainWindowController__sharedInstance)() = []() -> QObject * { return &wireless; };
QWidget *(*MainWindowController__currentView)(MainWindowController *) = [](QObject *) { return view; };
QWidget *(*MainWindowController__viewWithObjectName)(MainWindowController *, const QString &) =
    [](QObject *, const QString &) -> QWidget * { return nullptr; };
WirelessManager *(*WirelessManager__sharedInstance)() = []() -> QObject * { return &wireless; };
WirelessWorkflowManager *(*WirelessWorkflowManager__sharedInstance)() = []() -> QObject * { return &wireless; };
bool (*WirelessWorkflowManager__isInternetAccessible)(WirelessWorkflowManager *) = [](QObject *) { return true; };
void (*WirelessWorkflowManager__connectWirelessSilently)(WirelessWorkflowManager *) = [](QObject *) {};
void (*WirelessWorkflowManager__connectWireless)(WirelessWorkflowManager *, bool, bool) = [](QObject *, bool, bool) {};
int (*ReadingView__getCalculatedReadProgress)(QWidget *) = [](QWidget *) { return 43; };
QString getDeviceModel() { return "Test"; }
PowerTimer *construct_PowerTimer(const QString &, QObject *parent) { return new QObject(parent); }
int (*PowerTimer__timeRemaining)(PowerTimer *) = [](QObject *) { return 1000; };
void (*PowerTimer__fireAt)(PowerTimer *, const QDateTime &) = [](QObject *, const QDateTime &) {};
ConfirmationDialog *(*ConfirmationDialogFactory__getConfirmationDialog)(QWidget *) = [](QWidget *parent) {
  ++dialogs;
  return new QDialog(parent);
};
void (*ConfirmationDialog__showCloseButton)(ConfirmationDialog *, bool) = [](QDialog *, bool) {};
void (*ConfirmationDialog__setText)(ConfirmationDialog *, const QString &) = [](QDialog *, const QString &) {};
void (*ConfirmationDialog__setTitle)(ConfirmationDialog *, const QString &) = [](QDialog *, const QString &title) {
  errorTitle = title;
};
void (*ConfirmationDialog__setAcceptButtonText)(ConfirmationDialog *, const QString &) = [](QDialog *,
                                                                                            const QString &) {};
void (*ConfirmationDialog__setRejectButtonText)(ConfirmationDialog *, const QString &) = [](QDialog *,
                                                                                            const QString &) {};
void (*ConfirmationDialogFactory__showErrorDialog)(const QString &, const QString &) = [](const QString &title,
                                                                                          const QString &) {
  ++dialogs;
  errorTitle = title;
};
QString describeBookError(const QString &, const QString &message) { return message; }
void showBookErrorDialog(const QString &, const QString &) {
  ++dialogs;
  errorTitle = Settings::getInstance()->serviceName();
}

static void waitFor(const std::function<bool()> &done) {
  QElapsedTimer timer;
  timer.start();
  while (!done() && timer.elapsed() < 2000) {
    QApplication::processEvents();
    QThread::msleep(1);
  }
  assert(done());
}
static void executable(const QString &code, bool executable = true) {
  QFile file(Files::cli);
  assert(file.open(QIODevice::WriteOnly | QIODevice::Truncate));
  file.write(code.toUtf8());
  file.close();
  file.setPermissions(QFile::ReadOwner | QFile::WriteOwner | (executable ? QFile::ExeOwner : QFile::Permissions()));
}
int main(int argc, char **argv) {
  QApplication app(argc, argv);
  QWidget window;
  view = &window;
  QDir().mkpath(Files::adds_directory);
  QSettings config(Files::config, QSettings::IniFormat);
  config.setValue("provider", "dual");
  config.setValue("access_token", "test");
  config.setValue("readwise_token", "test");
  config.setValue("retry_on_network", true);
  config.sync();
  const QString scenario = argc > 1 ? argv[1] : "missing";
  if (scenario == "network-retry") {
    executable("#!/bin/sh\ncase \"$*\" in\n*hardcover*) echo '{\"kind\":\"Error\","
               "\"error_code\":\"Network\",\"message\":\"Unavailable\"}'; exit 1;;\nesac\n");
    SyncQueue hardcover(false), readwise(true);
    hardcover.updateReadProgress("retry");
    readwise.updateReadProgress("retry");
    hardcover.run("retry");
    readwise.run("retry");
    waitFor([&] { return !hardcover.running && !readwise.running; });
    assert(hardcover.failed && !readwise.failed);
    assert(readwise.getProgress().isEmpty());
    assert(hardcover.getProgress().value("retry") == 43);
    assert(Settings::getInstance()->getLastProgress("retry", false) == 0);
    assert(Settings::getInstance()->getLastProgress("retry", true) == 43);
    assert(dialogs == 0);
    executable("#!/bin/sh\nexit 0\n");
    wireless.networkConnected();
    assert(hardcover.running && !readwise.running);
    waitFor([&] { return !hardcover.running; });
    assert(!hardcover.failed);
    assert(Settings::getInstance()->getLastProgress("retry", false) == 43);
  } else if (scenario == "book-link") {
    // A sync reports the resolved book: it is stored per service, never passed
    // to response() (getUserBook expects only a UserBook), and a later report
    // without a field clears that field instead of keeping a stale value.
    Settings *settings = Settings::getInstance();
    settings->setLinkedId("book", "28722", false);
    auto run = [&](const QString &json) {
      executable("#!/bin/sh\necho '" + json + "'\necho '{\"kind\":\"UserBook\",\"user_book_id\":1,\"status_id\":2,"
                 "\"review_has_spoilers\":false,\"sponsored_review\":false}'\n");
      int responses = 0, successes = 0;
      CLI *cli = CLI::update("book", 43, true, false);
      QObject::connect(cli, &CLI::response, [&](Messages message) {
        assert(message.isUserBook());
        ++responses;
      });
      QObject::connect(cli, &CLI::success, [&] { ++successes; });
      waitFor([&] { return successes > 0; });
      assert(responses == 1);
    };
    run("{\"kind\":\"BookLink\",\"service\":\"hardcover\",\"content_id\":\"other/book\",\"book_id\":28722,"
        "\"edition_id\":31245012,\"title\":\"Frankenstein\",\"author\":\"Mary Shelley\",\"format\":\"Ebook\","
        "\"publisher\":\"Penguin\",\"release_date\":\"2018-05-01\",\"isbn\":\"9781503290280\"}");
    QVariantMap link = settings->getBookLink("other/book", false);
    assert(link.value("title") == "Frankenstein" && link.value("publisher") == "Penguin");
    assert(link.value("book_id").toLongLong() == 28722 && link.value("edition_id").toLongLong() == 31245012);
    assert(!link.contains("linked_id"));
    assert(QDateTime::fromString(link.value("saved_at").toString(), Qt::ISODate).isValid());
    assert(settings->getBookLink("other/book", true).isEmpty());
    run("{\"kind\":\"BookLink\",\"service\":\"hardcover\",\"content_id\":\"book\",\"book_id\":28722,"
        "\"title\":\"Frankenstein\"}");
    assert(settings->getBookLink("book", false).value("linked_id") == "28722");
    run("{\"kind\":\"BookLink\",\"service\":\"readwise\",\"content_id\":\"other/book\",\"book_id\":8260170,"
        "\"title\":\"Frankenstein\"}");
    assert(settings->getBookLink("other/book", true).value("book_id").toLongLong() == 8260170);
    assert(settings->getBookLink("other/book", false).value("publisher") == "Penguin");
    run("{\"kind\":\"BookLink\",\"service\":\"hardcover\",\"content_id\":\"other/book\",\"book_id\":28722,"
        "\"title\":\"Frankenstein\"}");
    link = settings->getBookLink("other/book", false);
    assert(link.value("title") == "Frankenstein" && !link.contains("publisher") && !link.contains("edition_id"));
  } else if (scenario == "missing" || scenario == "not-executable") {
    if (scenario == "not-executable")
      executable("#!/bin/sh\nexit 0\n", false);
    SyncQueue queue(true);
    queue.updateReadProgress("book");
    queue.run("book");
    waitFor([&] { return !queue.running; });
    assert(queue.failed);
    executable("#!/bin/sh\nexit 0\n");
    queue.run("book");
    waitFor([&] { return !queue.running; });
    assert(!queue.failed);
  } else {
    const bool silent = scenario == "silent";
    const QString error = argc > 2 ? argv[2] : "ReadwiseSync";
    if (error == "crash")
      executable("#!/bin/sh\nkill -SEGV $$\n");
    else if (error == "unexpected-exit")
      executable("#!/bin/sh\nexit 12\n");
    else
      executable("#!/bin/sh\necho '{\"kind\":\"Error\",\"error_code\":\"" + error +
                 "\",\"message\":\"Test failure\"}'\nexit 1\n");
    int failures = 0;
    CLI::FailureReason reason = CLI::Error;
    CLI *cli = CLI::update("book", 43, silent, true);
    QObject::connect(cli, &CLI::failure, [&](CLI::FailureReason value) {
      ++failures;
      reason = value;
    });
    waitFor([&] { return failures > 0; });
    assert(failures == 1);
    if (error == "Network")
      assert(reason == CLI::Network);
    if (silent) {
      assert(dialogs == 0);
      for (QWidget *widget : QApplication::topLevelWidgets())
        assert(!qobject_cast<QDialog *>(widget) || !widget->isVisible());
    } else {
      assert(dialogs == 1);
      assert(errorTitle == "Readwise Books");
    }
  }
  std::cout << qPrintable(scenario) << " QProcess OK\n";
}
#include "cliprocess.moc"
