# Standalone App Blueprint: Lightweight Windows Desktop Pet & Quick Utility Companion

**Target Experience:** A crisp, ultra-lightweight pixel-art Windows desktop companion (`< 20 MB` RAM, `~0%` idle CPU) that roams your taskbar and active window edges, reacts visually to system load, and pops out a **quick scratchpad** and **one-click window layout presets** on demand.  
**Delivery Target:** Single standalone, locally run Windows `.exe` with zero background bloat.

---

## 1. Recommended Tech Stack & `.exe` Packaging

### Recommended Stack: C# (.NET 8/9) + WPF (Borderless Transparent Window) or C++ / Rust + Win32 Direct2D
* **Why C# + WPF (or Win32 GDI+/Direct2D) Beats Electron/Unity:**
  * Electron uses `120+ MB` RAM just to render an idle sprite, and Unity/Godot runs a continuous 60fps 3D/2D game loop that burns GPU/battery.
  * A native **C# WPF** transparent window (`AllowsTransparency="True"`, `WindowStyle="None"`, `Topmost="True"`) running a throttled `DispatcherTimer` at **8–12 FPS** consumes **`~15–22 MB` RAM** and **`0.0%–0.2%` CPU**, and compiles cleanly into a single `.exe` (`dotnet publish -r win-x64 --self-contained true -p:PublishSingleFile=true`).

---

## 2. Core Architecture: Keeping Performance Impact Near Zero

1. **Low-FPS Sprite-Sheet Animation Engine (8–12 FPS):**
   * Classic pixel-art companions look *better* at 8–12 FPS than 60 FPS, and cutting frame updates by 6x–8x eliminates CPU overhead.
   * Pre-load a single PNG sprite sheet into memory at startup and slice frames via `CroppedBitmap` (zero disk I/O during runtime).
2. **Automatic Fullscreen Game / Video Hibernation:**
   * Poll `SHQueryUserNotificationState` (`shell32.dll`) every 2 seconds.
   * When `QUNS_RUNNING_D3D_FULL_SCREEN` or `QUNS_BUSY` (fullscreen game or movie) is detected, automatically hide the pet and **stop the animation timer completely** until you exit fullscreen.
3. **Click-Through When Idle (`WS_EX_TRANSPARENT`):**
   * Avoid accidental misclicks during work or gaming: make transparent pixels around the sprite completely click-through (`HitTestVisible` only on non-transparent sprite bounds, or require `Alt + Click` / direct sprite click to interact).

---

## 3. Functional Features (Utility Meets Companion)

### Feature 1: Pop-Out Mini Scratchpad ("Feed Him a Note")
* **Trigger:** Left-click the pet (or hit a global hotkey like `Ctrl + Alt + Space`).
* **Behavior:** A sleek, compact floating card (`280x320px`) unfolds right above/beside the pet with:
  * **Quick Scratchpad:** Auto-saving plain-text / Markdown note box (stored in `%LocalAppData%\DesktopPet\scratchpad.md`).
  * **Micro-Checklist:** 3–5 quick daily tasks with checkboxes.
  * **Drag-and-Drop Dropzone:** Dragging highlighted text or a file path onto the pet immediately appends it to the scratchpad and plays a quick *"nom / saved!"* animation.

### Feature 2: One-Click Window Layouts & Resizing ("Fetch a Layout")
* **Trigger:** Right-click the pet (or open his compact radial menu).
* **Behavior:** Executes fast Win32 `SetWindowPos` calls (compensating for invisible 7px DWM borders via `DWMWA_EXTENDED_FRAME_BOUNDS`) to arrange your active windows in one click:
  * **50 / 50 Split:** Snaps your two most recent windows cleanly side-by-side on the current monitor.
  * **Center Focus (70%):** Centers the active window at 70% screen width/height for distraction-free reading or coding.
  * **Main + Sidebar (70 / 30):** Ideal for coding/writing alongside docs or a video.
  * **Tidy / Minimize Others:** Minimizes every background window except your active one.

