// The fine print and the pages around it: license, privacy, security, compare and the changelog.
// Same boxes as the install page; build.ts registers each one.

import { GITHUB, esc } from './html.ts';
import { type Icon, icon } from './icons.ts';

const UPDATED = 'December 12, 2026';

/** A page of numbered boxes, the first with the page's big title. */
function deck(name: string, title: string, lede: string, blocks: [string, string][]) {
  return `<main id="main" class="install fine">
<section class="block intro">
  <b class="ptitle"><span>1</span> ${name}</b>
  <h1 class="big">${title}<em class="cursor"></em></h1>
  <p class="lede">${lede}</p>
  ${blocks[0][1]}
</section>
${blocks
  .slice(1)
  .map(([label, body], i) => `<section class="block">\n  <b class="ptitle"><span>${i + 2}</span> ${label}</b>\n  ${body}\n</section>`)
  .join('\n')}
</main>`;
}

const head = (h2: string, p: string) => `<header class="head"><h2>${h2}</h2><p>${p}</p></header>`;
/** Points with an icon each: [icon, bold lead, text]. */
const points = (rows: [Icon, string, string][]) =>
  `<ul class="points">${rows.map(([ic, lead, text]) => `<li data-reveal>${icon(ic)}<div><b>${lead}</b> ${text}</div></li>`).join('')}</ul>`;
const table = (cols: string[], rows: string[][]) =>
  `<div class="table"><table><thead><tr>${cols.map((c) => `<th>${c}</th>`).join('')}</tr></thead><tbody>${rows
    .map((r) => `<tr>${r.map((c, i) => (i ? `<td data-label="${cols[i].replace(/<[^>]+>/g, '')}">${c}</td>` : `<th scope="row">${c}</th>`)).join('')}</tr>`)
    .join('')}</tbody></table></div>`;
const ext = (href: string, label: string) => `<a href="${href}">${label} ↗</a>`;

/** /license/: the MIT License, read from LICENSE, and what Kalipso is built from. */
export function license(text: string) {
  const deps: [string, string, string, string][] = [
    ['Ratatui', 'Draws every pane, tab and popover', 'MIT', 'https://ratatui.rs'],
    ['WezTerm', 'The Kalipso window, pinned and configured', 'MIT', 'https://wezterm.org'],
    ['FiraCode Nerd Font', 'The Kalipso window’s font', 'SIL OFL 1.1', 'https://www.nerdfonts.com'],
    ['crossterm', 'Terminal input and output', 'MIT', 'https://github.com/crossterm-rs/crossterm'],
    ['syntect, two-face', 'Highlighting, with bat’s grammars (each keeps its upstream license)', 'MIT; MIT or Apache-2.0', 'https://github.com/CosmicHorrorDev/two-face'],
    ['portable-pty, tui-term, vt100', 'The Terminal pane’s sessions', 'MIT', 'https://github.com/a-kenji/tui-term'],
    ['pulldown-cmark', 'The Markdown preview', 'MIT', 'https://github.com/pulldown-cmark/pulldown-cmark'],
    ['resvg, image, ratatui-image', 'SVG and picture viewers', 'MIT or Apache-2.0; MIT', 'https://github.com/linebender/resvg'],
    ['ignore, regex', 'Ctrl+P and Alt+F search', 'Unlicense or MIT; MIT or Apache-2.0', 'https://github.com/BurntSushi/ripgrep'],
    ['trash', 'Delete moves files to the Trash', 'MIT', 'https://github.com/Byron/trash-rs'],
    ['Fira Code, Instrument Serif', 'This website’s fonts, from Google Fonts', 'SIL OFL 1.1', 'https://fonts.google.com'],
    ['marked', 'Builds this website from the Markdown docs', 'MIT', 'https://marked.js.org'],
  ];
  return deck(
    'license',
    'License',
    'Kalipso is free and open source under the MIT License. Use it, change it and ship it, commercially too. Keep the notice below with any copy.',
    [
      ['', `<div class="code" data-lang="LICENSE"><pre><code>${esc(text.trim())}</code></pre></div>`],
      [
        'credits',
        head(
          'Standing on<br>open source.',
          `What Kalipso is built from and ships with. The Kalipso window carries the WezTerm and FiraCode licenses in its <code>licenses</code> folder, and <code>Cargo.toml</code> lists every crate. ${ext(`${GITHUB}/blob/main/Cargo.toml`, 'Cargo.toml')}`,
        ) +
          table(
            ['Project', 'What it does here', 'License'],
            deps.map(([name, what, lic, url]) => [`<a href="${url}">${name}</a>`, what, lic]),
          ),
      ],
    ],
  );
}

