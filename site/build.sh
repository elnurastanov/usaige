#!/usr/bin/env bash
# Builds the website for Cloudflare (Workers static assets or Pages): copies site/ to _site/ and fills in the
# public address.
#
#   SITE_URL=https://example.com/usaige bash site/build.sh
#
# SITE_URL is set in the Cloudflare project's settings, so the repository doesn't name the domain. When it has a
# path (/usaige), the page is placed under that path (_site/usaige/) so a route like example.com/usaige* serves it
# as is; _headers stays at the root of _site/.
set -euo pipefail
cd "$(dirname "$0")/.."

site_url="${SITE_URL:-}"
site_url="${site_url%/}"
case "$site_url" in
  https://*) ;;
  *) echo "SITE_URL must be the site's https address, e.g. https://example.com/usaige" >&2; exit 1 ;;
esac
case "$site_url" in
  *[!A-Za-z0-9./:_~-]* | *..*) echo "SITE_URL has unexpected characters: $site_url" >&2; exit 1 ;;
esac

rest="${site_url#https://}"
host="${rest%%/*}"
path="${rest#"$host"}" # "" or "/usaige"
out="_site${path}"

rm -rf _site
mkdir -p "$out"
cp -R site/. "$out/"
rm "$out/build.sh"
if [ "$out" != "_site" ]; then mv "$out/_headers" _site/_headers; fi

for f in index.html sitemap.xml; do
  sed "s#__SITE_URL__#${site_url}#g" "site/$f" > "$out/$f"
done

if grep -rl "__SITE_URL__" _site >/dev/null; then
  echo "A placeholder was left in _site/" >&2
  exit 1
fi
echo "Built ${out}/ for ${site_url}/"
