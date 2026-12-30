// The pages as plain Markdown for AI agents and LLM search (https://llmstxt.org), built from the same copy as
// the HTML so the two never disagree.

import { type Comparison, comparisons } from "./comparisons";
import { type Faq, capcutDraftParts, faq, features, maker, makerNote, updateSteps } from "./content";
import { type Guide, guides } from "./guides";
import { type FileId, type Release, agentInstall, buildFromSource, fileName, homebrew, latestJson, license, releases, repo, systems, url } from "./site";

const raw = repo.replace("github.com", "raw.githubusercontent.com") + "/main";
// Links within the site point at the Markdown of the page.
const abs = (href: string) => (href.startsWith("#") ? `${url}/${href}` : href.startsWith("/") ? `${url}${href}.md` : href);
const list = (items: string[]) => items.map((i) => `- ${i}`).join("\n");
const qa = (items: Faq[]) => items.map((f) => `### ${f.q}\n\n${f.a}${f.link ? ` [${f.link.label}](${abs(f.link.href)})` : ""}`).join("\n\n");

const summary =
  "Nuzky is a free, open source desktop video editor in the spirit of CapCut, for TikTok, Reels, Shorts and YouTube. It opens your CapCut drafts, writes captions locally in your language and lets ChatGPT, Claude Code or Codex make the rough cut in the open project while you watch.";

const status = (r: Release) =>
  `Status: early, so expect rough edges. ${r.version ? `Current version: ${r.version}. ` : ""}Download it at ${url}/#download for a Mac with Apple silicon and macOS 15 or newer, a 64-bit Intel or AMD PC with Linux and glibc 2.39 or newer or Windows 10 or 11 on a 64-bit Intel or AMD PC. Intel Macs, and Windows or Linux on ARM, aren't supported. License: GPL-3.0-or-later.`;

const downloads = (r: Release) =>
  systems
    .map(
      (s) =>
        `### ${s.name}\n\n${s.requirement}.${s.note ? ` ${s.note}` : ""}${s.warnings ? ` ${s.warnings.join(" ")}` : ""}\n\n${list(
          s.files.map((f) => `[${r.files[f.id].name ?? f.label}](${r.files[f.id].href}): ${f.what}`),
        )}`,
    )
    .join("\n\n");

export function homeMarkdown(r: Release) {
  return `# Nuzky: free, open source video editor

> ${summary}

${status(r)}

No account required, no watermark, no subscription and no paid plan coming. Editing, captions and export run on your computer; an AI agent you connect sees the transcript and the frames it checks.

## Your CapCut drafts open here

On a Mac or a Windows PC, Nuzky's home screen lists your CapCut drafts; New project, then From a CapCut draft, opens one too. ${capcutDraftParts} come over, a list names anything that didn't, and the draft in CapCut stays as it was. Then press Finish with AI to hand the rest to ChatGPT or Claude.

## Why ${maker.name} builds Nuzky

${makerNote.join("\n\n")}

## From your clips to a reel

Recording is the fun part. Nuzky does the boring one.

1. Your videos and photos. Nuzky opens phone and camera video, including HEVC and variable frame rate.
2. Cuts the ums and retakes. Your ChatGPT or Claude keeps the best take and cuts the ums and long pauses while you watch. One undo takes it all back.
3. Captions in your language. AI on your computer writes them, with the names you say. Fix any word it misheard.
4. Music you're allowed to use. Search CC0 and CC BY music and sound effects; music plays quieter while you talk.
5. Ready for Reels, TikTok and Shorts. Vertical 1080 × 1920 with the sound levelled for social apps, or widescreen up to 4K for YouTube. The preview shows SDR. With HDR footage you can also export in HDR.

## Or hand the cut to ChatGPT or Claude

Sign in with ChatGPT inside Nuzky, with no terminal, or use Claude Code, Codex or any MCP client, and ask for an edit in plain words. It runs on the ChatGPT or Claude plan you already pay for, with no credits to buy: cut the ums and long pauses, add captions, put music under the video, export for Reels. The agent edits the project open in the app. Every change goes through the same undo as yours, your controls lock while it works with a Stop button, and one undo takes the whole run back. You can write to it while it works, attach a screenshot or a video, pick the model and come back to past chats.

## It learns how you edit

Give Nuzky a few raw recordings and the videos you cut from them, or your CapCut drafts. It writes down how you edit in an EDIT.md file, with examples from your own videos: which retakes, filler words and pauses you cut, how long your captions are and where they sit, and how often you zoom. Your AI follows it on every new video, and you can change any line.

## Features

${list(features)}

## Download

${downloads(r)}

Or paste this into Claude Code, Codex or another AI agent: "${agentInstall}".

${updateSteps}

## Questions

${qa(faq)}

## Links

- [Website](${url})
${list(comparisons.map((c) => `[${c.name}](${url}${c.path})`))}
${list(guides.map((g) => `[${g.title}](${url}${g.path})`))}
- [Source code on GitHub](${repo})
- [Release notes](${r.notes})
- [Building from source](${buildFromSource})
- [License](${license})
`;
}

