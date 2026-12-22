#!/usr/bin/env bash
# What must never enter the project: old names, another language, keys, fonts we may not share.
set -euo pipefail
cd "$(dirname "$0")/.."
bad=0
say() { echo "::error::$1"; bad=1; }
old="lu""xo"
if git ls-files | grep -i "$old"; then say "اسم ملف يحمل الاسم القديم"; fi
if git grep -Iil "$old"; then say "الاسم القديم مكتوب داخل ملف"; fi
if git ls-files | grep -E '\.(kt|kts)$'; then say "ملف Kotlin"; fi
if git ls-files | grep -E '\.(jks|keystore|p12)$|(^|/)local\.properties$|(^|/)CLAUDE\.md$'; then say "ملف لا يجوز رفعه"; fi
if git ls-files | grep -i thmanyah; then say "خط لا تسمح رخصته بالنشر"; fi
if git grep -IlE 'AIza[0-9A-Za-z_-]{30}|gh[pousr]_[0-9A-Za-z]{30}|-----BEGIN [A-Z ]*PRIVATE KEY'; then say "مفتاح سري داخل ملف"; fi
[ $bad = 0 ] && echo "الفحص سليم"
exit $bad
