#!/usr/bin/env bash
# All the deploy login's key may run: add-app.sh installs this as /usr/local/sbin/<app>-ssh and names it in the key's
# command= option, so a stolen key uploads, rolls out and goes back, and nothing else: no shell, no scp, no links.
#
#   ssh deploy-myapp@SERVER upload myapp-<commit>.tar.zst < dist/myapp-<commit>.tar.zst
#   ssh deploy-myapp@SERVER upload myapp-<commit>.tar.zst.sha256 < dist/….tar.zst.sha256
#   ssh deploy-myapp@SERVER deploy myapp-<commit>.tar.zst
#   ssh deploy-myapp@SERVER rollback
set -euo pipefail

app=${0##*/}
app=${app%-ssh}
# shellcheck source=/dev/null
source "/etc/$app/app.env"
incoming=/srv/$app/incoming

refuse() {
    echo "$*" >&2
    exit 1
}

# One line, split on blanks only: nothing in the command is expanded or run, and nothing hides behind a line break.
[[ ${SSH_ORIGINAL_COMMAND:-} != *$'\n'* ]] || refuse "One command per call"
read -r -a words <<< "${SSH_ORIGINAL_COMMAND:-}"
release='^'$APP_BINARY'-[0-9a-f]{12}\.tar\.zst$'

case "${words[0]:-}:${#words[@]}" in
upload:2)
    name=${words[1]}
    if [[ $name =~ $release ]]; then
        limit=$((256 * 1024 * 1024))
    elif [[ ${name%.sha256} =~ $release ]]; then
        limit=1024
    else
        refuse "$name is no release of $APP_BINARY or its checksum"
    fi
    # One upload at a time, so parallel calls can't hold many of them on the disk at once. The lock is the login's own:
    # it can only keep itself waiting.
    exec 8> "$incoming/.upload.lock"
    flock -n 8 || refuse "Another upload is running."
    part=$(mktemp -p "$incoming" .upload.XXXXXX)
    trap 'rm -f -- "${part:?}"' EXIT
    head -c "$((limit + 1))" > "$part"
    (($(wc -c < "$part") <= limit)) || refuse "$name is larger than $((limit / 1024)) KiB"
    # incoming keeps the release that is coming in and nothing else, so uploads under ever new names can't fill the
    # disk the other apps and the database live on. That includes what a broken-off upload left behind.
    for file in "$incoming"/* "$incoming"/.upload.?*; do
        case ${file##*/} in
        "${name%.sha256}" | "${name%.sha256}.sha256" | "${part##*/}" | .upload.lock) ;;
        *) rm -f -- "$file" ;;
        esac
    done
    # A rename replaces whatever had the name, a link included, and never writes through it.
    mv -fT "$part" "$incoming/$name"
    ;;
deploy:2) exec sudo -n "/usr/local/sbin/$app-deploy" "${words[1]}" ;;
rollback:1) exec sudo -n "/usr/local/sbin/$app-rollback" ;;
*) refuse "This key may only: upload <release>, upload <release>.sha256, deploy <release>, rollback" ;;
esac