export function comparisonMarkdown(c: Comparison, r: Release) {
  const cell = (s: string) => s.replace(/\|/g, "\\|");
  return `# ${c.title}

> ${c.summary}

${status(r)}

## Nuzky and ${c.rival}, side by side

| | Nuzky | ${c.rival} |
| --- | --- | --- |
${c.rows.map((row) => `| ${cell(row.label)} | ${cell(row.nuzky)} | ${cell(row.rival)} |`).join("\n")}

## Pick Nuzky if

${list(c.pickNuzky)}

## ${c.stayWith}

${list(c.pickRival)}

## ${c.moving.mdHeading}

${list(c.moving.items.map((f) => `${f.title}: ${f.text}`))}

## ${c.faqHeading}

${qa(c.faq)}

## Notes

What this page says about ${c.rival} was checked ${c.checked} against ${c.sources.map((s) => `[${s.label}](${s.href})`).join(", ")}. ${c.fineprint}

- [Nuzky home page](${url})
- [Source code on GitHub](${repo})
`;
}

export function guideMarkdown(g: Guide, r: Release) {
  return `# ${g.title}

> ${g.intro}

${status(r)}

## How it works

${g.steps.map((s, i) => `${i + 1}. ${s.title}. ${s.text}`).join("\n")}

## Good to know

${list(g.details)}

## Questions

${qa(g.faq)}

## Links

- [Nuzky home page](${url})
${list(guides.filter((o) => o !== g).map((o) => `[${o.title}](${url}${o.path}.md)`))}
${list(comparisons.map((c) => `[${c.name}](${url}${c.path}.md)`))}
- [Source code on GitHub](${repo})
`;
}

export function llmsTxt(r: Release) {
  return `# Nuzky

> ${summary}

${status(r)}

No account required, no watermark, no subscription. Editing, captions and export run on the computer; an AI agent the user connects sees the transcript and the frames it inspects. It is an alternative to CapCut for creators who edit on a computer, and it opens their CapCut drafts. It is also an alternative to Descript for those who cut video by editing its transcript. Agents edit video in Nuzky through its MCP server; the agent guide under Source is the one that server serves.

## Pages

- [Nuzky](${url}/index.md): What Nuzky does, its features, how AI agents edit in it, the downloads and answers to common questions
${list(comparisons.map((c) => `[${c.name}](${url}${c.path}.md): ${c.covers}`))}
${list(guides.map((g) => `[${g.title}](${url}${g.path}.md): ${g.description}`))}
- [Everything in one file](${url}/llms-full.txt): Every page above in a single Markdown file
- [Install Nuzky](${url}/install.md): Steps for an AI agent to install the latest release on the user's computer

## Source

- [README](${raw}/README.md): Features, architecture, build steps and the headless CLI
- [Editing with Nuzky for AI agents](${raw}/skills/nuzky-edit/SKILL.md): The MCP workflow for cutting, captioning and exporting a video
- [AI architecture](${raw}/docs/AI-ARCHITECTURE.md): How MCP clients and the in-app AI panel edit a project safely
- [Building from source](${raw}/docs/BUILDING.md): Dependencies and steps for macOS, Windows and Linux

## Optional

- [Behaviour of the editor](${raw}/docs/INTERACTION.md): How every part of the app behaves, in detail
- [Release notes](${r.notes})
- [All releases](${releases})
- [License](${license}): GPL-3.0-or-later
`;
}

const shellVersion = "${v}";
const download = (id: FileId) => `${releases}/download/v${shellVersion}/${fileName[id](shellVersion)}`;
const sh = (lines: string[]) => ["```sh", `v=$(curl -fsSL ${latestJson} | sed -E 's/.*"version" *: *"([^"]+)".*/\\1/')`, ...lines, "```"].join("\n");

