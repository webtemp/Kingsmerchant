#!/bin/sh
if id -nG "${SUDO_USER:-root}" 2>/dev/null | grep -qw input; then
    cat <<'NOTICE'

==> kingsmerchant: your user is in the "input" group. After a first install,
    RESTART your computer once, or the chat buttons will do nothing.
    (Reminder: this needs a KDE Plasma *Wayland* session.)

NOTICE
else
    cat <<'NOTICE'

===============================================================================
  ACTION REQUIRED: kingsmerchant will NOT work until you do this
===============================================================================

  1.  Add your user to the "input" group:

          sudo usermod -aG input "$USER"

  2.  RESTART your computer. Logging out is often not enough.

  Without this, Ctrl+C silently does nothing: no error, no popup.

  It also needs a KDE Plasma *Wayland* session. GNOME and Cinnamon are not
  supported yet.
===============================================================================

NOTICE
fi
