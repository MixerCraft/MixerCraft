"""Post a release to Discord and ping the release role.

Run by .github/workflows/announce.yml. Settings come from the environment:

VERSION                   the version to announce, such as 0.8.1
DISCORD_RELEASE_WEBHOOK   the channel's webhook address (a repository secret: keep it private)
DISCORD_RELEASE_ROLE_ID   the role to ping
DRY_RUN                   set to anything to print the message instead of sending it
"""

import json
import os
import pathlib
import re
import sys
import urllib.error
import urllib.request

REPOSITORY = os.environ.get("GITHUB_REPOSITORY", "MixerCraft/MixerCraft")
LOGO = f"https://raw.githubusercontent.com/{REPOSITORY}/main/crates/app/icon/256.png"
# The longest description Discord accepts in an embed.
LIMIT = 4096
BLUE = 0x3D8BF2


def changelog(version):
    """The bullet points under "## <version>", with wrapped lines joined back together."""
    lines, inside = [], False
    for line in pathlib.Path("CHANGELOG.md").read_text(encoding="utf-8").splitlines():
        if line.startswith("## "):
            inside = line[3:].strip() == version
        elif inside and line.strip():
            if line.startswith("  ") and not line.lstrip().startswith("* ") and lines:
                lines[-1] += " " + line.strip()
            else:
                lines.append(line.rstrip())
    return lines


def description(lines, notes_url):
    """As many whole points as fit, saying where the rest are if some don't."""
    more = f"\n…[see the rest]({notes_url})"
    text = "\n".join(lines)
    if len(text) <= LIMIT:
        return text
    while lines and len("\n".join(lines)) + len(more) > LIMIT:
        lines = lines[:-1]
    return "\n".join(lines) + more


def message(version, role):
    page = f"https://github.com/{REPOSITORY}/releases/tag/v{version}"
    download = f"https://github.com/{REPOSITORY}/releases/download/v{version}/MixerCraft-{version}-windows-x64.zip"
    text = description(changelog(version), page) or f"[Read what's new]({page})"
    return {
        "content": f"<@&{role}>",
        # Only this role can be pinged, whatever the changelog says.
        "allowed_mentions": {"parse": [], "roles": [role]},
        "embeds": [{
            "title": f"MixerCraft {version} is out",
            "url": page,
            "description": text,
            "color": BLUE,
            "thumbnail": {"url": LOGO},
        }],
        # Buttons that open a link (style 5).
        "components": [{"type": 1, "components": [
            {"type": 2, "style": 5, "label": "Download", "url": download},
            {"type": 2, "style": 5, "label": "Release notes", "url": page},
        ]}],
    }


def main():
    version = os.environ.get("VERSION", "").strip().removeprefix("v")
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        sys.exit("::error::Type the version as three numbers, such as 0.8.1")
    role = os.environ.get("DISCORD_RELEASE_ROLE_ID", "").strip()
    if not role.isdigit():
        sys.exit("::error::The Discord role ID is missing or is not a number")
    body = message(version, role)
    if os.environ.get("DRY_RUN"):
        print(json.dumps(body, indent=2, ensure_ascii=False))
        return
    webhook = os.environ.get("DISCORD_RELEASE_WEBHOOK", "").strip()
    if not webhook:
        print("::warning::Nothing was posted: add the DISCORD_RELEASE_WEBHOOK secret to announce releases")
        return
    # GitHub's own webhooks use an address ending in /github, which only understands GitHub's posts.
    webhook = webhook.split("?")[0].rstrip("/").removesuffix("/github")
    if not re.fullmatch(r"https://(?:\w+\.)?discord(?:app)?\.com/api/(?:v\d+/)?webhooks/\d+/[\w-]+", webhook):
        sys.exit(
            "::error::The DISCORD_RELEASE_WEBHOOK secret isn't a webhook address. It starts with "
            "https://discord.com/api/webhooks/ (a bot token won't work). In Discord: the channel's "
            "settings > Integrations > Webhooks > Copy Webhook URL"
        )
    request = urllib.request.Request(
        webhook + "?with_components=true&wait=true",
        data=json.dumps(body).encode(),
        headers={"Content-Type": "application/json", "User-Agent": f"MixerCraft-release (+https://github.com/{REPOSITORY})"},
    )
    # The address is a secret, so errors are reported without it.
    try:
        with urllib.request.urlopen(request, timeout=30):
            pass
    except urllib.error.HTTPError as e:
        sys.exit(f"::error::Discord refused the message ({e.code}): {e.read().decode(errors='replace')[:500]}")
    except (urllib.error.URLError, ValueError, TimeoutError):
        sys.exit("::error::Couldn't reach Discord. Check the DISCORD_RELEASE_WEBHOOK secret and try again")
    print(f"Announced MixerCraft {version} on Discord")


if __name__ == "__main__":
    main()
