#!/usr/bin/env python3
"""Says which old test builds to delete from the releases.

Reads what `gh release list --json tagName,isPrerelease,isDraft` printed and
prints one tag a line. The newest published test builds stay. Only releases
tagged `test-N` and marked as pre-releases or drafts can be named, so a stable
release never is.
"""

import json
import re
import sys

KEEP = 10
TEST_TAG = re.compile(r"test-([0-9]+)")


def old(releases: list) -> list:
    tests = []
    for release in releases:
        match = TEST_TAG.fullmatch(release["tagName"])
        if match and (release["isPrerelease"] or release["isDraft"]):
            tests.append((int(match[1]), release["isDraft"], release["tagName"]))
    published = sorted((n for n, draft, _ in tests if not draft), reverse=True)
    if len(published) <= KEEP:
        return []
    # A draft newer than this may be a run that is still uploading.
    oldest_kept = published[KEEP - 1]
    return [tag for n, _, tag in sorted(tests) if n < oldest_kept]


if __name__ == "__main__":
    print("".join(f"{tag}\n" for tag in old(json.load(sys.stdin))), end="")