/** /privacy/: what Kalipso and this site send, and where. */
export function privacy(root: string) {
  return deck(
    'privacy',
    'Privacy',
    `No telemetry, no analytics, no account. Here is every request Kalipso and this website make, and how to turn the optional ones off. Last updated ${UPDATED}.`,
    [
      [
        '',
        points([
          ['eyeoff', 'No telemetry.', 'Kalipso doesn’t collect or send how you use it, what you open or what you type. There is no account to make.'],
          ['lock', 'Your code stays put.', 'Kalipso itself never uploads your files. The agents you open are another matter: see below.'],
          ['file', 'Settings stay local.', 'kalipso-cli saves its settings in <code>~/.config/kalipso/config.json</code>, and nowhere else.'],
        ]),
      ],
      [
        'the app',
        head('What Kalipso<br>sends.', 'Kalipso and kalipso-cli make these requests, and no others.') +
          table(
            ['When', 'To', 'What, and how to stop it'],
            [
              ['Every hour', '<code>github.com</code>', 'Asks which release is the latest: no data about you, only the request. Turn off “Check for updates every hour” under the version button at the right end of kalipso-cli’s footer.'],
              ['You accept an update', '<code>github.com</code>, <code>raw.githubusercontent.com</code>', 'Downloads the installer and the release, and checks its SHA-256.'],
              ['Every minute', '<code>query1.finance.yahoo.com</code>', 'Fetches the footer’s market quotes, in four requests: the same list of symbols for everyone. Turn off “Show market quotes in the footer” in the Layout or Markets popover.'],
              ['You type y to install an agent', 'That agent’s vendor', 'Runs the agent’s official installer, which downloads it.'],
            ],
          ) +
          points([
            ['users', 'Your agents.', 'Claude Code, Codex and the others run as their own programs, unmodified. They send your prompts and code to their providers under those providers’ terms, and log in their own way: Kalipso never sees those credentials.'],
            ['chat', 'Ctrl+K and suggestions.', 'They run <code>claude -p</code> on your Claude plan, under Anthropic’s terms. Kalipso saves nothing from them.'],
            ['plug', 'Language servers.', 'They run on your machine, and each asks before it starts.'],
            ['window', 'The Kalipso window.', 'WezTerm’s own update check is off, so the window makes no requests of its own.'],
          ]),
      ],
      [
        'this site',
        head('What kalipso.sh<br>sees.', 'This website has no cookies, no analytics, no ads and no trackers.') +
          points([
            ['cog', 'Hosting.', `Cloudflare serves kalipso.sh, and GitHub Pages a copy of it. Like any web host, they see your IP address and the pages you ask for. ${ext('https://www.cloudflare.com/privacypolicy/', 'Cloudflare’s privacy policy')}`],
            ['file', 'Fonts.', `Your browser loads the fonts from Google Fonts, which sees your IP address. ${ext('https://policies.google.com/privacy', 'Google’s privacy policy')}`],
            ['github', 'GitHub.', `Your browser asks <code>api.github.com</code> for the latest release, and on the <a href="${root}changelog/">changelog</a> for the list of releases. Answers are kept for 15 minutes.`],
            ['layers', 'Your browser’s storage.', 'The theme and accent you pick, your system’s installer tab, the docs’ pane layout and shell history, and that GitHub cache stay in your browser’s localStorage, under keys starting with <code>kalipso.</code>. Clearing the site’s data removes them.'],
          ]),
      ],
      [
        'questions',
        head('Ask away.', `Questions about this page go in an ${ext(`${GITHUB}/issues`, 'issue on GitHub')}. To report a security problem, see <a href="${root}security/">Security</a>.`),
      ],
    ],
  );
}

/** /security/: how to report a vulnerability, and what Kalipso does to keep you safe. */
export function security(root: string) {
  return deck(
    'security',
    'Security',
    'Found a vulnerability? Please tell us privately, and we will fix it fast.',
    [
      [
        '',
        `<div class="ctas left"><a class="btn primary" href="${GITHUB}/security/advisories/new">${icon('shield')}Report a vulnerability</a><a class="btn" href="${GITHUB}/security">${icon('github')}Security on GitHub ↗</a></div>
  ${points([
    ['lock', 'Privately.', 'GitHub’s private reporting reaches the maintainers only. Please don’t open a public issue for a vulnerability.'],
    ['file', 'What helps.', 'The version (the button at the right end of kalipso-cli’s footer), your system, the steps that show the problem and what an attacker gains.'],
    ['refresh', 'Supported versions.', 'Only the latest release gets fixes. Kalipso checks for releases every hour and installs them once you say yes, so staying current takes one key.'],
  ])}`,
      ],
      [
        'safeguards',
        head('Safe to open<br>anything.', 'A repository you just cloned shouldn’t be able to run code because you opened it. What Kalipso does about that:') +
          points([
            ['plug', 'Language servers ask first.', 'They run the project’s code, so each asks before it starts in a project.'],
            ['git', 'Git runs nothing a repository names.', 'Kalipso’s git never runs programs, hooks or filters that a repository’s own config names.'],
            ['check', 'Checked downloads.', 'Kalipso’s installers and updates check every download against its published SHA-256 before installing it.'],
            ['users', 'Agents keep their rules.', 'Claude Code keeps your permission mode, and every agent its own settings. Kalipso never sees their credentials.'],
            ['chat', 'Ctrl+K has no tools.', 'The editor’s Claude runs with no tools and no project settings, so it can’t run commands.'],
            ['download', 'Installers wait for you.', 'A missing agent’s official installer runs only after you type y.'],
          ]) +
          `<p class="muted">More on what Kalipso sends where: <a href="${root}privacy/">Privacy</a>.</p>`,
      ],
    ],
  );
}