### Feature 3: Non-Intrusive System Telemetry & Avatar States
* Sample lightweight system metrics every **3 seconds** (using `GetSystemTimes` for CPU and `GlobalMemoryStatusEx` for RAM—avoiding heavy WMI queries):
  * **Idle / Normal (`CPU < 25%`):** Walking along the taskbar, sitting on top of the active window's title bar, sleeping, or wearing headphones.
  * **High Load (`CPU > 75%` or `RAM > 85%`):** Switches to an `"exertion"` animation (sweating, fanning himself, or lifting a tiny barbell) so you know a background process is pegging your system without staring at Task Manager.
  * **Focus Mode / Muted:** Displays tiny earmuffs or a sleeping `"Zzz"` bubble when Windows Do Not Disturb is active.

### Feature 4: Swappable Avatar Packs (JSON + PNG Format)
Make adding new characters (`Pixel Cat`, `Retro Robot`, `Cyber Drone`, `Tiny Knight`, `Minimalist Ghost`) as simple as dropping a folder into `Avatars\`:

```json
{
  "name": "Retro Robot",
  "frameWidth": 48,
  "frameHeight": 48,
  "fps": 10,
  "spriteSheet": "robot_sheet.png",
  "states": {
    "idle": { "row": 0, "frames": 4 },
    "walk": { "row": 1, "frames": 6 },
    "sleep": { "row": 2, "frames": 3 },
    "highLoad": { "row": 3, "frames": 4 },
    "interact": { "row": 4, "frames": 5 }
  }
}
```

---

## 4. Movement & Window-Perching Physics

* **Taskbar Floor Detection:** Query `SHAppBarMessage(ABM_GETTASKBARPOS)` to find the exact top edge of the Windows taskbar (even if auto-hidden or moved) so the pet walks cleanly *on top* of the taskbar rather than floating awkwardly or clipping underneath it.
* **Active Window Perching (Optional Toggle):** Using `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` and `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)`, the pet can hop onto the top-right edge of your currently focused window and follow it when dragged.
* **Multi-Monitor Roaming:** Enumerate `Screen.AllScreens` and clamp vertical `Y` positions when crossing monitor boundaries of differing resolutions/DPI scales so the pet never walks off into dead space.

---

## 5. Pitfalls & Caveats

1. **WPF Per-Pixel Transparency GPU Overhead:**
   * *Problem:* Large transparent WPF windows (`AllowsTransparency="True"`) covering the whole screen force software/compositor blending across millions of empty pixels, spiking `dwm.exe` GPU usage.
   * *Mitigation:* Keep the pet window strictly tiny (e.g., `64x64px` or `96x96px`) and move the *window itself* across the screen via `SetWindowPos` rather than animating a sprite inside a fullscreen transparent overlay. Only spawn the scratchpad window when clicked.
2. **WMI Performance Counter Lag:**
   * *Problem:* Reading CPU usage via `System.Diagnostics.PerformanceCounter` in .NET takes 300–500ms to initialize and allocates memory on every poll.
   * *Mitigation:* Call Win32 `GetSystemTimes` (`kernel32.dll`) directly—it takes `< 0.01ms` and allocates zero heap memory.
3. **High-DPI Multi-Monitor Scaling Jumps:**
   * *Problem:* Moving a WPF window between a 100% monitor and a 150% monitor causes sudden size jumps if logical vs. physical pixels aren't handled.
   * *Mitigation:* Enable `PerMonitorV2` DPI awareness in `app.manifest` and convert screen coordinates cleanly using `VisualTreeHelper.GetDpi(this)`.
4. **Blocking Windows Shutdown / Sleep:**
   * *Problem:* Background tray/pet apps sometimes trigger the *"This app is preventing Windows from shutting down"* screen.
   * *Mitigation:* Handle `Application.Current.SessionEnding` to immediately save `scratchpad.md` and exit cleanly within `< 50ms`.

---

## 6. Phased Build Roadmap

* **V1 (Lightweight Core `.exe`):** `64x64px` transparent sprite window + JSON/PNG sprite-sheet loader + taskbar walking + fullscreen game auto-pause + system tray menu.
* **V2 (Functional Companion):** Pop-out auto-saving Scratchpad + drag-and-drop text/file capture + 4 built-in Win32 Window Layout presets (`50/50`, `70% Center`, `70/30`, `Minimize Others`).
* **V3 (Smart Reactions & Multi-Monitor):** `GetSystemTimes` high-CPU/RAM animations, active-window title-bar perching, and multi-monitor roaming.
