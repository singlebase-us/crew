#!/usr/bin/env python3
"""THIRD-PARTY-LICENSES.txt for the Rust dependencies that end up in a release product (ADR 0012 §3.2).

    third-party-licenses.py --package crew-rs --target x86_64-unknown-linux-musl [--append web/LICENSES.txt]

Walks `cargo metadata` from the given workspace packages along normal (non-dev, non-build) dependencies
for the target, collects the license files each crate ships and prints them to stdout, one block per
distinct text. Same idea as web/LICENSES.txt; no tool beyond cargo and python3. Run it in the repository root.
"""
import argparse
import hashlib
import json
import os
import re
import subprocess
import sys

LICENSE_FILE = re.compile(r'^(licen[cs]e|copying|unlicense|notice)([-_.].*)?$', re.IGNORECASE)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--package', action='append', required=True)
    ap.add_argument('--target', required=True)
    ap.add_argument('--append', action='append', default=[])
    args = ap.parse_args()

    meta = json.loads(subprocess.run(
        ['cargo', 'metadata', '--format-version', '1', '--locked', '--filter-platform', args.target],
        check=True, capture_output=True, text=True).stdout)
    packages = {p['id']: p for p in meta['packages']}
    nodes = {n['id']: n for n in meta['resolve']['nodes']}
    members = set(meta['workspace_members'])
    roots = [i for i in members if packages[i]['name'] in args.package]
    if len(roots) != len(args.package):
        sys.exit('crew: unknown package in --package %s\nhint: use workspace package names (crew-rs, crew-desktop)' % args.package)

    seen, todo = set(), list(roots)
    while todo:
        cur = todo.pop()
        if cur in seen:
            continue
        seen.add(cur)
        for dep in nodes[cur]['deps']:
            if any(k['kind'] is None for k in dep['dep_kinds']):
                todo.append(dep['pkg'])

    groups = {}
    without_file = []
    for pid in sorted(seen - members, key=lambda i: (packages[i]['name'], packages[i]['version'])):
        pkg = packages[pid]
        root = os.path.dirname(pkg['manifest_path'])
        names = sorted(f for f in os.listdir(root) if os.path.isfile(os.path.join(root, f)) and LICENSE_FILE.match(f))
        if pkg.get('license_file'):
            lf = os.path.basename(pkg['license_file'])
            if lf not in names and os.path.isfile(os.path.join(root, pkg['license_file'])):
                names.append(pkg['license_file'])
        text = ''
        for n in names:
            with open(os.path.join(root, n), encoding='utf-8', errors='replace') as f:
                text += '[%s]\n%s\n' % (n, f.read().strip())
        if not text:
            without_file.append('%s %s' % (pkg['name'], pkg['version']))
            text = '(this crate ships no license file; its manifest declares: %s)' % (pkg.get('license') or 'unknown')
        groups.setdefault(hashlib.sha256(text.encode()).hexdigest(), (text, []))[1].append(
            '%s %s (%s)' % (pkg['name'], pkg['version'], pkg.get('license') or 'see text'))

    out = ['Third-party licenses of crew',
           '=' * 28,
           'Rust dependencies of %s for %s, taken from Cargo.lock by scripts/release/third-party-licenses.py.' % (
               ', '.join(args.package), args.target),
           '']
    for text, crates in sorted(groups.values(), key=lambda g: g[1][0]):
        out += ['-' * 72, 'Crates:'] + ['  ' + c for c in crates] + ['-' * 72, text, '']
    for extra in args.append:
        out += ['=' * 72, 'Bundled front-end modules (%s)' % extra, '=' * 72]
        with open(extra, encoding='utf-8') as f:
            out += [f.read().rstrip(), '']
    sys.stdout.write('\n'.join(out))
    if without_file:
        sys.stderr.write('crew: %d crates ship no license file: %s\n' % (len(without_file), ', '.join(without_file)))


main()
