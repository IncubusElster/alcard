# Initialize standard XDG directories as the login user (console or graphics).
if [ "$(id -u)" -ne 0 ] && [ -n "${HOME:-}" ] && [ -w "$HOME" ]; then
    /usr/bin/xdg-user-dirs-update || :
fi
