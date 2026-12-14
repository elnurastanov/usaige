#!/usr/bin/env bash
# Builds the website for Cloudflare Pages: copies site/ to _site/ and fills in the public address.
#
#   SITE_URL=https://example.com/usaige bash site/build.sh
#
# SITE_URL is set in the Pages project's settings, so the repository doesn't name the domain.
set -euo pipefail
cd "$(dirname "$0")/.."

site_url="${SITE_URL:-}"
site_url="${site_url%/}"
case "$site_url" in
  https://*) ;;
  *) echo "SITE_URL must be the site's https address, e.g. https://example.com/usaige" >&2; exit 1 ;;
esac
case "$site_url" in
  *[!A-Za-z0-9./:_~-]*) echo "SITE_URL has unexpected characters: $site_url" >&2; exit 1 ;;
esac

rm -rf _site
mkdir _site
cp -R site/. _site/
rm _site/build.sh

for f in index.html sitemap.xml; do
  sed "s#__SITE_URL__#${site_url}#g" "site/$f" > "_site/$f"
done

if grep -rl "__SITE_URL__" _site >/dev/null; then
  echo "A placeholder was left in _site/" >&2
  exit 1
fi
echo "Built _site/ for ${site_url}/"
