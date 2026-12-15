# Aurelion — Master Architecture & Engineering Plan

> **Vision**: Build the fastest, lightest, most capable **100% free & open-source (MIT)** desktop AI operating layer for **Windows, macOS, and Linux** — engineered to beat **OpenAI Skydive Fastest by 5×+** without requiring vision models by default, without hijacking your mouse/keyboard, and with zero vendor lock-in.

---

## 1. Core Principles & Why Aurelion Crushes OpenAI Skydive

OpenAI Skydive (Dec 14, 2026) is macOS-only, $100–$500/mo, geo-blocked in EEA/UK/CH, burns quota even while listening in silence, forces every step through a cloud video-vision round-trip, and hijacks your host cursor.

**Aurelion flips every assumption:**
1. **100% Free & Open Source (MIT)** — Zero paid tiers, zero subscriptions to us, zero telemetry. Bring your own harness, AI subscription, API key, or local model.
2. **Vision-Free by Default ("Semantic Screen Graph")** — Every UI element, text node, state, value, role, and invokable action on macOS, Windows, and Linux is exposed as a compact structured **Desktop DOM**. Fast text-only models (500–2000 tok/s) drive the computer in **<50–150 ms/step** — **5×+ faster than Skydive Fastest** and **95% fewer tokens**. Vision is used automatically for tasks that genuinely require vision (opaque canvases, images, design tools, games) or whenever the user allows it in Settings / `#screen`.
3. **Live Cursor Default + Smart Ghost Mode** — When working locally, Aurelion takes direct control of the computer by default (Skydive-style, with instant human-takeover priority). Users can explicitly request **Ghost Mode** (`/ghost` or *"do this in the background"*) to run without touching their mouse/keyboard via OS Accessibility Action Patterns & Browser CDP — **and** Aurelion smartly detects when you're actively working (e.g., 2+ mouse/keyboard takeovers within 20 s) and offers a 1-tap prompt to switch that task to Ghost Mode in the background.
4. **3-Space Execution (`Local` · Optional `Local VM` Add-On · `Cloud`)** — Crystal-clear distinction between acting on your host PC, running in an isolated **Local VM** via a **separate, optional lightweight VM add-on** (zero bloat in the base app; users install it only if they want local VMs — Windows, macOS, Linux, or **Omarchy Linux** — with per-VM CPU, RAM, and storage configuration), or connecting a free **InstaBox / BYO Cloud Computer**.
5. **Teammates & Multi-Agent Swarm** — Create persistent named teammates (with unique voices, personas, harnesses, and workspaces) and run **parallel agent swarms** across windows, tabs, VMs, or cloud boxes simultaneously.
6. **Native OpenUI Generative Responses** — Toggleable in Settings: renders streaming **OpenUI Lang** (3× faster, 67% fewer tokens than JSON) directly into native GPUI interactive cards, forms, tables, charts, and action buttons.
7. **Persistent Memory, Self-Evolution & Live UI Self-Editing** — Remembers your tasks and habits locally, auto-compiles repeated workflows into **15 ms zero-token local macros**, and lets you **reshape Aurelion's own UI/UX live by voice or text**.
8. **Rust + `gpui-fast` (Future-Proofed for `zgx`)** — Uses [`longbridge/gpui-fast`](https://github.com/longbridge/gpui-fast) (`v0.1.23+`, Apache-2.0): retained-mode incremental GPUI fork with **−82% to −88% CPU** vs upstream GPUI (0.73 ms vs 5.91 ms animated frames, 2% CPU on 30 FPS live updates), ~20–35 MB idle RAM, 120 FPS Metal/DX12/Vulkan, zero WebView bloat, and a clean `UiShell` boundary so migrating to `zeronsh/zgx` later requires zero core rewrites.

### Head-to-Head Comparison

| Dimension | OpenAI Skydive (Fastest) | Aurelion |
| --- | --- | --- |
| **Price & Access** | $500/mo Pro (2.7 hrs/wk), macOS-only, geo-blocked | **Free (MIT)**, Win/Mac/Linux, global, unlimited |
| **How It Sees the Screen** | Continuous cloud video stream into GPT-6 vision | **Structured Semantic Screen Graph (Desktop DOM + Browser CDP + Local OCR)**; vision only when strictly needed |
| **Per-Step Speed** | ~250–600 ms cloud vision round-trip | **<15 ms** local macro · **<40 ms** direct A11y/CDP · **<100–150 ms** text-model DOM planning (**5×+ faster**) |
| **Local Multitasking** | Hijacks your mouse & keyboard | **Live Cursor default** + **Smart Ghost Mode** (explicit `/ghost` or auto-detected when you reclaim the cursor while working) |
| **AI Backends** | OpenAI GPT-6 only | **Any Harness/Sub/API/Local**: Native API (OpenRouter, Groq, Cerebras, OpenAI, Anthropic, Google, Ollama) + Codex, Antigravity, Claude Code, OpenCode, Pi, OpenClaw, Custom/MCP |
| **Voice (STT + TTS)** | Cloud audio (burns quota in silence) | **100% local CPU ONNX** (Silero VAD + Moonshine v2 + Mach Boom/Phonon/Kokoro), **0 tokens in silence** |
| **Interactive Responses** | Plain text + screen drawings | **OpenUI Lang** native interactive cards/forms/charts/tables + full-screen 60 FPS GPU annotations |
| **Isolation & Scale** | Host desktop only, single agent | **Local + 1-Click Local VMs (Win/Mac/Linux/Omarchy) + BYO Cloud VMs** + **Teammates & Swarm** |
| **Learning & Customization** | Basic memory reset + custom instructions | **Self-evolving macro compiler, SQLite+FTS5+embedding memory, live voice-editable UI/UX** |
| **Interoperability** | Closed | Standalone app **AND** `aurelion mcp` server for any external agent |

---

## 2. Locked Tech Stack & Workspace Architecture

### Locked Decisions
- **Product Name**: **Aurelion**
- **Core Language**: **Rust** (stable, async `tokio`, zero Python/Node runtime required)
- **UI Framework**: **`gpui-fast`** (`longbridge/gpui-fast` v0.1.23+, Apache-2.0) + `gpui-component` — retained-mode incremental layout/rendering, cached GPU scroll tiles, native window composition, **−88% CPU** vs upstream GPUI, ~20–35 MB idle RAM, native macOS vibrancy / Windows Acrylic & Mica / Linux Wayland+X11 blur.
- **Migration Path to `zgx`**: All business logic, state machines, view-models, theme tokens, and OpenUI AST live in framework-agnostic Rust crates (`crates/core`, `crates/ui-model`, `crates/openui`). Only `apps/desktop` touches `gpui-fast` — swapping in `apps/desktop-zgx` later requires zero core rewrites.

### Monorepo Layout

```text
aurelion/
├── Cargo.toml
├── apps/
│   ├── desktop/                # `gpui-fast` shell: minimalist pill, /, @, # autocomplete, annotation overlay, OpenUI, Settings
│   └── cli/                    # `aurelion` CLI: headless runner, `aurelion mcp`, `aurelion vm`, `aurelion daemon`
├── crates/
│   ├── core/                   # Orchestrator, 4-tier router, `/`/`@`/`#` command parser, PhraseWindow, DesktopPlan, safety, undo
│   ├── perception/             # Vision-free Semantic Screen Graph: OS A11y + Browser CDP + Local ONNX OCR + diffing
│   ├── capture/                # Opt-in on-demand GPU screen capture (ONLY when vision fallback is triggered)
│   ├── control/                # Ghost Mode (A11y/CDP/OS-API) + Live Cursor (Bézier HID) + human-takeover hook
│   ├── voice/                  # Silero VAD v5 + Moonshine v2 STT + whisper.cpp + Mach Boom/Phonon/Kokoro TTS + AEC
│   ├── harness/                # Universal Harness & Provider registry (Native SSE, Codex, Antigravity, Claude, OpenCode, Pi, Ollama, Custom)
│   ├── tools/                  # Composio Connect MCP client (`https://connect.composio.dev/mcp`, 2,000+ apps) + local `#` context resolvers
│   ├── openui/                 # Native Rust streaming OpenUI Lang parser, AST, auto-repair & `gpui-fast` component mapping
│   ├── spaces/                 # 3-Space Manager: Host Local, Local VMs (Virtualization.framework/Hyper-V/KVM + Omarchy), InstaBox + BYO Cloud
│   ├── swarm/                  # Teammates (personas, voices, tools) + Parallel Swarm coordinator (`/swarm`, `/megacook`, `/ultrasweep`)
│   ├── memory/                 # Local SQLite + FTS5 + ONNX embeddings + self-evolving macro compiler + app playbooks
│   ├── ui-model/               # Framework-agnostic ViewModels, live-editable Theme/Layout tokens (JSON/TOML hot-reload)
│   ├── shortcuts/              # Tier-0 <15 ms parser + community TOML macro packs + workflow recorder
│   └── mcp/                    # `aurelion mcp` server (stdio + Streamable HTTP) exposing Desktop DOM, Ghost Mode, Overlay & VMs
├── daemon/
│   └── aurelion-daemon/        # Lightweight guest agent (~6 MB static binary) run inside Local VMs & Cloud Computers
├── vm-templates/               # Declarative images & cloud-init scripts (Omarchy/Arch, Ubuntu, Windows, macOS)
└── .github/workflows/          # Matrix CI & signed releases (.dmg, .msi, .AppImage, .deb)
```

---

## 3. Vision-Free Perception Engine: The "Semantic Screen Graph"

Instead of streaming megabytes of video pixels to a slow vision model, Aurelion turns the entire desktop into a **live, diffed, structured Desktop DOM** — readable in milliseconds by **any fast text LLM**.

### How Every Element on Every OS Becomes Readable

| Layer | macOS (14+) | Windows (10/11) | Linux (Wayland + X11) |
| --- | --- | --- | --- |
| **Native UI Tree** | Deep `AXUIElement` traversal (role, title, description, value, enabled, focused, bounds, `AXActions`) | `IUIAutomation` (`ControlType`, `Name`, `Value`, `BoundingRectangle`, supported `ControlPatterns`) | `AT-SPI2` over D-Bus (`Role`, `Name`, `States`, `Component` bounds, `Action` interface) |
| **Browser DOM Bridge** | Chrome/Brave/Arc/Edge via **CDP** (Chrome DevTools Protocol) + Safari/Firefox lightweight WebExtension | Chrome/Edge/Brave via **CDP** + Firefox WebExtension | Chrome/Brave/Chromium via **CDP** + Firefox WebExtension |
| **Window & App Metadata** | `NSWorkspace`, `CGWindowListCopyWindowInfo`, AppleScript/JXA dictionaries | Win32 `EnumWindows`, COM/PowerShell object introspection | Wayland compositor IPC (Hyprland/Niri/Sway/KDE/GNOME) + X11 EWMH |
| **Sparse-App Local OCR** | Local CPU ONNX **`ocrs`** (~20 ms on dirty window regions only) | Local CPU ONNX **`ocrs`** | Local CPU ONNX **`ocrs`** |

### Compact Desktop DOM Format (Example Sent to Text LLM — ~350 Tokens Instead of a 1500-Token Image!)
```text
SPACE: Local (Ghost Mode) | APP: Arc Browser — "Invoice Q4 - Notion" [1440x900]
DIFF: +3 elements, ~1 changed since step 2
[e1] Button "Share" (1280,44) actions=[press]
[e2] Input "Page title" val="Invoice Q4" (320,180) actions=[set_value, focus]
[e3] Table "Line Items" rows=4 cols=3 (320,260..1120,520)
  [e4] Cell r1c3 val="$1,200" actions=[set_value]
[e5] Button "Export PDF" (1340,44) actions=[press]
[ocr1] Text "Total: $4,850" (980,540)
```
- **Incremental DOM Diffing**: Only transmits `+added`, `-removed`, `~changed` nodes after Turn 1 — cutting context per step to **50–150 tokens**!
- **Deterministic Element IDs (`[e5]`)**: The LLM calls `press(e5)` or `set_value(e2, "Invoice Q4 Final")` — **zero coordinate hallucination, near-100% accuracy**.
- **Automatic Vision Fallback (Opt-In / Last Resort)**: Only triggers `crates/capture` + a vision-capable model when:
  1. The target app exposes `<5` semantic/OCR nodes (e.g., Photoshop canvas, Blender 3D viewport, video frame, game), OR
  2. The user explicitly asks a visual question (*"does this logo look centered?"*, *"describe this image"*), OR
  3. The user toggles **"Always allow vision fallback"** in Settings.

---

## 4. Live Cursor Default & Smart Ghost Mode (Zero Unwanted Hijack)

When working locally on your PC, Aurelion uses **Live Cursor Mode by default** (smooth Bézier pointer + instant human-takeover priority) so it feels immediate and visual like Skydive. Whenever you want to keep working uninterrupted, **Ghost Mode** runs the task silently in the background without touching your mouse or keyboard:

### How Ghost Mode Triggers
1. **Explicit User Request**: Type `/ghost <task>`, toggle the pill to `Ghost`, or say *"do this in the background"*.
2. **Smart Busy Detection (Automatic Prompt)**:
   - The global input hook tracks physical human-takeover events (`mouse >12 px` or keystrokes in another app).
   - If you reclaim control **2+ times within 20 seconds** (or start sustained typing in a different window while Aurelion is running), Aurelion pauses Live Cursor and shows a minimal 1-tap prompt on the pill: *"You're busy — continue in Ghost Mode (background)?"* (`[Switch to Ghost]` · `[Keep Live]`).
   - Users can also enable **"Auto-switch to Ghost when busy"** in Settings.

### How Ghost Mode Works Under the Hood
1. **Direct Accessibility Action Invocation (Zero Cursor Movement)**:
   - macOS: `AXUIElementPerformAction(el, kAXPressAction)` / `AXUIElementSetAttributeValue(el, kAXValueAttribute, ...)` — clicks buttons and fills inputs in **background windows** without moving the mouse or stealing focus.
   - Windows: UIA `InvokePattern.Invoke()`, `ValuePattern.SetValue()`, `TogglePattern.Toggle()`, `SelectionItemPattern.Select()` + Win32 `PostMessage` — operates background windows silently.
   - Linux: AT-SPI2 `Action::do_action()` + `EditableText::set_text_contents()`.
2. **Background Browser Automation (CDP)**:
   - Drives tabs in your real browser (with your existing logins/cookies) via CDP in background tabs — zero focus steal, zero mouse takeover.
3. **Native OS / App Scripting Fast-Path**:
   - File ops, clipboard, window tiling, calendar/mail/system actions execute via native Rust OS APIs / DBus / AppleScript / PowerShell directly.
4. **Fallback for Legacy Canvas Apps**:
   - If an app cannot be driven in the background, Aurelion offers to route it to a **Local VM** (if installed) or briefly borrow the Live Cursor.

---

## 5. The 4-Tier Speed Engine (5×+ Faster Than Skydive Fastest)

| Tier | Latency | Tokens Used | Mechanism |
| --- | --- | --- | --- |
| **Tier 0 — Speculative Local Macros** | **<15 ms** | **0** | `PhraseWindow` fires mid-sentence (`open`, `switch`, `search`, media, window tiling, user/community TOML packs, and **auto-compiled learned macros**). |
| **Tier 1 — Direct Semantic Resolution** | **<40 ms** | **0** | Fuzzy-matches spoken command directly against the live Semantic Screen Graph (*"click Export PDF"*, *"toggle dark mode"*, *"highlight Save"*) and invokes `AXPress`/UIA/CDP locally. |
| **Tier 2 — Text-DOM Streaming Agent** | **80–150 ms** | **~150–400** | Sends incremental Desktop DOM diff to an ultra-fast text model (Groq/Cerebras/Gemini Flash-Lite/local 4B–8B) with **streaming partial action execution** (starts Action #1 while Action #2–#6 are still streaming). |
| **Tier 3 — Deep / Vision Escalation** | **250–600 ms** | **Adaptive** | Escalates to a frontier model (or opt-in vision capture for opaque canvases) only when Tier 0–2 cannot resolve the step. |

---

## 6. Three Execution Spaces: Local · Local VM · Cloud Computer

Aurelion makes it **unmistakable** where an agent is working so you never accidentally run a risky command on your host PC or lose track of a VM task.

### Crystal-Clear Space UX
- **Color-Coded Space Pill** on the left of the floating command bar:
  - **Emerald `[Local · Ghost]`** or **`[Local · Live]`** — Your physical PC.
  - **Amber `[VM · Omarchy]`** / **`[VM · Windows]`** / **`[VM · macOS]`** — Isolated VM running on your own hardware.
  - **Sky Blue `[Cloud · Hetzner-01]`** — Remote cloud computer you connected.
- **Natural Voice & Command Routing**:
  - Saying *"Spin up an Omarchy Linux VM with 4 cores and 8 GB RAM and build this repo there"* automatically creates, boots, and targets that VM space.
  - Saying *"On my PC, open Spotify"* vs *"In the cloud box, scrape these 50 URLs"* routes unambiguously; if ambiguous on a destructive/long task, Aurelion asks in one tap via an OpenUI space-picker card.

### Local VM Engine (`crates/spaces` — Optional Standalone Lightweight Add-On)
- **Zero Base-App Bloat**: The core Aurelion app ships with **no VM images or hypervisor bloat**. Users who want isolated local VMs install the **Aurelion VM Runtime** as a separate 1-click add-on from `Settings → Spaces` (or `aurelion vm install`).
- **Supported Isolated Guest Environments**: **Windows**, **macOS** (on Apple Silicon hosts), **Linux** (Ubuntu/Debian/Arch), and a first-class **Omarchy Linux (Arch + Hyprland)** preset.
- **Per-VM Resource Controls**: Clean sliders in Settings for **CPU cores**, **RAM (GiB)**, **Storage (GiB)**, and optional **shared host folders** — plus 1-click create, snapshot, clone, pause, and delete.
- **Native Zero-Cost Hypervisors**:
  - **macOS Host**: Apple **`Virtualization.framework`** (near-native ARM64 speed for Omarchy/Arch, Ubuntu, and macOS guests — zero Parallels/Docker Desktop license).
  - **Windows Host**: **WSL2 / Hyper-V** + **QEMU-WHPX** (Windows Hardware Hypervisor Platform) for Linux/Omarchy and Windows VMs.
  - **Linux Host**: **KVM + QEMU / `incus`** (bare-metal speed for Omarchy, Arch, Ubuntu, and Windows VMs).
- **Guest Control**: Every VM runs our tiny ~6 MB **`aurelion-daemon`** over `vsock`/TCP, streaming its **Semantic Screen Graph** + optional live mini-viewport preview straight into Aurelion — zero cursor hijack on your host!

### Cloud Computer Engine (Free Default via InstaBox + BYO Cloud)
- **First-Class Free Cloud VM — InstaBox (`instabox.sh`)**:
  - **Free Tier ($0.00/mo, never billed)**: **1 cloud machine up to 4 vCPU / 8 GiB RAM / 20 GiB disk**, **5 snapshots**, **100 GiB/mo egress**, built-in `agent-browser` + desktop support, auto-pauses after 30 min idle (saved memory is free), 120–480 min continuous run.
  - **1-Click Setup in Aurelion**: User connects via InstaBox OAuth (`iboa_...`), API key (`ibk_...`), or existing `instabox` CLI. Aurelion calls `https://api.instabox.sh/v1/machines` to auto-create/resume on demand, fetches short-lived SSH certificates (`POST /v1/machines/{id}/connections`), and tunnels `aurelion-daemon` transparently — zero manual SSH key wrangling.
  - **Snapshot & Rollback**: Leverages InstaBox's 5 free snapshots so users can snapshot a clean cloud workspace and revert in seconds.
- **BYO Any Cloud / Self-Hosted**: Also supports any remote box via **SSH**, **Tailscale**, **Docker**, **Fly.io**, **Hetzner**, **Oracle Cloud Free Tier**, **GitHub Codespaces**, or **E2B** using a single `aurelion daemon` install line.

---

## 7. Teammates & Multi-Agent Swarm Mode

### Teammates (Persistent Persona Agents)
Create your own AI team right in Settings (e.g., **@Atlas** Coder, **@Nova** Researcher, **@Pixel** Designer, **@Ops** DevOps — or fun personalities like a witty Grok-style sidekick):
- Each teammate has:
  - **Custom Persona & Instructions**
  - **Dedicated Local TTS Voice** (distinct Phonon/Kokoro voice + pitch/speed so you immediately hear *who* is talking!)
  - **Preferred Harness & Model** (e.g., Codex for coding, Gemini Flash for fast web research, local Ollama for private notes)
  - **Default Space & Permissions** (e.g., `@Ops` always runs inside your Omarchy VM; `@Researcher` runs in Ghost Mode browser tabs)
  - **Own Scoped Memory** + shared team memory

### Swarm Mode (Multiple Agents Working Simultaneously)
- **Trigger**: *"Swarm: @Nova research 5 competitors in background tabs, @Atlas scaffold the API in the Omarchy VM, and @Pixel update the Figma tokens on my screen."*
- **Parallel Execution**:
  - **On-Screen Multi-Agent**: Each active agent gets its own **color-coded named badge & cursor halo** (or runs silently in Ghost Mode in separate windows/tabs with a lock manager so two agents never collide on the same input field).
  - **Multi-VM / Cloud Swarm**: Spin up 2–8 parallel tasks across Local VMs and Cloud Computers.
- **Swarm Mission Control (GPUI Drawer)**: Compact live cards showing each teammate's current step, live DOM/mini-preview, elapsed time, and per-agent **Pause / Steer / Take Over / Stop** controls.

---

## 8. OpenUI Integration (Generative Interactive UI Responses)

Based on the **OpenUI open standard (`openui.com`)**, **OpenUI Lang** streams rich interactive UI **3× faster and with 67% fewer tokens** than JSON schemas, and works with **any LLM**.

- **Settings Toggle**: `Settings → Interface → Interactive OpenUI Responses [On / Off]` (plus `Auto` mode that only triggers for structured outputs like tables, comparisons, forms, charts, and multi-step confirmations).
- **Native Rust + GPUI Renderer (`crates/openui`)**:
  - Zero WebView needed! We write a lightweight **streaming OpenUI Lang parser + auto-repair state machine** in Rust that maps OpenUI primitives directly to native GPUI components (`gpui-component`):
    - **Interactive Cards & Grids** (comparisons, search results, hotel/flight/file pickers)
    - **Forms & Inputs** (toggles, sliders, dropdowns, date pickers — submitting feeds structured values right back to the agent!)
    - **Data Tables** (sortable, copyable, exportable)
    - **Native GPU Charts** (bar, line, sparkline, progress rings)
    - **Action Bars & Confirmations** (approve destructive actions, pick target VM/space, select teammate)
  - **Streaming Repair**: Incomplete or malformed trailing tokens from fast models are gracefully repaired mid-stream so the UI renders smoothly frame-by-frame without flickering.

---

## 9. Universal Harness & Subscription System (100% ToS-Compliant)

Users pick **Harness + Model + Speed Tier** in Settings — or mix different harnesses per Teammate:

| Harness | Subscription / Auth | Transport | Notes |
| --- | --- | --- | --- |
| **Built-in Native Engine** *(Fastest)* | **OpenRouter**, **Groq**, **Cerebras**, OpenAI, Anthropic, Google AI Studio | Direct Rust `reqwest` SSE | Supports **Dual-Model Routing** (e.g., Cerebras/Groq/Gemini Flash-Lite for <100 ms DOM steps + frontier model for planning) |
| **Codex CLI** | **ChatGPT Plus / Pro / Business** | `codex app-server --stdio` JSON-RPC | Ported from `meatproxy`; 1-click ChatGPT browser OAuth |
| **Antigravity CLI** | **Google AI Pro / Ultra** | Official unmodified Antigravity CLI wrapper | Explicitly ToS-compliant (wraps supported interface; never scrapes OAuth tokens) |
| **OpenCode / Pi / OpenClaw** | **Google AI Ultra Pilot**, GitHub Copilot, or any provider | Structured CLI stdio / ACP | Officially whitelisted in Google's AI Ultra third-party pilot |
| **Claude Code CLI** | **Claude Pro / Max** | `claude -p --output-format stream-json` | Works with existing Claude Code sign-in |
| **Local / Offline** | **$0 / 100% Private** (Ollama, `llama.cpp`, LM Studio, vLLM) | Local OpenAI-compatible HTTP | Because Aurelion is **vision-free by default**, even fast local 3B–8B text models (Qwen3, Llama, Gemma) drive your entire OS at blistering speed! |
| **No-LLM Local Mode** | **$0 / Zero AI Required** | Tier 0 + Tier 1 only | Instant voice dictation, macros, and Accessibility-tree clicking work completely offline with no model at all |

---

## 10. 100% Local Real-Time Voice Stack (CPU-First, Ultra-Light)

All models run in-process via Rust **`ort` (ONNX Runtime)** — zero Python, zero PyTorch, **0 cloud tokens burned in silence**:

- **VAD**: **Silero VAD v5** (2 MB ONNX, <1 ms/frame) — gates STT so idle CPU stays `<0.5%`.
- **Streaming STT**: **Moonshine v2 Tiny/Base** (27–61 MB ONNX, <50 ms incremental word streaming, 120–250 MB RAM, MIT) + optional **whisper.cpp** (`large-v3-turbo-q5_0`) for 99 languages.
- **Streaming Human-Like TTS**:
  - Default ultra-light: **Mach Boom** (18.2 MB, 107 MB RAM, 4.28 UTMOS, Apache-2.0) or **Phonon 31m** (43 ms first audio @ 4 threads, 363 MB RAM, **4.43 UTMOS**, Apache-2.0).
  - Multi-voice (for Teammates!): **Kokoro-82M ONNX** (54 natural voices, multilingual, **4.47+ UTMOS**, Apache-2.0).
  - Ultra-low-spec fallback: **PiVo-1.4M** (5 ms first audio, 147 MB RAM, 4.36 UTMOS, Apache-2.0).
- **AEC + <15 ms Barge-In**: WebRTC-style Acoustic Echo Cancellation stops TTS from triggering the mic; speaking immediately cuts off playback and steers the agent.
- **Lazy Unload**: Voice models auto-unload after configurable idle timeout to keep tray RAM at **~20–35 MB**.

---

## 11. Persistent Memory, Self-Evolution & Live UI Self-Editing

### Persistent Local Memory (`crates/memory`)
- **Storage**: 100% local **SQLite + FTS5 + local ONNX mini-embeddings** (`~/.aurelion/memory.db`), human-inspectable, searchable, exportable, and 1-click deletable in Settings.
- **4 Memory Layers**:
  1. **Episodic Task History**: Remembers what you asked, what succeeded, and what you corrected.
  2. **User Profile & Preferences**: Learns how you organize files, which browser/editor/apps you prefer, your tone, and recurring contacts/projects.
  3. **Per-App Playbooks**: Automatically records app-specific UI quirks (e.g., *"In Blender, Export is under File → Export → glTF"* or *"In Excel, wait 200 ms after ribbon switch"*).
  4. **Self-Evolving Macro Compiler (The Speed Multiplier)**: When Aurelion notices you repeat a workflow 2+ times (or when you say *"remember how you just did that as 'morning setup'"*), it **compiles the Semantic Screen Graph action sequence into a deterministic Tier-0/Tier-1 local macro**. Next time, it executes in **<20 ms with 0 LLM tokens**!

### Live User-Driven UI/UX Self-Editing (`crates/ui-model`)
- Every visual property of Aurelion — pill size, corner radius, blur intensity, glass tint, accent color, font scale, screen anchor position, waveform style, annotation colors/thickness, compact triggers, and visible badges — is driven by a **live-reloaded typed `theme.toml` + `layout.toml` schema**.
- Users can customize via Settings **OR simply talk to Aurelion**:
  - *"Make the bar slimmer, pitch-black frosted glass, and pin it to the top center."*
  - *"Use warm gold circles for annotations and hide the elapsed timer."*
  - *"Switch to a minimal floating orb when I'm in VS Code."*
- Every UI self-edit is validated against the typed schema, applied at 120 FPS instantly, and versioned with **1-click Undo / Reset to Default**.

---

## 12. Billion-Dollar Minimalist UI/UX Spec & "Unstoppable" Extras

### Strict Anti-Slop Design Philosophy (Apple / Linear / Raycast Grade)
Aurelion must feel like a flagship native OS utility — **never** like a cluttered "AI wrapper" dashboard:
- **Zero AI Slop**: No purple/rainbow gradients, no sparkle icons, no glowing neon borders, no bloated sidebars, no 10-badge command bars.
- **Restrained Materiality & 5 Built-In Themes** (all with live **Glass Blur Level** and **Opacity 0–100%** sliders in Settings or via `/ui`):
  1. **Liquid Glass** — Crisp specular rim highlight + deep native vibrancy/refraction feel.
  2. **Frosted Glass** — Soft diffused translucent blur (macOS vibrancy / Linux compositor blur).
  3. **Acrylic** — Subtle micro-noise texture + translucent tint (Windows 11 Acrylic style on all OSes).
  4. **Black** — Pure OLED pitch-black minimal with hairline `1px` 8% opacity border.
  5. **Normal** — Clean native solid light/dark surface for zero-distraction contrast.
  - Crisp system sans + tabular monospace for timings, and **one** restrained semantic dot color for Space (`Emerald` Local · `Amber` Local VM · `Sky` Cloud).
- **Quiet 3-Element Default Pill**: When invoked (`Ctrl+Space`), the bar shows **only**:
  1. Left: subtle **Space selector dot/label** (`Local` — click to switch `Local / VM / Cloud` or `Ghost / Live`).
  2. Center: clean **single-line input** (*"Speak or type…"* — turns into live minimal waveform bars while listening).
  3. Right: **Mic / Stop button**.
- **Progressive Disclosure**: Everything else (OpenUI interactive response cards, Swarm Mission Control, Teammates, VM Spaces Manager, Memory/Macros, Settings) stays **completely hidden** until needed or invoked — zero visual noise during normal flow.
- **Purposeful Motion Only**: 120 FPS spring physics for pill expand/collapse and smooth 60 FPS GPU vector drawing for click-through annotations (clean thin rings, crisp arrows, subtle dimmed spotlight, minimal floating callout card, gentle cursor halo).
- **Seamless Voice ↔ Text**: Start speaking, type a correction mid-action, steer by voice again — zero mode friction.

### Unstoppable Differentiators
1. **Workflow Recorder ("Watch Me Once")**: Hit Record, perform any repetitive task once while Aurelion captures the Semantic Screen Graph events (not fragile pixel coords!), and turn it into a reusable voice command or parameterized macro.
2. **Time-Travel Action Log & Safe Undo**: Every action batch is logged with before/after DOM state; say *"undo that"* to revert reversible actions (file moves, text edits, closed tabs, clipboard).
3. **Cross-Device Mesh (Tailscale / LAN)**: Control your studio desktop from your laptop (or route a heavy task from your laptop to your desktop GPU/VM) over encrypted peer-to-peer `aurelion-daemon`.
4. **Built-In "Share 10s Demo Clip"**: 1-click clean cropped video/GIF capture of Aurelion's pill + live annotations for effortless X/Reddit/HN sharing.
5. **Dual Mode (`aurelion mcp`)**: Plug Aurelion into Claude Code, Cursor, Codex, or OpenCode as the fastest cross-platform, vision-free Computer Use MCP server on earth.

---

## 13. Command Grammar (`/`, `@`, `#`) & Composio Tool Integration

Inside the minimalist 3-element pill, typing `/`, `@`, or `#` opens a crisp, keyboard-first inline popover (Raycast-style, zero clutter). Every command also works naturally by voice.

### `/` — Slash Commands

**Power Modes (High-Leverage Workflows)**
- **`/swarm <goal>`** — Decomposes a complex goal and spawns parallel teammates across background tabs, windows, Local VMs, or Cloud boxes with live Swarm Mission Control.
- **`/megacook <goal>`** — Autonomous deep-execution mode: plans end-to-end, spins up an isolated Local VM (e.g. Omarchy) or InstaBox Cloud VM if needed, iterates/verifies until done, and returns a clean OpenUI summary card.
- **`/ultrasweep [target]`** — High-speed multi-app cleanup & triage: clears/organizes inbox (`#gmail`), summarizes unread `#slack`, archives stale browser tabs, tidies Desktop/Downloads, and closes idle apps in one pass.
- **Suggested Power Commands**:
  - **`/teach <topic>`** — Interactive Tutor Mode: draws live click-through spotlights, numbered rings, and callouts over any app (Blender, Excel, Photoshop, VS Code) without hijacking your mouse.
  - **`/ghost <task>`** / **`/live <task>`** — Force background non-hijacking Ghost Mode or foreground Live Cursor Mode for a single task.
  - **`/record <name>`** — "Watch Me Once" workflow recorder: captures your Semantic Screen Graph steps and compiles a `<20 ms` Tier-0 local macro.
  - **`/research <topic>`** — Launches parallel headless/background CDP browser tabs, cross-checks sources, and renders a structured OpenUI comparison table.
  - **`/ship`** — Runs tests/build in your active repo or VM, summarizes diff, and opens/updates PR via `#github`.
  - **`/focus [duration]`** — Silences notifications, tiles your target workspace apps, and queues incoming `#slack`/`#gmail` digests until done.
  - **`/vm [preset]`** / **`/cloud [name]`** — Instantly switch to or spin up a Local VM (`omarchy`, `ubuntu`, `windows`) or InstaBox Cloud VM.

**Universal Agent Commands (Inherited by Every Agent & Teammate)**
- `/status` — Current step, active space, elapsed time, token/speed telemetry.
- `/pause` · `/resume` · `/stop` — Granular control over the active agent or `@teammate` (double-Esc stops everything).
- `/undo [n]` — Reverts the last `n` reversible actions from the Time-Travel Action Log.
- `/model [harness/model]` — Hot-swap harness or model mid-session without losing context.
- `/space [local|vm|cloud]` — Move the current session to another execution space.
- `/memory [show|forget|pin]` — Inspect, pin, or clear persistent memory entries.
- `/voice [on|off|mute|<voice>]` — Toggle local TTS or switch teammate voice.
- `/ui <change>` — Live-edit Aurelion's own theme/layout (`theme.toml` / `layout.toml`) with 1-click undo.
- `/clip` — Capture a clean 10-second cropped demo clip of the pill + annotations.
- `/reset` · `/help` — Fresh thread or compact command cheat sheet.

### `@` — Teammates & Agents in the Mini Pill
- Type **`@`** anywhere in the mini pill for instant fuzzy autocomplete of your configured teammates (`@atlas`, `@nova`, `@pixel`, `@ops`, `@all`).
- Chain multiple teammates in one line: `@nova pull pricing from #tab and @atlas update the spreadsheet in #vm`.
- Each teammate responds in its own distinct local Kokoro/Phonon voice and uses its own configured harness, model, and default space.

### `#` — Context & Composio Tool Triggers (`crates/tools`)
Typing **`#`** attaches either **Composio cloud/SaaS tools** OR **live local desktop context** directly into the prompt:

- **Composio Connect Integration (`https://connect.composio.dev/mcp`)**:
  - **Free Hobby Tier ($0/mo, no credit card)**: **100,000 tool calls/mo** (20,000 Composio-managed OAuth apps + unlimited BYO accounts) across **2,000+ app toolkits** via a single Streamable HTTP MCP endpoint (`x-consumer-api-key`).
  - **7 Meta-Tools, Zero Bloat**: Instead of flooding the LLM context with 500 tool schemas, Aurelion connects to Composio's 7 meta-tools (`COMPOSIO_SEARCH_TOOLS`, on-demand browser OAuth link, parallel execution).
  - **1-Click `#` Tool Binding**: Typing `#gmail`, `#slack`, `#github`, `#notion`, `#linear`, `#calendar`, `#drive`, `#discord`, `#jira`, `#figma` hints the agent to execute directly via Composio APIs in **Ghost Mode (no browser UI needed!)** — and if an app isn't linked yet, opens the OAuth approval link automatically.
- **Local `#` Context Triggers (Zero Cloud)**:
  - `#window` — Focused app's Semantic Screen Graph.
  - `#tab` — Active browser tab DOM via CDP.
  - `#clipboard` — Current clipboard text/file paths.
  - `#file <path>` — Attach local file content/metadata.
  - `#screen` — Explicitly opt in to a 1-shot vision capture for this turn only.
  - `#vm` / `#cloud` — Reference active VM or InstaBox workspace state.

---

## 14. Safety, Privacy & Guardrails

1. **Instant Human Priority**: In Live Cursor Mode, moving your mouse >12 px or typing immediately pauses the agent and yields control.
2. **Double-Esc (<1 s) Global Kill Switch**: Stops all agents/swarms, cuts voice, and clears overlays immediately.
3. **Destructive Action Gate**: Configurable OpenUI confirmation card (or voice *"confirm"*) before sending messages/emails, deleting files, submitting payments, or modifying system security settings.
4. **Sensitive Window Exclusion**: Password managers (1Password, Bitwarden, Keychain, KeePass), auth prompts, and user-excluded apps are masked at the perception layer before anything leaves the device.
5. **Zero Unwanted Cloud Leakage**: Local voice + local Semantic Screen Graph + local memory; optional **100% Air-Gapped Mode** (blocks all outbound network calls when using Ollama/local-only).
6. **Prompt-Injection Defense**: On-screen text and DOM nodes are strictly tagged as untrusted data; `DesktopPlan` validator enforces strict action schemas, bounds, and loop detection.

---

## 15. Phased Engineering Roadmap

| Phase | Milestone | Concrete Deliverables | Verification Gate |
| --- | --- | --- | --- |
| **Phase 1** | **Workspace, Core & `gpui-fast` Pill** | Scaffold Rust workspace + `gpui-fast` minimalist 3-element frosted glass pill + `/`, `@`, `#` inline autocomplete + `ui-model` live theme/layout hot-reload; port `meatproxy`'s `PhraseWindow`, `DesktopPlan`, `QuickCommand`, and safety validator. | Compiles & launches <150 ms on macOS (~25 MB RAM); unit tests for `PhraseWindow`, command grammar, shortcuts, and validator pass; UI screenshot review. |
| **Phase 2** | **Vision-Free Perception & Ghost Mode** | Build `crates/perception` (macOS `AXUIElement`, Windows UIA, Linux AT-SPI2, Browser CDP bridge, local `ocrs` OCR, incremental Desktop DOM diffing) + `crates/control` (Ghost Mode background invocation + Live Bézier cursor + human-takeover hook + double-Esc). | Click, type, and drive background apps + browser tabs in <40 ms **without moving host cursor**; Windows & Linux compile in CI. |
| **Phase 3** | **Local Real-Time Voice Stack** | Build `crates/voice`: Silero VAD v5, Moonshine v2 streaming STT, Mach Boom/Phonon/Kokoro streaming TTS, AEC, <15 ms barge-in, 1-click ONNX model downloader, lazy RAM unload. | Local voice round-trip <250 ms first audio, <15 ms barge-in, 0 tokens in silence, idle RAM <35 MB. |
| **Phase 4** | **Universal Harnesses, Composio `#` Tools, OpenUI & Overlay** | Build `crates/harness` (Native OpenRouter/Groq/Cerebras/Ollama SSE + Codex, Antigravity, Claude Code, OpenCode/Pi CLI bridges + opt-in `#screen` vision fallback), `crates/tools` (Composio Connect MCP + local `#` resolvers), `crates/openui` native `gpui-fast` streaming renderer, and 60 FPS click-through GPU annotation overlay. | End-to-end multi-step tasks complete **vision-free** in <150 ms/step; `#gmail`/`#github` Composio tools execute cleanly; OpenUI cards render natively; annotations draw cleanly. |
| **Phase 5** | **Spaces (Local VMs + InstaBox Cloud), Teammates & Swarm** | Build `aurelion-daemon`, `crates/spaces` (macOS `Virtualization.framework` + Omarchy preset, Windows WSL2/Hyper-V/QEMU, Linux KVM, **InstaBox free Cloud VM API/OAuth** + BYO SSH/Tailscale), and `crates/swarm` (Teammates `@` routing + `/swarm`, `/megacook`, `/ultrasweep` + Mission Control). | Spin up & control an isolated Omarchy VM or InstaBox Cloud VM without touching host cursor; run 2+ `@teammates` simultaneously via `/swarm`. |
| **Phase 6** | **Self-Evolving Memory, UI Self-Edit, MCP & Release** | Build `crates/memory` (SQLite+FTS5+ONNX embeddings + auto-compiled local macros + `/record`), live `/ui` voice self-editing, `aurelion mcp` server, GitHub Actions signed installers (`.dmg`, `.msi`, `.AppImage`, `.deb`), and Skydive benchmark/demo kit. | Repeated task auto-compiles to <20 ms macro; `/ui` restyles pill live; `aurelion mcp` drives desktop from Claude Code/Cursor; CI releases green. |