/** /compare/: Kalipso next to the editors and setups people use with coding agents. */
export function compare(root: string) {
  const cols = ['', 'Kalipso', 'Cursor', 'VS Code', 'Zed', 'tmux + agent CLIs'];
  const rows = [
    ['What it is', 'A terminal IDE, kalipso-cli, and its own WezTerm window', 'A desktop editor, forked from VS Code', 'A desktop editor', 'A desktop editor, drawn on the GPU', 'A terminal multiplexer'],
    ['Over SSH', 'Install kalipso-cli on the server and use any terminal', 'Remote SSH, which installs a server there', 'Remote - SSH, which installs a server there', 'Remote development, which installs a server there', 'Yes, it’s a terminal'],
    ['Coding agents', 'Twelve agents’ own CLIs, unmodified, in tabs side by side, each with its own model and skills', 'Cursor’s own agent; other CLIs in its terminal', 'Copilot’s agent mode and extensions; other CLIs in its terminal', 'Zed’s own agent, plus Claude Code, Codex and more through the Agent Client Protocol', 'Any CLI, a pane each'],
    ['After a crash or reboot', 'Every project’s tabs and agent sessions reopen, and one question tells each interrupted agent to continue', 'The window and its chats reopen; an interrupted agent waits for you to ask again', 'The window reopens; terminals start new shells, so CLI agents start over', 'The workspace reopens with its agent threads, to pick up by hand', 'Panes outlive a closed terminal but not a reboot; tmux-resurrect brings back the layout, not the agents’ work'],
    ['Editor', 'Highlighting for 180+ languages, go to definition and problems from language servers, and Claude’s inline suggestions and Ctrl+K edits. No language-server completion, hover or rename yet, and no Vim mode', 'Full VS Code editing, AI completion, extensions', 'Full editing, IntelliSense, a huge extension marketplace', 'Full editing with language servers, and a Vim mode', 'Whichever editor you run in a pane'],
    ['Git', 'Changes, a history graph, branch compare and cherry-pick; Claude writes the commits and pull requests', 'Source Control, plus extensions', 'Source Control, plus extensions', 'A git panel', 'Your own git tools'],
    ['License', 'MIT', 'Proprietary', 'MIT source (Code - OSS); Microsoft’s build under its own license', 'GPL-3.0, with Apache-2.0 parts such as gpui', 'ISC'],
    ['Price', 'Free; agents bill through their own plans', 'Free tier and paid plans', 'Free; Copilot has free and paid plans', 'Free; optional paid AI plans', 'Free'],
  ];
  return deck(
    'compare',
    'Compare',
    'How Kalipso sits next to the tools people already use with coding agents. Fair, we hope, and honest about where Kalipso is behind.',
    [
      ['', table(cols.map((c, i) => (i === 1 ? `<span class="us">${c}</span>` : c)), rows) + `<p class="muted">As of December 2026. These products change fast: if something here is out of date, ${ext(`${GITHUB}/issues`, 'tell us on GitHub')}.</p>`],
      [
        'honestly',
        head(
          'Where others<br>win.',
          'If you live in completion, refactoring tools and extensions, VS Code, Cursor and Zed are far ahead of Kalipso’s editor today. Kalipso bets on the other half of the job: many agents side by side, in any terminal, with the git flow around them.',
        ) +
          points([
            ['users', 'Pick Kalipso', 'to run Claude Code, Codex and the rest together, each on its own model, and review and commit their work without leaving the terminal.'],
            ['refresh', 'Pick Kalipso', 'if a crash, a reboot or an update shouldn’t cost you an afternoon of reopening sessions: every agent picks up where it stopped.'],
            ['terminal', 'Pick Kalipso', 'for servers and SSH: one binary in any terminal, nothing to install on your laptop.'],
            ['braces', 'Pick an editor', `for deep language features today. Kalipso’s list of what isn’t built yet is <a href="${root}docs/cli/#not-built-yet">in the docs</a>.`],
          ]),
      ],
    ],
  );
}

/** /changelog/: every release, filled in by main.ts from GitHub. */
export function changelog() {
  return deck(
    'changelog',
    'Changelog',
    'Every release, newest first. Kalipso installs each one on its own, once you say yes.',
    [
      [
        '',
        `<ol class="releases" id="releases"><li class="muted">Asking GitHub for the releases…</li></ol>
  <p class="muted">Also on ${ext(`${GITHUB}/releases`, 'GitHub')}, with every download and its SHA-256.</p>`,
      ],
    ],
  );
}
