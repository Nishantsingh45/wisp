"""Add yesterday's total downloads to downloads.csv in a folder, and redraw downloads.svg.

Usage: GITHUB_REPOSITORY=owner/repo GITHUB_TOKEN=... python scripts/stats.py <folder>
Run daily by .github/workflows/stats.yml.
"""
import csv
import json
import os
import sys
import urllib.request
from datetime import date, datetime, timedelta, timezone
from pathlib import Path

START = {"2026-12-29": 537}  # the first count; GitHub has no history from before


def downloads():
    total, page = 0, 1
    while True:
        url = f"https://api.github.com/repos/{os.environ['GITHUB_REPOSITORY']}/releases?per_page=100&page={page}"
        req = urllib.request.Request(url, headers={"Authorization": f"Bearer {os.environ['GITHUB_TOKEN']}"})
        with urllib.request.urlopen(req, timeout=30) as r:
            releases = json.load(r)
        if not releases:
            return total
        total += sum(a["download_count"] for r in releases for a in r["assets"])
        page += 1


def chart(totals):
    days = sorted(totals)
    first, last = date.fromisoformat(days[0]), date.fromisoformat(days[-1])
    low, high = min(totals.values()), max(totals.values())
    left, right, top, base = 60, 690, 62, 200

    def xy(d):
        x = left + (right - left) * (date.fromisoformat(d) - first).days / max((last - first).days, 1)
        return x, base - (base - top) * (totals[d] - low) / max(high - low, 1)

    s = ['<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 760 236" font-family="system-ui, sans-serif" font-size="12" fill="#52514e">',
         '<rect width="760" height="236" rx="8" fill="#fcfcfb"/>',
         f'<text x="{left}" y="32" font-size="15" font-weight="600" fill="#0b0b0b">Total downloads</text>']
    for y, label in [(base, low)] + ([(top, high)] if high > low else []):
        s.append(f'<line x1="{left}" x2="{right}" y1="{y}" y2="{y}" stroke="#e1e0d9"/>')
        s.append(f'<text x="{left - 10}" y="{y + 4}" text-anchor="end">{label:,}</text>')
    s.append(f'<text x="{left}" y="{base + 20}">{first:%b %d, %Y}</text>')
    if last > first:
        s.append(f'<text x="{right}" y="{base + 20}" text-anchor="end">{last:%b %d, %Y}</text>')
        points = " ".join("{:.1f},{:.1f}".format(*xy(d)) for d in days)
        s.append(f'<polyline points="{points}" fill="none" stroke="#2a78d6" stroke-width="2" stroke-linejoin="round"/>')
    x, y = xy(days[-1])
    s.append(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="5" fill="#2a78d6" stroke="#fcfcfb" stroke-width="2"/>')
    s.append(f'<text x="{x + 10:.1f}" y="{y - 8:.1f}" font-size="14" font-weight="600" fill="#0b0b0b">{totals[days[-1]]:,}</text>')
    return "\n".join(s + ["</svg>\n"])


def main():
    folder = Path(sys.argv[1])
    file = folder / "downloads.csv"
    totals = dict(START)
    if file.exists():
        with file.open(newline="") as f:
            totals = {r["date"]: int(r["downloads"]) for r in csv.DictReader(f)}

    # The count just after midnight UTC is the total at the end of yesterday. A second run that day keeps it.
    yesterday = (datetime.now(timezone.utc).date() - timedelta(days=1)).isoformat()
    if yesterday not in totals:
        totals[yesterday] = downloads()

    with file.open("w", newline="") as f:
        out = csv.writer(f, lineterminator="\n")
        out.writerow(["date", "downloads"])
        out.writerows(sorted(totals.items()))
    (folder / "downloads.svg").write_text(chart(totals), encoding="utf-8")


main()
