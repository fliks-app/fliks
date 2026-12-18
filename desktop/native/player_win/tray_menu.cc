// The tray menu as a Win32 popup menu, which Windows draws in its own style; Electron's menus are
// drawn by Chromium and look nothing like the rest of the taskbar.
#include <napi.h>

#include <windows.h>

#include <string>

namespace {

// The menu needs a foreground owner on this thread to close on an outside click.
HWND Owner() {
  static HWND hwnd = [] {
    WNDCLASSW wc{};
    wc.lpfnWndProc = DefWindowProcW;
    wc.hInstance = GetModuleHandleW(nullptr);
    wc.lpszClassName = L"FliksTrayMenuOwner";
    RegisterClassW(&wc);
    return CreateWindowExW(WS_EX_TOOLWINDOW, wc.lpszClassName, L"", WS_POPUP, 0, 0, 0, 0, nullptr, nullptr,
                           wc.hInstance, nullptr);
  }();
  return hwnd;
}

// Dark menus with the system theme: uxtheme ordinals 135/136, absent before Windows 10 1903.
void FollowSystemTheme() {
  static bool done = [] {
    HMODULE ux = LoadLibraryExW(L"uxtheme.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    auto setMode = ux ? reinterpret_cast<int(WINAPI*)(int)>(GetProcAddress(ux, MAKEINTRESOURCEA(135))) : nullptr;
    auto flush = ux ? reinterpret_cast<void(WINAPI*)()>(GetProcAddress(ux, MAKEINTRESOURCEA(136))) : nullptr;
    if (setMode && flush) {
      setMode(1);  // AllowDark: follow the system setting.
      flush();
    }
    return true;
  }();
  (void)done;
}

std::wstring Wide(const std::string& s) {
  std::wstring w(MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), nullptr, 0), L'\0');
  MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), w.data(), static_cast<int>(w.size()));
  return w;
}

}  // namespace

// popupMenu(labels: string[]): the index of the chosen label, -1 when dismissed. Blocks until the menu closes.
Napi::Value PopupMenu(const Napi::CallbackInfo& info) {
  Napi::Array labels = info[0].As<Napi::Array>();
  FollowSystemTheme();
  HMENU menu = CreatePopupMenu();
  for (uint32_t i = 0; i < labels.Length(); i++)
    AppendMenuW(menu, MF_STRING, i + 1, Wide(labels.Get(i).As<Napi::String>().Utf8Value()).c_str());

  POINT cursor;
  GetCursorPos(&cursor);
  HWND owner = Owner();
  SetForegroundWindow(owner);
  int chosen = TrackPopupMenuEx(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, cursor.x, cursor.y, owner,
                                nullptr);
  // Without it the next open can close at once (documented TrackPopupMenu quirk).
  PostMessageW(owner, WM_NULL, 0, 0);
  DestroyMenu(menu);
  return Napi::Number::New(info.Env(), chosen - 1);
}
