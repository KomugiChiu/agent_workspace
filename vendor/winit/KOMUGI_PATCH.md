# Local X11 IME focus patch

Upstream: winit 0.30.13, copied from the crates.io package. Upstream
Apache-2.0 license is retained.
Original package SHA256: a6755fa58a9f8350bd1e472d4c3fcc25f824ec358933bba33306d0b63df5978d.

Only src/platform_impl/linux/x11/ime/mod.rs is modified. set_ime_allowed()
recreates the XIC to change its preedit style. A newly created XIC has no
focus, even when its native window is already focused. After replacement,
query XGetInputFocus and restore the XIC focus only for that focused window.

The patch is confined to X11. Windows code remains upstream code. It adds no
dependency or worker thread. tests/terminal_ime.py reproduces the failure
without the patch and validates Fcitx5 commits through the multiline editor
and direct terminal input with the patch. Remove this vendor override when
the upstream dependency preserves focused XICs during this transition.