export function installMarkdown() {
  return `# Install Nuzky

> For AI agents. The person you work for asked you to install Nuzky, a free, open source desktop video editor (${url}). Install its latest release on this computer, check that it is installed and tell them how to open it and connect you to it.

Before each step, tell the person in a sentence what you are about to do.

## Rules

- Install only the latest published release from GitHub, with the files below. Don't build Nuzky from source or from the main branch, and don't download it from anywhere else.
- Never turn off or get around a protection of the system: don't change Gatekeeper settings or remove the quarantine attribute on macOS, don't turn off SmartScreen or Microsoft Defender or run \`Unblock-File\` on Windows, and don't change SELinux or AppArmor on Linux. When the system asks the person something, tell them what it means and what to click.
- Use \`sudo\` or administrator rights only after the person agrees. Tell them first what the command does and why it needs them. If it asks for a password you can't type, give them the command to run in their own terminal.
- If this computer isn't supported, tell the person why and install nothing.
- If Nuzky is already installed, don't install it again. Tell the person, with the version if the check for their system below shows it. Nuzky updates itself: when a newer version is out, the version number at the bottom of its home screen's sidebar offers Update.
- Install only on the person's own computer. If you run in a cloud sandbox or on a server, tell them and install nothing.

## 1. Check the computer

Nuzky runs on:

${list(systems.map((s) => `${s.name}: ${s.requirement}`))}

It doesn't run on macOS 14 or older, Intel Macs, Windows or Linux on ARM, or Linux without glibc 2.39 or newer (Alpine and other musl systems have no glibc).

- macOS: \`sw_vers -productVersion\` prints the macOS version. \`sysctl -n hw.optional.arm64\` prints 1 on Apple silicon, also in a terminal running under Rosetta; anything else means an Intel Mac.
- Windows, in PowerShell: \`[Environment]::OSVersion.Version.Major\` prints 10 on Windows 10 and 11. \`(Get-CimInstance Win32_Processor).Architecture\` prints 9 on a 64-bit Intel or AMD PC and 12 on ARM.
- Windows through Git Bash (\`uname -s\` starts with MINGW or MSYS) or WSL (\`/proc/version\` mentions Microsoft): this is a Windows computer. Install the Windows version by running the Windows commands with \`powershell.exe -NoProfile -Command\`, not the Linux one. Nuzky's Connect (step 4) sets up agents that run in Windows, so an agent in WSL doesn't get it; tell the person to start their agent in Windows to edit with it.
- Linux: \`uname -m\` prints x86_64 on a 64-bit Intel or AMD PC, \`getconf GNU_LIBC_VERSION\` prints the glibc version, and \`/etc/os-release\` names the distribution.

## 2. The files

${latestJson} holds the latest version in its \`version\` field. The commands below read it into \`v\`. Where curl is missing but wget is installed, use \`wget -qO-\` for \`curl -fsSL\` and \`wget -O\` for \`curl -fL -o\`. Each installer is at \`${releases}/download/v<version>/<file>\`:

| System | File |
| --- | --- |
| macOS | \`${fileName.dmg("<version>")}\` |
| Windows | \`${fileName.exe("<version>")}\` |
| Linux, Ubuntu 24.04 | \`${fileName.deb("<version>")}\` |
| Linux, newer Ubuntu and other distributions | \`${fileName.appimage("<version>")}\` |

## 3. Install

### macOS

Nuzky is already installed if \`/Applications/Nuzky.app\` exists.

If Homebrew is installed (\`command -v brew\` prints a path), install Nuzky with it:

\`\`\`sh
${homebrew}
\`\`\`

Without Homebrew, download the disk image and copy Nuzky to Applications:

${sh([
  "tmp=$(mktemp -d)",
  `curl -fL -o "$tmp/Nuzky.dmg" "${download("dmg")}"`,
  'hdiutil attach -nobrowse -readonly -mountpoint "$tmp/disk" "$tmp/Nuzky.dmg"',
  'ditto "$tmp/disk/Nuzky.app" /Applications/Nuzky.app',
  'hdiutil detach "$tmp/disk"',
])}

If this account can't write to /Applications, ask the person whether to run \`ditto\` with sudo.

Check: \`defaults read /Applications/Nuzky.app/Contents/Info.plist CFBundleShortVersionString\` prints the version, and \`spctl --assess --type execute -v /Applications/Nuzky.app\` says accepted, because Apple notarized Nuzky.

### Windows

Nuzky is already installed if \`HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Nuzky\` exists in the registry.

The installer isn't signed yet. Before you start it, tell the person: if Windows says "Windows protected your PC", click More info, then Run anyway. It installs Nuzky for this Windows user without administrator rights, and downloads Microsoft WebView2 if it's missing. \`/P\` installs with a progress bar and no questions, and puts Nuzky in the Start menu and on the desktop. Write \`curl.exe\`, because \`curl\` in Windows PowerShell is another command.

\`\`\`powershell
$v = (curl.exe -fsSL ${latestJson} | ConvertFrom-Json).version
$setup = Join-Path $env:TEMP "${fileName.exe(shellVersion)}"
curl.exe -fL -o $setup "${download("exe")}"
Start-Process -FilePath $setup -ArgumentList '/P' -Wait
\`\`\`

Check: \`Get-ItemProperty HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Nuzky | Select-Object DisplayVersion, InstallLocation\` shows the version and the folder with \`nuzky-app.exe\`.

### Linux

Nuzky is already installed if \`command -v nuzky-app\` prints a path or \`~/Applications/Nuzky.AppImage\` exists.

On Ubuntu 24.04 (\`ID=ubuntu\` and \`VERSION_ID="24.04"\` in /etc/os-release), download the .deb and let apt check, without installing anything, that this system has the libraries it needs:

${sh(["tmp=$(mktemp -d)", 'deb="$tmp/' + fileName.deb(shellVersion) + '"', `curl -fL -o "$deb" "${download("deb")}"`, 'apt-get install -s "$deb" > /dev/null && echo "$deb"'])}

If apt reports unmet dependencies, install the AppImage below instead. If it prints the path, install the .deb with \`sudo apt install <path>\`. apt needs sudo to install it with the libraries it uses for the whole system, so ask the person first. apt may note that the download is performed unsandboxed as root; that is harmless.

Check: \`dpkg-query -W nuzky\` prints the version.

On newer Ubuntu releases and on any other distribution, install the AppImage, which needs no sudo. Keep the name Nuzky.AppImage without a version: Nuzky updates this file in place, and agents connected to Nuzky run it from this path.

${sh([
  "mkdir -p ~/Applications",
  `curl -fL -o ~/Applications/Nuzky.AppImage.part "${download("appimage")}" && chmod +x ~/Applications/Nuzky.AppImage.part && mv ~/Applications/Nuzky.AppImage.part ~/Applications/Nuzky.AppImage`,
])}

The AppImage needs \`fusermount3\` or \`fusermount\` to start, which a minimal system may lack. If \`command -v fusermount3 fusermount\` prints nothing, install it with the person's agreement, on Arch Linux with \`sudo pacman -S fuse3\`.

Check: \`ls -l ~/Applications/Nuzky.AppImage\` shows an executable file. An AppImage shows its version only in Nuzky, at the bottom of the home screen's sidebar.

## 4. Tell the person how to start

When the check passes, tell the person the version you installed and:

- How to open Nuzky. On a Mac, from Applications or Spotlight; the first time, macOS may ask whether to open an app downloaded from the internet, and they click Open. On Windows, from the Start menu or the desktop. With the .deb, from the app menu. With the AppImage, by double-clicking ~/Applications/Nuzky.AppImage or running it in a terminal.
- How to connect you to Nuzky, so you can edit their videos in it. Nuzky does this itself for Claude Code, Codex and Gemini (Antigravity CLI): in Nuzky, open Settings (Cmd+, on a Mac, Ctrl+, elsewhere, or Settings in the home screen's sidebar), choose AI, and under Agents outside Nuzky click Connect next to their agent. Connect backs up the agent's settings, adds Nuzky's MCP server and turns on Agent access. Then they start a new session of the agent and ask it to edit the video open in Nuzky. For Claude Desktop, Cursor, OpenCode or another agent, the same place copies the setup to paste, and the person turns on Agent access there.

Don't add Nuzky to the agent's settings yourself. Connect writes the path of this copy of Nuzky and turns on Agent access, without which an agent can't edit.
`;
}

export function llmsFullTxt(r: Release) {
  return [homeMarkdown(r), ...comparisons.map((c) => comparisonMarkdown(c, r)), ...guides.map((g) => guideMarkdown(g, r))].join("\n---\n\n");
}

// `Vary` keeps a cache from handing the Markdown to a browser, since `/` serves it to agents that ask for
// `text/markdown`. A page's Markdown names its HTML page as canonical, so search engines index only the page;
// llms-full.txt, which holds both pages, is kept out of the index altogether.
// llms.txt files go out as plain text, which every browser shows instead of downloading.
export function markdownResponse(body: string, { canonical, plain = false, noindex = false }: { canonical?: string; plain?: boolean; noindex?: boolean } = {}) {
  const headers: Record<string, string> = { "Content-Type": `text/${plain ? "plain" : "markdown"}; charset=utf-8`, Vary: "Accept" };
  if (canonical) headers.Link = `<${url}${canonical}>; rel="canonical"`;
  if (noindex) headers["X-Robots-Tag"] = "noindex";
  return new Response(body, { headers });
}
