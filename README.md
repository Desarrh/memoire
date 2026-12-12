# Clip

**[⬇ Télécharger Clip.exe / Download Clip.exe](https://github.com/Desarrh/clip/releases/latest/download/Clip.exe)**

Formerly Mémoire (anciennement Mémoire).

Part of [Copper](https://github.com/Desarrh/copper), a set of small Windows apps · [Clip page with screenshots](https://github.com/Desarrh/copper/blob/main/docs/memoire.md)

A long-memory clipboard and screenshot tool for Windows, written in Rust. It is a single portable exe, it runs without admin rights, and everything stays local.

- **Clipboard history kept for months**: text, images and copied files (by path). Fuzzy search covers the text and the text recognised in images. You can pin entries, filter links, multi-select (Ctrl/Shift+click) and copy the lot, and press Alt+1…9 to copy one of the first nine.
- **Drag and drop** any entry into another app (Explorer, Discord, a browser…): text as text, images as PNG files, files as their paths. The window stays open after a copy (option to close it), and can be kept on top (Ctrl+T).
- **Screenshots** with **Ctrl+Shift+S**: drag a region, click a window, or press E for a whole screen. Multi-monitor and DPI aware. You can annotate with an arrow, a box or blur. **Enter** copies, **Ctrl+S** saves a PNG to `Pictures\Captures`.
- **Local OCR** (`Windows.Media.Ocr`, French and English) runs in the background at low priority on every capture and copied image.
- **Paste as** pretty or compact JSON, UPPER/lower/Title case, Windows ↔ Unix paths, trimmed or one-line text. Text copied back from the history is always plain.
- **Privacy**:
  - Detected secrets (tokens, keys, passwords) are kept masked (••••) until you reveal them. They are excluded from search and stats, and wiped from the Windows clipboard after 30 s.
  - Password managers (`ExcludeClipboardContentFromMonitorProcessing`) and private browsing windows are never recorded.
  - Storage is encrypted: the key is protected by DPAPI and each entry is encrypted with ChaCha20-Poly1305.
- **Alt+V** opens the history (fallback: Ctrl+Shift+V). Win+V and Print Screen are left to Windows.
- **Today at a glance**: the history opens on today's items, shown as cards by type (link, command, image with its recognized text, hidden secret, JSON, file, text). ← → or the recent-day row go back in time; search covers the whole history and groups results by day. **Space** opens an item large (full text, or image + recognized text, with Copy, Copy as…, Annotate, Pin).
- **Appearance**: plain beige background by default; dark, light or same as Windows (followed live); an optional background image (Windows wallpaper, Spotlight, your own image or folder) from the Appearance panel or Ctrl+K.

## Language

The interface is available in **English** and **French**. It follows your Windows regional format; to switch, press **Ctrl+K** and choose *Language*.

## Command line

`Memoire.exe --chercher <query> --json [--max 20]` searches the history without opening a window (secrets are never listed), and `Memoire.exe --copier <id>` puts a result back on the clipboard.

`Memoire.exe --stats-semaine --json [--semaine YYYY-MM-DD]` prints weekly counts (no content), for example `{"v":1,"debut":"2026-11-23","copies":12,"captures":3,"par_jour":[…]}`.

Build: `cargo build --release`. GPL-3.0-or-later license.
