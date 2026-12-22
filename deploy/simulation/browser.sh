#!/bin/sh
# A browser in the client container, for prove.sh: one cookie jar, and the app's CSRF token sent back the way
# Inertia's client does (X-XSRF-TOKEN from the XSRF-TOKEN cookie).
#
# SITE picks the app (myapp.test by default); each has its own cookie jar.
#
#   browser.sh fresh                                  forget all cookies
#   browser.sh get /profile                           prints the status
#   browser.sh send POST /login '{"email": "…"}'      prints the status and where it redirects, also in
#                                                     X-Inertia-Redirect; REFERER names the page it was sent from
#   browser.sh where /profile                        prints the status and where it redirects
#   browser.sh call GET /profile/two-factor           as a JSON client: prints the answer, then the status
set -eu

site=${SITE:-myapp.test}
jar=/tmp/cookies-$site
base=https://$site
# What a browser asks for when it opens a page. The app tells a page from a script or an image by it: an account that
# has to set up its second factor first is sent to that page, where anything else gets 403.
page='Accept: text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8'
curl() { command curl -sS --cacert /root/pebble-root.pem -c "$jar" -b "$jar" "$@"; }

case $1 in
fresh)
    rm -f "$jar"
    ;;
get)
    curl -o /dev/null -w '%{http_code}\n' -H "$page" "$base$2"
    ;;
where)
    curl -o /dev/null -w '%{http_code} %{redirect_url}\n' -H "$page" "$base$2"
    ;;
send)
    curl -o /dev/null "$base/login"
    token=$(awk '$6 == "XSRF-TOKEN" { print $7 }' "$jar" |
        python3 -c 'import sys, urllib.parse; print(urllib.parse.unquote(sys.stdin.read().strip()))')
    curl -o /dev/null -w '%{http_code} %{redirect_url}%header{x-inertia-redirect}\n' -X "$2" \
        -H 'Content-Type: application/json' -H 'X-Inertia: true' -H "X-XSRF-TOKEN: $token" \
        ${REFERER:+-H "Referer: $REFERER"} --data "${4:-{\}}" "$base$3"
    ;;
call)
    curl -o /dev/null "$base/login"
    token=$(awk '$6 == "XSRF-TOKEN" { print $7 }' "$jar" |
        python3 -c 'import sys, urllib.parse; print(urllib.parse.unquote(sys.stdin.read().strip()))')
    curl -w '\n%{http_code}\n' -X "$2" -H 'Content-Type: application/json' -H 'Accept: application/json' \
        -H "X-XSRF-TOKEN: $token" ${4:+--data "$4"} "$base$3"
    ;;
esac
