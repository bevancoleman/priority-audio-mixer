// A QApplication for the window.
//
// cxx-qt-lib only wraps QGuiApplication. Qt Labs Platform's tray icon and menus fall back to
// widgets when the desktop does not supply native ones, and a QWidget cannot be made without a
// QApplication ("QWidget: Cannot create a QWidget without QApplication", then an abort). So the
// window starts a QApplication through this small C interface instead.

#include <QtGui/QIcon>
#include <QtWidgets/QApplication>

#include <memory>
#include <string>
#include <vector>

namespace {
// QApplication keeps a reference to argc and a pointer to argv, so both must outlive it.
int g_argc = 0;
std::vector<std::string> g_args;
std::vector<char*> g_argv;
std::unique_ptr<QApplication> g_app;
}

extern "C" {

void
pam_app_new(int argc, const char* const* argv)
{
  g_args.assign(argv, argv + argc);
  g_argv.clear();
  for (auto& arg : g_args) {
    g_argv.push_back(arg.data());
  }
  g_argv.push_back(nullptr);
  g_argc = argc;
  g_app = std::make_unique<QApplication>(g_argc, g_argv.data());
  // The installed icon if the theme has it, else the copy built into the program. The desktop
  // file name is how Wayland ties the window to its launcher entry and icon.
  QApplication::setWindowIcon(QIcon::fromTheme(
    QStringLiteral("priority-audio-mixer"),
    QIcon(QStringLiteral(":/icons/priority-audio-mixer.svg"))));
  QApplication::setDesktopFileName(QStringLiteral("pam-gui"));
}

int
pam_app_exec()
{
  return QApplication::exec();
}

// Call after the QML engine is gone.
void
pam_app_drop()
{
  g_app.reset();
}
}
