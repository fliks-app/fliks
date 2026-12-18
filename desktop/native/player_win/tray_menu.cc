// The tray menu as a Win32 popup menu, which Windows draws in its own style; Electron's menus are
// drawn by Chromium and look nothing like the rest of the taskbar.
#include <napi.h>

#include <windows.h>

#include <string>
#include <utility>
#include <vector>

namespace {

// The menu needs a foreground owner created on the thread that tracks it to close on an outside click.
HWND CreateOwner() {
  static const bool registered = [] {
    WNDCLASSW wc{};
    wc.lpfnWndProc = DefWindowProcW;
    wc.hInstance = GetModuleHandleW(nullptr);
    wc.lpszClassName = L"FliksTrayMenuOwner";
    RegisterClassW(&wc);
    return true;
  }();
  (void)registered;
  return CreateWindowExW(WS_EX_TOOLWINDOW, L"FliksTrayMenuOwner", L"", WS_POPUP, 0, 0, 0, 0, nullptr, nullptr,
                         GetModuleHandleW(nullptr), nullptr);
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

// Runs the menu on a pool thread so the main thread keeps serving its event loop meanwhile.
class MenuWorker : public Napi::AsyncWorker {
 public:
  MenuWorker(Napi::Env env, std::vector<std::wstring> labels)
      : Napi::AsyncWorker(env), deferred_(Napi::Promise::Deferred::New(env)), labels_(std::move(labels)) {}

  Napi::Promise Promise() { return deferred_.Promise(); }

  void Execute() override {
    FollowSystemTheme();
    HMENU menu = CreatePopupMenu();
    for (size_t i = 0; i < labels_.size(); i++) AppendMenuW(menu, MF_STRING, i + 1, labels_[i].c_str());

    POINT cursor;
    GetCursorPos(&cursor);
    HWND owner = CreateOwner();
    SetForegroundWindow(owner);
    chosen_ = TrackPopupMenuEx(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, cursor.x, cursor.y, owner,
                               nullptr);
    // Without it the next open can close at once (documented TrackPopupMenu quirk).
    PostMessageW(owner, WM_NULL, 0, 0);
    DestroyMenu(menu);
    DestroyWindow(owner);
  }

  void OnOK() override { deferred_.Resolve(Napi::Number::New(Env(), chosen_ - 1)); }
  void OnError(const Napi::Error& e) override { deferred_.Reject(e.Value()); }

 private:
  Napi::Promise::Deferred deferred_;
  std::vector<std::wstring> labels_;
  int chosen_ = 0;
};

}  // namespace

// popupMenu(labels: string[]): resolves to the index of the chosen label, -1 when dismissed.
Napi::Value PopupMenu(const Napi::CallbackInfo& info) {
  Napi::Array labels = info[0].As<Napi::Array>();
  std::vector<std::wstring> wide;
  for (uint32_t i = 0; i < labels.Length(); i++) wide.push_back(Wide(labels.Get(i).As<Napi::String>().Utf8Value()));
  auto* worker = new MenuWorker(info.Env(), std::move(wide));
  Napi::Promise promise = worker->Promise();
  worker->Queue();
  return promise;
}
