#!/bin/bash
# Detects duplicate RustDesk/BetterDesk installations for all local users and
# offers to replace them with one BetterDesk Client, importing the legacy
# identity, server settings, favorites and address book as server profiles.

set -u

BIN="${BETTERDESK_BIN:-/usr/share/rustdesk/betterdesk}"
if [ ! -x "$BIN" ]; then
    BIN="/usr/bin/betterdesk"
fi

has_legacy_config() {
    local dir="$1"
    [ -d "$dir" ] || return 1
    local file
    for file in "$dir"/*.toml; do
        [ -f "$file" ] && return 0
    done
    for file in "$dir"/*_ab "$dir"/*_group; do
        [ -f "$file" ] && return 0
    done
    if [ -d "$dir/peers" ]; then
        for file in "$dir/peers"/*; do
            [ -f "$file" ] && return 0
        done
    fi
    return 1
}

user_legacy_dirs() {
    local home="$1"
    if [ -f "$home/.config/betterdeskclient/.legacy_migration_skipped" ]; then
        return 0
    fi
    local config="$home/.config"
    local candidates=(
        "$config/rustdesk"
        "$home/.var/app/com.rustdesk.RustDesk/config/rustdesk"
        "$config/betterdesk"
        "$config/betterdesk-client"
        "$config/BetterDesk Client"
    )
    local dir
    for dir in "${candidates[@]}"; do
        if has_legacy_config "$dir"; then
            printf '%s\n' "$dir"
        fi
    done
}

collect_entries() {
    local passwd_file="${BETTERDESK_PASSWD_FILE:-/etc/passwd}"
    [ -r "$passwd_file" ] || return 0
    local -A seen_homes=()
    local name uid home dir key
    while IFS=: read -r name _ uid _ _ home _; do
        case "$uid" in
            ''|*[!0-9]*) continue ;;
        esac
        if [ "$uid" -ne 0 ] && [ "$uid" -lt 1000 ]; then
            continue
        fi
        [ -n "$home" ] && [ -d "$home" ] || continue
        key="$name|$home"
        if [ -n "${seen_homes[$key]:-}" ]; then
            continue
        fi
        seen_homes[$key]=1
        while IFS= read -r dir; do
            [ -n "$dir" ] && printf '%s|%s|%s\n' "$name" "$home" "$dir"
        done < <(user_legacy_dirs "$home")
    done < "$passwd_file"
}

quote_arg() {
    printf '%q' "$1"
}

run_as_user() {
    local user="$1"
    local home="$2"
    shift 2
    local xdg="$home/.config"
    if [ "$(id -u)" -eq 0 ] && [ "$user" = "root" ]; then
        HOME="$home" XDG_CONFIG_HOME="$xdg" "$BIN" "$@"
        return $?
    fi
    if command -v runuser >/dev/null 2>&1; then
        runuser -u "$user" -- env HOME="$home" XDG_CONFIG_HOME="$xdg" "$BIN" "$@"
        return $?
    fi
    local command_line
    command_line="HOME=$(quote_arg "$home") XDG_CONFIG_HOME=$(quote_arg "$xdg") $(quote_arg "$BIN")"
    local arg
    for arg in "$@"; do
        command_line="$command_line $(quote_arg "$arg")"
    done
    su -s /bin/sh "$user" -c "$command_line"
}

if [ "${1:-}" = "--list" ]; then
    collect_entries
    exit 0
fi

if [ "${BETTERDESK_SKIP_LEGACY_MIGRATION:-}" = "1" ] || [ "${BETTERDESK_SKIP_LEGACY_MIGRATION:-}" = "yes" ]; then
    exit 0
fi
if [ ! -x "$BIN" ]; then
    exit 0
fi

mapfile -t entries < <(collect_entries)
if [ "${#entries[@]}" -eq 0 ]; then
    exit 0
fi

declare -A user_homes=()
declare -A user_dirs=()
user_order=()
for entry in "${entries[@]}"; do
    IFS='|' read -r user home dir <<< "$entry"
    key="$user|$home"
    if [ -z "${user_homes[$key]:-}" ]; then
        user_homes[$key]="$user|$home"
        user_order+=("$key")
    fi
    user_dirs[$key]+="$dir"$'\n'
done

choice="no"
prompted=0
if [ -n "${BETTERDESK_MIGRATE_LEGACY:-}" ]; then
    prompted=1
    case "$BETTERDESK_MIGRATE_LEGACY" in
        yes|YES|Yes|1|true|TRUE|tak|TAK) choice="yes" ;;
        *) choice="no" ;;
    esac
elif [ -r /dev/tty ] && [ -w /dev/tty ]; then
    prompted=1
    {
        echo
        echo "BetterDesk Client detected existing RustDesk/BetterDesk installations:"
        for entry in "${entries[@]}"; do
            echo "  ${entry##*|}"
        done
        echo
        printf "Replace all of them with this BetterDesk Client and import their connection settings as server profiles? [Y/n] "
    } > /dev/tty
    answer=""
    read -r answer < /dev/tty || answer=""
    case "$answer" in
        ""|y|Y|yes|YES|Yes|t|T|tak|TAK) choice="yes" ;;
        *) choice="no" ;;
    esac
fi

if [ "$prompted" -eq 0 ]; then
    # No terminal to ask on; the client's first-run migration handles it later.
    exit 0
fi

for key in "${user_order[@]}"; do
    IFS='|' read -r user home <<< "${user_homes[$key]}"
    dirs=()
    while IFS= read -r dir; do
        [ -n "$dir" ] && dirs+=("$dir")
    done <<< "${user_dirs[$key]}"
    if [ "$choice" = "yes" ]; then
        args=(--migrate-legacy --yes)
        for dir in "${dirs[@]}"; do
            args+=(--legacy-source "$dir")
        done
        echo "Migrating legacy configuration for $user..."
        run_as_user "$user" "$home" "${args[@]}" || true
    else
        run_as_user "$user" "$home" --skip-legacy-migration >/dev/null 2>&1 || true
    fi
done

exit 0
