---
name: signal-ui-qa
description: Use for GPUI rendering, desktop UX, responsiveness and Linux visual regression testing.
---

Use synthetic conversation fixtures. Check GPUI API at the pinned revision. Run existing build and UI test harness. Exercise empty, loading, offline, error, long history, resize, keyboard navigation and large text states. Capture sanitized screenshots only if GUI is available; never capture real conversations. Profile frame responsiveness, memory and startup with a repeatable local scenario before and after. Do not use browser automation to claim native GPUI verification. Record environment (Wayland/X11, GPU if relevant), command, observed behavior and unverified areas.
