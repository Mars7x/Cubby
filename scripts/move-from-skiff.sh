#!/bin/sh
# Brings over what Cubby kept while it was called Skiff: the library, games,
# saves and settings. Everything is moved, not copied, so it's quick and needs
# no space, and nothing is deleted.
set -eu
apps=$HOME/.var/app
old_id=io.github.Mars7x.Skiff
new_id=io.github.Mars7x.Cubby
old=$apps/$old_id
new=$apps/$new_id

# Inside a toolbox or distrobox, flatpak is the host's.
host() {
    if [ -f /run/.containerenv ] && command -v distrobox-host-exec >/dev/null 2>&1; then
        distrobox-host-exec "$@"
    else
        "$@"
    fi
}

stop() {
    echo "$1" >&2
    exit 1
}

[ -d "$old/data/skiff" ] || stop "Nothing to move: there's no Skiff library in $old"
running=$(host flatpak ps --columns=application) ||
    stop "Couldn't ask Flatpak whether Skiff is open, so nothing was moved"
if echo "$running" | grep -qxF -e "$old_id" -e "$new_id"; then
    stop "Close Skiff and Cubby first, with their games and downloads"
fi

# Cubby was opened before the move: what it made is set aside.
if [ -e "$new" ]; then
    [ ! -e "$new.before-move" ] || stop "Move $new.before-move somewhere else first"
    mv "$new" "$new.before-move"
    echo "Cubby had been opened already: what it kept is in $new.before-move"
fi
mv "$old" "$new"

# Each folder gets its new name, with the old one as a link to it: the
# library, Wine and Steam remember files by where they were.
renamed() {
    if [ -d "$1/$2" ] && [ ! -L "$1/$2" ] && [ ! -e "$1/$3" ]; then
        mv "$1/$2" "$1/$3"
        ln -s "$3" "$1/$2"
    fi
}
for folder in data config cache .local/state; do
    renamed "$new/$folder" skiff cubby
done
# In the sandbox, the home folder is Cubby's own, so the link for Skiff's
# whole folder goes there.
mkdir -p "$new/.var/app"
rmdir "$new/.var/app/$old_id" 2>/dev/null || true
[ -e "$new/.var/app/$old_id" ] || ln -s "$new_id" "$new/.var/app/$old_id"

for prefix in "$new"/data/cubby/prefixes/*; do
    renamed "$prefix" skiff-folders cubby-folders
    done_file=$prefix/skiff-install-scripts.txt
    [ ! -f "$done_file" ] || mv "$done_file" "$prefix/cubby-install-scripts.txt"
done
# Downloads that had begun carry on.
for games in "$new/data/cubby/games" /run/media/*/*/Skiff /media/*/Skiff /media/*/*/Skiff /mnt/Skiff /mnt/*/Skiff; do
    [ -d "$games" ] || continue
    find "$games" -maxdepth 4 -type d -name .skiff -prune | while IFS= read -r part; do
        mv "$part" "${part%.skiff}.cubby"
    done
done

# Sign-ins are locked to the app that made them, so Cubby can't open Skiff's.
if [ -d "$new/data/keyrings" ]; then
    mv "$new/data/keyrings" "$new/data/keyrings-from-skiff"
fi

echo "Moved Skiff's library, games, saves and settings to Cubby."
echo "Open Cubby and sign in to Epic and Steam again. Then remove Skiff with:"
echo "  flatpak uninstall $old_id"
