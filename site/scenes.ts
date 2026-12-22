// What the tutorial videos show: the demo project every video opens, and one scene per video, with
// the keys it presses and the replies Claude's stub gives. record.ts plays them.

import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import type { Kalipso } from './record.ts';

/** How many themes kalipso-cli has, counted as build.ts counts them for the site. */
const THEMES = readFileSync(join(import.meta.dirname, '../src/ui/theme.rs'), 'utf8').match(/\("[^"]+", "#\w{6}", "#\w{6}", "#\w{6}"\)/g)?.length;

type Block = { text: string } | { tool: string; input: object };
/**
 * Claude's answer to a message matching `ask`: the first turn, then one per tool result. `json` answers
 * kalipso-cli's `claude -p --json-schema`. `tools` matches only sessions (true) or only `claude -p`
 * without tools (false).
 */
export type Reply = { ask: RegExp; turns: Block[][]; json?: object; think?: number; tools?: boolean };
export type Scene = {
  /** The tutorial's URL name, and the video's file name. */
  name: string;
  /** Changes the demo project before the window opens. */
  setup?: (root: string) => void;
  replies?: Reply[];
  /** Settings for kalipso-cli's config.json, over the defaults record.ts writes. */
  config?: object;
  /** Opens the welcome instead of the project, or the tabs the window's record has if `setup` wrote one. */
  welcome?: boolean;
  /** What the screen shows once the window is ready to film. */
  ready?: string | RegExp;
  /** Whether the pointer shows. */
  mouse?: boolean;
  /** Gets the window ready before filming starts. */
  before?: (k: Kalipso) => Promise<void>;
  run: (k: Kalipso) => Promise<void>;
};

// ---- The demo project: tides, a small Rust program with some history ----

const MAIN = `//! tides: the day's tide table for a port, with a wave for each hour.

mod tide;
mod wave;

use std::env;

fn main() {
    let port = env::args().nth(1).unwrap_or_else(|| "Lisbon".to_string());
    println!("Tides for {port}\\n");
    for (hour, height) in tide::table(&port, 24).iter().enumerate() {
        println!("{hour:02}:00  {height:>4.1} m  {}", wave::bar(*height, tide::MAX));
    }
    println!("\\n{}", wave::wave(41));
}
`;

const TIDE = `//! Tide heights from a simple harmonic model.

use std::f64::consts::PI;

/// Hours from one high tide to the next.
const PERIOD: f64 = 12.42;
/// The highest the sea gets, in meters.
pub const MAX: f64 = 3.6;

/// The sea's height in meters, \`hours\` after midnight.
pub fn height(hours: f64) -> f64 {
    let mean = 2.0;
    let range = 3.2;
    mean + range / 2.0 * (2.0 * PI * hours / PERIOD).cos()
}

/// The height at each hour of the day at \`port\`.
pub fn table(port: &str, hours: usize) -> Vec<f64> {
    let offset = port.len() as f64 * 0.37;
    (0..hours).map(|h| height(h as f64 + offset)).collect()
}
`;

const WAVE = `//! Waves drawn with text, for the tide table.

/// A bar as long as \`height\` is tall, on a scale where \`max\` fills 30 columns.
pub fn bar(height: f64, max: f64) -> String {
    let width = (height / max * 30.0).round() as usize;
    "≈".repeat(width)
}

/// A line of waves, \`width\` columns wide.
pub fn wave(width: usize) -> String {
    let mut line = String::new();
    let mut i = 0;
    while i != width {
        line.push_str("~^");
        i += 2;
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_grow_with_the_tide() {
        assert!(bar(3.0, 4.0).len() > bar(1.0, 4.0).len());
    }
}
`;

const MOON = `//! The moon's phase, which sets how high the tides get.

/// Days from one new moon to the next.
const MONTH: f64 = 29.53;

/// How far into its cycle the moon is, from 0 (new) to 1, \`days\` after a new moon.
pub fn phase(days: f64) -> f64 {
    (days / MONTH).fract()
}

/// The phase's name, as a calendar prints it.
pub fn name(phase: f64) -> &'static str {
    match (phase * 8.0).round() as u8 % 8 {
        0 => "new moon",
        1..=3 => "waxing",
        4 => "full moon",
        _ => "waning",
    }
}
`;

const README = `# tides

The day's tide table for any port, with a wave for each hour, right in your terminal.

\`\`\`sh
cargo run -- Lisbon
\`\`\`

## Ports

| Port   | High tide | Range |
|--------|-----------|-------|
| Lisbon | 06:12     | 3.2 m |
| Porto  | 06:41     | 3.0 m |
| Cádiz  | 05:50     | 2.9 m |

## Roadmap

- [x] A harmonic tide model
- [x] Wave bars beside each hour
- [ ] Moon phases
- [ ] Spring and neap tides

> [!TIP]
> Any port's name works: the table shifts with it.

![The harbor at high tide](assets/harbor.png)

## License

MIT
`;

const LOGO = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 120">
  <rect width="120" height="120" rx="26" fill="#10133a"/>
  <circle cx="80" cy="40" r="17" fill="#f9ed69"/>
  <path d="M8 72q13-13 26 0t26 0t26 0t26 0v40H8z" fill="#05d9e8"/>
  <path d="M8 88q13-13 26 0t26 0t26 0t26 0v24H8z" fill="#08f7be" opacity=".85"/>
</svg>
`;

const HARBOR = `<svg xmlns="http://www.w3.org/2000/svg" width="960" height="540">
  <defs>
    <linearGradient id="sky" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#1b1147"/><stop offset=".65" stop-color="#f70a8d"/><stop offset="1" stop-color="#ffb000"/></linearGradient>
    <linearGradient id="sea" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#05d9e8"/><stop offset="1" stop-color="#0b1a3a"/></linearGradient>
  </defs>
  <rect width="960" height="340" fill="url(#sky)"/>
  <circle cx="640" cy="330" r="96" fill="#f9ed69"/>
  <rect y="330" width="960" height="210" fill="url(#sea)"/>
  <g fill="none" stroke="#e0f7ff" stroke-width="5" stroke-linecap="round" opacity=".55">
    <path d="M40 380q30-18 60 0t60 0t60 0t60 0"/><path d="M520 400q30-18 60 0t60 0t60 0t60 0"/>
    <path d="M200 450q30-18 60 0t60 0t60 0t60 0t60 0"/><path d="M640 490q30-18 60 0t60 0t60 0"/>
  </g>
  <path d="M168 330l14-150h36l14 150z" fill="#e0e5ec"/>
  <path d="M176 245h48v22h-48zM180 290h40v14h-40z" fill="#ff2e63"/>
  <rect x="178" y="156" width="44" height="26" fill="#f9ed69"/>
  <path d="M170 156l30-28l30 28z" fill="#ff2e63"/>
</svg>
`;

const git = (root: string, args: string[], env: object = {}) =>
  execFileSync('git', args, { cwd: root, env: { ...process.env, ...env }, stdio: ['ignore', 'pipe', 'pipe'] });
const write = (root: string, files: Record<string, string>) => {
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), text);
  }
};
const edit = (root: string, path: string, from: string, to: string) => {
  const text = readFileSync(join(root, path), 'utf8');
  if (!text.includes(from)) throw new Error(`${path} has no ${from}`);
  writeFileSync(join(root, path), text.replace(from, to));
};

const PEOPLE = { marina: ['Marina Costa', 'marina@tides.dev'], leo: ['Leo Pratt', 'leo@tides.dev'] } as const;

/** Creates ~/tides: a git repository with a few weeks of history, two branches, tags and an origin. */
export function project(root: string, home: string) {
  mkdirSync(root, { recursive: true });
  git(root, ['init', '-q']);
  const commit = (who: keyof typeof PEOPLE, date: string, message: string, files: Record<string, string> = {}) => {
    write(root, files);
    git(root, ['add', '-A']);
    const [name, email] = PEOPLE[who];
    const when = `2026-${date} +0000`;
    git(root, ['commit', '-q', '--allow-empty', '-m', message], {
      GIT_AUTHOR_NAME: name, GIT_AUTHOR_EMAIL: email, GIT_COMMITTER_NAME: name, GIT_COMMITTER_EMAIL: email, GIT_AUTHOR_DATE: when, GIT_COMMITTER_DATE: when,
    });
  };
  const lines = (text: string, drop: RegExp) => text.split('\n').filter((l) => !drop.test(l)).join('\n');
  commit('marina', '11-02T10:14', 'chore: start tides', {
    'Cargo.toml': '[package]\nname = "tides"\nversion = "0.2.0"\nedition = "2021"\ndescription = "The day\'s tide table for a port, in your terminal"\nlicense = "MIT"\n',
    '.gitignore': '/target\n',
    'Cargo.lock': '# This file is automatically @generated by Cargo.\n# It is not intended for manual editing.\nversion = 4\n\n[[package]]\nname = "tides"\nversion = "0.2.0"\n',
    'src/main.rs': 'fn main() {\n    println!("Tides for Lisbon");\n}\n',
  });
  commit('marina', '11-03T09:40', 'feat(tide): model the tide as a cosine', {
    'src/tide.rs': TIDE.replace(/\n\/\/\/ The height at each[\s\S]*/, '\n').replace('pub fn table', 'fn table'),
    'src/main.rs': lines(MAIN, /wave/),
  });
  commit('leo', '11-05T16:22', 'feat(wave): draw a bar beside each hour', {
    'src/wave.rs': WAVE.replace(/\n\/\/\/ A line of waves[\s\S]*?\n}\n/, ''),
    'src/main.rs': lines(MAIN, /wave::wave/),
    'src/tide.rs': TIDE.replace('    let offset = port.len() as f64 * 0.37;\n', '').replace('h as f64 + offset', 'h as f64'),
  });
  commit('marina', '11-06T11:05', 'docs: write the README', { 'README.md': README.replace(/\n## Ports[\s\S]*?(?=\n## Roadmap)/, '').replace(/\n> \[!TIP\][\s\S]*?\n\n/, '\n').replace(/\n!\[[\s\S]*?\n\n/, '\n') });
  git(root, ['tag', 'v0.1.0']);
  git(root, ['switch', '-q', '-c', 'feat/ports']);
  commit('leo', '11-07T14:31', "feat(tide): shift the table by the port's name", { 'src/tide.rs': TIDE });
  commit('leo', '11-08T10:02', 'docs(readme): list the ports and their high tides', {
    'README.md': README.replace(/\n!\[[\s\S]*?\n\n/, '\n'),
  });
  git(root, ['switch', '-q', 'main']);
  commit('marina', '11-09T18:47', 'feat(wave): end the table with a line of waves', { 'src/wave.rs': WAVE, 'src/main.rs': MAIN });
  git(root, ['merge', '-q', '--no-ff', 'feat/ports', '-m', 'Merge pull request #2 from tides/feat/ports'], {
    GIT_AUTHOR_DATE: '2026-11-10T09:30 +0000', GIT_COMMITTER_DATE: '2026-11-10T09:30 +0000',
  });
  write(root, { 'assets/logo.svg': LOGO, 'assets/harbor.svg': HARBOR });
  execFileSync('ffmpeg', ['-loglevel', 'error', '-y', '-i', join(root, 'assets/harbor.svg'), join(root, 'assets/harbor.png')]);
  commit('marina', '11-12T12:20', 'docs(readme): add the harbor picture and a logo', { 'README.md': README });
  git(root, ['tag', 'v0.2.0']);
  // An agent's branch, for the compare in "A team of agents".
  git(root, ['switch', '-q', '-c', 'agent/moon']);
  commit('leo', '12-11T15:12', "feat(moon): work out the moon's phase", { 'src/moon.rs': MOON, 'src/main.rs': MAIN.replace('mod tide;', 'mod moon;\nmod tide;') });
  commit('leo', '12-11T15:40', "feat: print the moon's phase over the table", {
    'src/main.rs': MAIN.replace('mod tide;', 'mod moon;\nmod tide;').replace('    println!("Tides for {port}\\n");', '    println!("Tides for {port}, {}\\n", moon::name(moon::phase(12.0)));'),
  });
  git(root, ['switch', '-q', 'main']);
  const origin = join(home, '.remote/tides.git');
  execFileSync('git', ['init', '-q', '--bare', origin]);
  git(root, ['remote', 'add', 'origin', origin]);
  git(root, ['push', '-q', '-u', 'origin', 'main', 'feat/ports', '--tags']);
}

// ---- Claude's replies ----

const say = (text: string): Block => ({ text });
const tool = (name: string, input: object): Block => ({ tool: name, input });

const FIX_LOOP: Reply = {
  ask: /loop never end/,
  tools: true,
  turns: [
    [say("I'll read the loop first."), tool('Read', { file_path: '@/src/wave.rs' })],
    [
      say(
        '`i` goes up by 2, so it only ever lands on even numbers. With an odd `width`, like the 41 that `main` asks for, `i` jumps from 40 to 42 and never equals 41, so `i != width` stays true forever.\n\nStopping once `i` reaches `width` fixes it:',
      ),
      tool('Edit', { file_path: '@/src/wave.rs', old_string: '    while i != width {', new_string: '    while i < width {' }),
    ],
    [say('Fixed: `wave` now stops at `width` whatever its parity, so `cargo run` prints the table and ends.')],
  ],
};

const COMMITS: Reply = {
  ask: /You write git commits/,
  turns: [],
  think: 1.5,
  json: {
    commits: [
      { message: 'fix(wave): stop the line of waves on odd widths\n\nThe loop stepped by two and waited for i to equal width, so an odd\nwidth never ended it.', files: ['src/wave.rs'] },
      { message: 'feat(cli): take the number of hours as a second argument', files: ['src/main.rs'] },
      { message: 'docs: show the hours argument and start a changelog', files: ['README.md', 'CHANGELOG.md'] },
    ],
  },
};

/** The uncommitted work "Commits that write themselves" starts from, on a branch of its own. */
/** A branch with four changes to commit: the wave fix (unless Claude is to make it), hours, and docs. */
function hoursBranch(root: string, fixed = true) {
  git(root, ['switch', '-q', '-c', 'feat/hours']);
  if (fixed) edit(root, 'src/wave.rs', 'while i != width', 'while i < width');
  edit(root, 'src/main.rs', '    for (hour, height) in tide::table(&port, 24)', '    let hours = env::args().nth(2).and_then(|h| h.parse().ok()).unwrap_or(24);\n    for (hour, height) in tide::table(&port, hours)');
  edit(root, 'README.md', 'cargo run -- Lisbon\n', "cargo run -- Lisbon       # today's 24 hours\ncargo run -- Porto 12     # the next 12\n");
  write(root, { 'CHANGELOG.md': '# Changelog\n\n## Unreleased\n\n- Take the number of hours as a second argument.\n- End the line of waves on odd widths.\n' });
}

// ---- Steps more than one scene takes ----

async function openFile(k: Kalipso, name: string, what = 'Find a file by fuzzy name') {
  await k.press('Ctrl+P', what, 'ctrl+p', 0.8);
  k.say(`"${name}"`, 'Type a few letters of its name');
  await k.type(name, 90);
  await k.wait(1.1);
  await k.press('Enter', 'Open it', 'Return', 1.4);
}

/** Selects `count` lines from line `from` of the open file. */
async function select(k: Kalipso, from: number, count: number, what: string) {
  k.say('Ctrl+G', `Go to line ${from}`);
  await k.wait(0.4);
  k.key('ctrl+g');
  await k.wait(0.5);
  await k.type(`${from}\n`);
  await k.wait(0.6);
  k.say('Shift+↓', what);
  await k.wait(0.3);
  for (let i = 0; i < count; i++) k.key('shift+Down'), await k.wait(0.22);
  await k.wait(0.8);
}

async function askAboutTheLoop(k: Kalipso) {
  await select(k, 13, 4, 'Select the loop');
  await k.press('Alt+K', "Mention the file and the selected lines in Claude's prompt", 'alt+k', 1.4);
  k.say('"why does this loop never end?"', 'Ask your question');
  await k.type('why does this loop never end?');
  await k.wait(0.6);
  await k.press('Enter', 'Send it', 'Return', 1);
}

async function acceptTheFix(k: Kalipso) {
  await k.until('(proposed)', 40);
  k.say('(proposed)', "Claude's change opens in the editor, as a diff against the file");
  k.poster();
  await k.wait(4);
  await k.press('Alt+←', 'Go to the proposed tab', 'alt+Left', 1.4);
  await k.press('Ctrl+S', 'Accept it, and Claude writes the file', 'ctrl+s', 1);
  await k.until(/Fixed: /, 30);
}

/** A small project of its own beside ~/tides, for the project tabs, trusted by Claude Code like it. */
function sibling(root: string, name: string, files: Record<string, string>) {
  const dir = join(dirname(root), name);
  mkdirSync(dir, { recursive: true });
  git(dir, ['init', '-q']);
  write(dir, files);
  git(dir, ['add', '-A']);
  const [who, email] = PEOPLE.marina;
  const when = '2026-11-20T10:00 +0000';
  git(dir, ['commit', '-q', '-m', 'chore: start ' + name], {
    GIT_AUTHOR_NAME: who, GIT_AUTHOR_EMAIL: email, GIT_COMMITTER_NAME: who, GIT_COMMITTER_EMAIL: email, GIT_AUTHOR_DATE: when, GIT_COMMITTER_DATE: when,
  });
  const settings = join(dirname(root), '.claude.json');
  const claude = JSON.parse(readFileSync(settings, 'utf8'));
  claude.projects[dir] = claude.projects[root];
  writeFileSync(settings, JSON.stringify(claude));
}

/** Taps AltGr, then presses `key`, and checks the window went to the tab whose pane is `pane`. */
async function altgr(k: Kalipso, key: string, label: string, text: string, pane: number) {
  k.say(`AltGr, ${label}`, text);
  await k.wait(0.8);
  k.key('ISO_Level3_Shift');
  await k.wait(0.45);
  k.key(key);
  await k.wait(0.5);
  if (k.focus() !== String(pane)) throw new Error(`AltGr, ${label} went to pane ${k.pane}, not ${pane}`);
  await k.wait(1.8);
}

/** Opens a new project tab on the welcome, and the project there that `name` finds. */
async function openTab(k: Kalipso, name: string, text: string) {
  const before = k.focus();
  await k.press('Ctrl+Shift+T', text, 'ctrl+shift+t', 0.3);
  await k.until(() => k.focus() !== before, 10);
  await k.until('Open a folder');
  k.say(`"${name}"`, 'Type to find the project');
  await k.wait(0.4);
  await k.type(name, 90);
  await k.wait(1);
  await k.press('Enter', 'Open it: its own files, editor and Claude Code', 'Return', 0.3);
  await k.until('for shortcuts');
}

/**
 * The Kalipso window "Agents that carry on" opens to: these projects, in this order, as in a real
 * window of sixteen, each in its folder under home. kalipso has its real code; the others a README.
 * Each lists the Claude Code tabs its session reopens.
 */
const WINDOW: [string, number][] = [
  ['labs/linkedin-spider', 0], ['Documents/quantika', 1], ['labs/kalipso', 2], ['labs/claudia', 0],
  ['labs/solucky.me/solucky', 0], ['labs/kwami-labs/kwami.io', 0], ['labs/nexow.studio/auris-nm', 0],
  ['labs/nexow.studio/nexow-studio', 1], ['labs/nexow.ai/nexow', 0], ['labs/nexow.ai/onelove', 0],
  ['labs/nexow.ai/metagora', 0], ['labs/nexow.ai/video-studio', 0], ['labs/phone-farm/social-factory', 0],
  ['labs/darwinagents.com/darwin-agents', 0], ['Documents/claude-jobs', 0], ['Documents/aurea-exit', 0],
];
const KALIPSO = join(dirname(fileURLToPath(import.meta.url)), '..');

/** Writes the window's record and each project's session under `home`, as Kalipso keeps them. */
function sixteen(home: string) {
  const settings = join(home, '.claude.json');
  const claude = JSON.parse(readFileSync(settings, 'utf8'));
  const config = join(home, '.config/kalipso');
  const tabs = WINDOW.map(([rel, agents], i) => {
    const dir = join(home, rel);
    const name = rel.split('/').at(-1)!;
    if (name === 'kalipso') execFileSync('git', ['clone', '-q', '--depth', '1', '--branch', 'dev', `file://${KALIPSO}`, dir]);
    else {
      mkdirSync(dir, { recursive: true });
      git(dir, ['init', '-q']);
      write(dir, { 'README.md': `# ${name}\n` });
    }
    claude.projects[dir] = claude.projects[join(home, 'tides')];
    const files = name === 'kalipso' ? [{ path: join(dir, 'src/project/session.rs'), line: 0, column: 0 }] : [];
    const session = { root: dir, files, file: 0, tabs: Array.from({ length: agents }, () => ({ kind: 'claude', session: null })), tab: 0 };
    write(join(config, 'sessions'), { [`${dir.replace(/[^A-Za-z0-9]/g, '-')}.json`]: JSON.stringify(session) });
    return { pane: i + 1, root: dir, title: name };
  });
  writeFileSync(settings, JSON.stringify(claude));
  write(config, { 'window.json': JSON.stringify([{ active: 2, tabs }]) });
}

/** What the agents work on, so long that only the window closing stops them. */
const TASKS: [string, string][] = [
  ['kalipso', 'Write tests for every public function in src/project/session.rs'],
  ['kalipso', 'Review the Changes tab code and list what could be simpler'],
  ['quantika', 'Backtest the momentum strategy on the last five years'],
  ['nexow-studio', 'Fix the layout shift on the home page and check every page after'],
];
const BUSY: Reply = { ask: new RegExp(TASKS.map(([, task]) => task).join('|')), tools: true, think: 900, turns: [[say('Done.')]] };
const CARRY_ON: Reply = {
  ask: /continue\s*$/,
  tools: true,
  think: 6,
  turns: [[say(`Picking up where I stopped. The session was cut off mid-task, so I'll check what's already done before going on.\n\n${'Reading what changed so far, then the next step of the plan. '.repeat(40)}`)]],
};

/** Types into the Terminal pane of the project tab titled `title`, off camera, as a person would. */
async function prompt(k: Kalipso, title: string, text: string, tab = 0) {
  const panes: { pane_id: number; title: string }[] = JSON.parse(k.cli('list', '--format', 'json'));
  const pane = String(panes.find((p) => p.title === title)!.pane_id);
  const send = (bytes: string) => k.cli('send-text', '--no-paste', '--pane-id', pane, bytes);
  send('\x1b[1;7D'); // Ctrl+Alt+←: from the Explorer round to the Terminal pane.
  await k.wait(0.4);
  for (let i = 0; i < tab; i++) send('\x1b[1;2C'), await k.wait(0.4); // Shift+→: the next tab.
  send(text);
  await k.wait(0.6);
  send('\r');
  await k.wait(0.6);
  for (let i = 0; i < tab; i++) send('\x1b[1;2D'), await k.wait(0.4);
}

// ---- The scenes ----

export const SCENES: Scene[] = [
  {
    name: 'first-session',
    welcome: true,
    ready: 'Open a folder',
    replies: [FIX_LOOP],
    async run(k) {
      k.chapter('open-a-project');
      k.say('kalipso', 'The welcome lists the git repositories in your home folder');
      await k.wait(2.5);
      await k.press('Enter', 'Open ~/tides', 'Return', 1);
      await k.until('for shortcuts');
      k.say('1 Explorer · 2 Editor · 3 Terminal', 'Claude Code starts in the Terminal pane');
      await k.wait(3.5);
      k.chapter('move-between-tabs-and-panes');
      await k.press('Alt+→', 'The next tab: Changes', 'alt+Right');
      await k.press('Alt+→', 'The next tab: History, every branch as a graph', 'alt+Right', 2.2);
      await k.press('Alt+Z', 'Zoom the focused pane to the whole screen', 'alt+z', 2.6);
      await k.press('Alt+Z', 'And back', 'alt+z');
      await k.press('Alt+1', "The focused pane's first tab", 'alt+1');
      k.chapter('open-a-file');
      await openFile(k, 'wave');
      k.chapter('ask-claude-about-it');
      await askAboutTheLoop(k);
      k.chapter('accept-or-reject-a-change');
      await acceptTheFix(k);
      k.say('', 'The gutter marks the changed line, against git’s HEAD');
      await k.wait(4);
      k.chapter('leave-and-come-back');
      await k.press('Alt+O', 'Back to the welcome, to open another folder', 'alt+o', 1.2);
      await k.press('y', 'Yes: the Terminal pane closes', 'y', 2.2);
      await k.press('Enter', 'Reopen it: your files come back at their cursors', 'Return', 1);
      await k.until('for shortcuts');
      await k.wait(3);
    },
  },
  {
    name: 'git-flow',
    mouse: true,
    setup: hoursBranch,
    replies: [
      {
        ask: /Review (all )?the uncommitted/,
        tools: true,
        turns: [
          [
            say(
              "Nothing blocks this change. Three findings, most severe first:\n\n1. **src/main.rs:11**: an hours argument that isn't a number falls back to 24 without a word. Print a usage line instead, so `tides Porto twelve` doesn't look like it worked.\n2. **src/wave.rs:13**: with an odd `width` the line is one column too wide, because each step pushes two characters. `line.truncate(width)` after the loop keeps it exact.\n3. **src/wave.rs**: no test covers `wave`. One for an odd width would have caught the endless loop.",
            ),
          ],
        ],
      },
      COMMITS,
      {
        ask: /You write a GitHub pull request/,
        turns: [],
        think: 1.5,
        json: {
          title: 'feat(cli): choose how many hours the table shows',
          body: "## Summary\n\nThe table can now cover fewer or more than 24 hours, and the line of waves under it ends on odd widths.\n\n## Changes\n\n- Take the number of hours as a second argument, 24 by default.\n- Stop `wave` once it reaches its width.\n- Show the argument in the README and start a changelog.\n\n## Testing\n\n`cargo test`, and `cargo run -- Porto 12` prints twelve rows and ends.",
        },
      },
    ],
    async run(k) {
      k.chapter('see-what-changed');
      k.say('', 'Four files changed on feat/hours');
      await k.wait(2);
      await k.press('Alt+2', 'Show the Explorer’s Changes tab', 'alt+2', 2);
      await k.press('↓', 'Move through the changed files', 'Down', 0.9);
      await k.press('Enter', "Show a file's diff against HEAD", 'Return', 2.6);
      k.say('Changes', 'Click the tab to come back');
      await k.click('Changes');
      await k.wait(0.8);
      await k.press('↓', 'The next file', 'Down', 0.6);
      await k.press('Enter', 'And its diff', 'Return', 2.6);
      await k.click('Changes');
      await k.wait(0.8);
      k.chapter('choose-what-goes-in');
      await k.press('Space', 'Choose a file', 'space', 1.2);
      await k.press('Space', 'Or unchoose it', 'space', 1.2);
      await k.press('a', 'Choose all files, or none', 'a', 1.8);
      k.chapter('ask-for-a-review-first');
      await k.press('r', 'A Claude Code tab reviews the chosen changes', 'r', 1);
      await k.until(/Nothing blocks/, 40);
      k.say('', 'It looks for bugs, edge cases and security problems, and only reports');
      await k.wait(5);
      k.say('Changes', 'Back to the Changes tab');
      await k.click('Changes');
      await k.wait(1.2);
      k.chapter('let-claude-write-the-commits');
      await k.press('c', 'Send the chosen diff to Claude', 'c', 0.5);
      await k.until(/these 3 commits/, 40);
      k.say('', 'Conventional Commits, one per fix, feature and docs change');
      k.poster();
      await k.wait(5);
      await k.press('y', 'Make them, with your own git, identity and hooks', 'y', 2.5);
      k.chapter('open-a-pull-request');
      await k.click('Explorer');
      await k.wait(0.4);
      k.key('alt+2');
      await k.wait(0.8);
      await k.press('P', 'Pick the branch to merge into', 'P', 1.4);
      await k.press('Enter', 'main', 'Return', 0.5);
      await k.until(/open this pull request/, 40);
      k.say('', 'Claude writes the title and a Summary, Changes and Testing');
      await k.wait(5);
      await k.press('n', 'Not yet: y pushes the branch and opens it with gh', 'n', 1.5);
      k.chapter('look-back');
      await k.click('Explorer');
      await k.wait(0.4);
      k.key('alt+2');
      await k.wait(0.6);
      await k.press('Shift+→', 'Switch to the History tab', 'shift+Right', 1.6);
      await k.press('Alt+Z', 'Zoom it: every branch, remote branch and tag', 'alt+z', 3.2);
      await k.press('Alt+Z', 'And back', 'alt+z', 1);
      await k.press('Enter', 'Show a commit and its diff', 'Return', 2.6);
      await k.press('↓', 'The commit before', 'Down', 0.6);
      await k.press('Enter', 'And its diff', 'Return', 2.6);
    },
  },
  {
    name: 'agents',
    mouse: true,
    setup(root) {
      const home = dirname(root);
      write(home, {
        '.claude/skills/tide-check/SKILL.md': '---\nname: tide-check\ndescription: Check a port\'s tide table against the harbor\'s published times\n---\n\nRun `cargo run -- <port>` and compare its high tides with the Ports table in README.md.\n',
      });
      write(root, {
        '.claude/skills/release-notes/SKILL.md': '---\nname: release-notes\ndescription: Write the release notes for the next tag from the commits since the last one\n---\n\nRead `git log $(git describe --tags --abbrev=0)..HEAD` and write CHANGELOG.md\'s next section.\n',
      });
      git(root, ['add', '-A']);
      git(root, ['commit', '-qm', 'chore: add a release-notes skill'], { GIT_AUTHOR_DATE: '2026-12-01T10:00 +0000', GIT_COMMITTER_DATE: '2026-12-01T10:00 +0000' });
      git(root, ['push', '-q', 'origin', 'main']);
    },
    replies: [
      {
        ask: /tide-check/,
        tools: true,
        turns: [[say("Today's table for Lisbon matches the harbor's: high tides at 06:12 and 18:37, within two minutes of the published times.")]],
      },
    ],
    async run(k) {
      k.chapter('open-a-tab-for-another-agent');
      await k.press('Alt+←', 'Walk the tabs to the Terminal pane', 'alt+Left', 1.2);
      await k.press('Alt+T', 'Open a new tab, which asks what to run', 'alt+t', 2.6);
      k.poster();
      await k.press('3', 'Codex. If it isn’t installed, its tab offers the official installer', '3', 3.6);
      await k.press('Alt+W', 'Close the focused tab', 'alt+w', 1.2);
      await k.press('Alt+T, 1', 'A plain terminal, for tests next to the agents', ['alt+t', '1'], 1.4);
      k.say('"cargo test"', 'Run anything');
      await k.type('cargo test\n', 70);
      await k.until(/test result/, 60);
      await k.wait(2);
      k.chapter('switch-between-them');
      await k.press('Shift+←', 'The previous tab', 'shift+Left', 1.8);
      await k.press('Shift+→', 'The next tab', 'shift+Right', 1.6);
      k.chapter('give-each-session-its-own-model');
      k.say('Claude ▴', 'Pick the model and effort new Claude tabs start with');
      await k.click('Claude ▴');
      await k.wait(1.6);
      await k.click('Model: claude-haiku-5-5');
      await k.wait(1);
      await k.click('Effort: low');
      await k.wait(1.2);
      k.key('Escape');
      await k.press('Alt+T, 2', 'A Claude Code tab on Haiku 5.5 at low effort', ['alt+t', '2'], 1);
      await k.until('for shortcuts');
      k.say('', 'The other tabs keep their own models');
      await k.wait(2.5);
      k.chapter('use-their-skills');
      k.say('Skills ▴', "Every agent's skills, with a ✓ on those that are on");
      await k.click('Skills ▴');
      await k.wait(2.4);
      k.say('/tide-check', "Type its call into that agent's tab");
      await k.click('/tide-check');
      await k.wait(1.6);
      if (k.screen().some((l) => l.includes('Skills:'))) k.key('Escape'), await k.wait(0.5);
      await k.press('Enter', 'Run it', 'Return', 1);
      await k.until(/matches the harbor/, 30);
      await k.wait(3);
      k.chapter('give-each-agent-its-own-branch');
      await k.press('Alt+→', 'Back to the Explorer', 'alt+Right', 0.6);
      await k.press('Alt+3', 'History shows each agent’s branch as it commits: agent/moon', 'alt+3', 3.5);
      k.chapter('bring-their-work-in');
      await k.press('Alt+2', 'The Changes tab', 'alt+2', 1);
      await k.press('b', "Compare two branches: the agent's", 'b', 1.4);
      k.say('"agent/moon"', 'Pick the agent’s branch');
      await k.type('moon', 90);
      await k.wait(0.8);
      k.key('Return');
      await k.wait(1.4);
      await k.press('Enter', 'Then yours: main', 'Return', 3.2);
      await k.press('p', 'Cherry-pick the selected commit onto your branch', 'p', 1.6);
      await k.press('y', 'It asks first', 'y', 3);
    },
  },
  {
    name: 'make-it-yours',
    mouse: true,
    async run(k) {
      k.chapter('pick-a-theme');
      k.say('Theme ▴', `${THEMES} themes, each a preview as you move`);
      await k.click('Theme ▴');
      await k.wait(1.6);
      for (let i = 0; i < 6; i++) k.key('Down'), await k.wait(1.1);
      k.poster();
      await k.press('Enter', 'Keep Netrunner', 'Return', 1.6);
      k.say('Theme ▴', 'Click it again to close the list');
      await k.click('Theme ▴');
      await k.wait(1.2);
      k.chapter('shape-the-panes');
      await k.press('Ctrl+B', 'Hide the Explorer', 'ctrl+b', 1.6);
      await k.press('Ctrl+B', 'And show it', 'ctrl+b', 1.4);
      await k.press('Alt+Z', 'Zoom the focused pane', 'alt+z', 1.8);
      await k.press('Alt+Z', 'And back', 'alt+z', 1.2);
      k.say('Layout ▴', 'Layouts, hidden panes, dotfiles and market quotes');
      await k.click('Layout ▴');
      await k.wait(2.2);
      await k.click('Layout: wide terminal');
      await k.wait(2.2);
      // In the Kalipso window the list runs past the screen, so type to find the row.
      k.say('"market"', 'Type to filter the list, as in every popover');
      await k.type('market', 110);
      await k.wait(1);
      await k.press('Enter', 'Show market quotes in the footer', 'Return', 3);
      for (let i = 0; i < 6; i++) k.key('BackSpace'), await k.wait(0.08);
      await k.wait(0.6);
      await k.click('Layout: default');
      await k.wait(1.6);
      k.key('Escape');
      await k.wait(0.6);
      k.chapter('turn-on-a-language-server');
      await openFile(k, 'main');
      await k.press('Ctrl+F', 'Find text in the file', 'ctrl+f', 0.6);
      await k.type('table(');
      await k.wait(0.5);
      k.key('Return');
      await k.wait(0.4);
      k.key('Escape', 'Left');
      await k.press('F12', 'Go to definition. The first time, it asks to start the server', 'F12', 1.6);
      await k.press('y', 'Yes, for this project', 'y', 2);
      k.say('F12', 'Again, once rust-analyzer is up');
      await k.retry('F12', () => k.screen().some((l) => l.includes('pub fn table')));
      k.say('', 'rust-analyzer found tide::table');
      await k.wait(2.4);
      await k.press('Shift+F12', 'Come back', 'shift+F12', 2);
      k.chapter('choose-claudes-model-and-effort');
      k.say('Claude ▴', 'The model and effort new Claude tabs start with');
      await k.click('Claude ▴');
      await k.wait(3.4);
      k.key('Escape');
      k.chapter('updates');
      k.say('v0.23.0 ▴', 'Updates ask first. This turns the hourly check off');
      await k.click('▴', -1);
      await k.wait(3);
      k.key('Escape');
      await k.wait(0.8);
    },
  },
  {
    name: 'ask-in-the-editor',
    mouse: true,
    replies: [
      {
        ask: /Q: where does 12\.42/,
        tools: true,
        turns: [
          [
            say(
              "Picking up from the popover: 12.42 hours is the semidiurnal tide's period. To model spring and neap tides, add a second cosine with the sun's 12.00-hour period: where the two line up, around new and full moon, the range grows.\n\nWant me to add it to `height`?",
            ),
          ],
        ],
      },
      {
        ask: /Question: where does 12\.42/,
        tools: false,
        think: 1.2,
        turns: [
          [
            say(
              "It's the semidiurnal tidal period: 12 hours 25 minutes between high tides. The moon comes back over the same place every 24 h 50 min, and most coasts get two high tides in that time, one under the moon and one on the far side of the Earth.",
            ),
          ],
        ],
      },
      {
        ask: /Request: take the range/,
        tools: false,
        json: {
          code: "/// The sea's height in meters, `hours` after midnight, for a tide `range` meters high.\npub fn height(hours: f64, range: f64) -> f64 {\n    let mean = 2.0;\n    mean + range / 2.0 * (2.0 * PI * hours / PERIOD).cos()\n}",
        },
        turns: [],
      },
      {
        ask: /Request: Fix:/,
        tools: false,
        json: { code: '    (0..hours).map(|h| height(h as f64 + offset, 3.2)).collect()' },
        turns: [],
      },
      { ask: /You complete code/, tools: false, json: { insert: '0.4;' }, turns: [] },
    ],
    async run(k) {
      k.chapter('ask-about-a-selection');
      await openFile(k, 'tide', 'Find a file and open it');
      await select(k, 10, 6, 'Select height');
      await k.press('Ctrl+K', 'Open the popover by the cursor, in Ask mode', 'ctrl+k', 1);
      k.say('"where does 12.42 come from?"', 'Ask, then press Enter');
      await k.type('where does 12.42 come from?');
      await k.wait(0.6);
      k.key('Return');
      await k.until(/far side/, 40);
      k.poster();
      await k.wait(4.5);
      k.chapter('have-claude-edit-it');
      await k.press('Tab', 'Switch from Ask to Edit', 'Tab', 1);
      k.say('"take the range as a parameter"', 'Describe the change, then press Enter');
      await k.type('take the range as a parameter');
      await k.wait(0.6);
      k.key('Return');
      await k.until(/range: f64\) -> f64/, 40);
      k.say('', 'The change lands as one step: one Ctrl+Z takes it back');
      await k.wait(3.5);
      k.chapter('fix-a-problem');
      await k.press('Ctrl+S', 'Save it. The language server checks saved files', 'ctrl+s', 1.2);
      await k.press('F8', 'Go to the next problem. The first time, it asks to start the server', 'F8', 1.4);
      await k.press('y', 'Yes, for this project', 'y', 2);
      k.say('F8', 'The next problem: table() calls height() with one argument');
      // Line 19 once height lost its `let range`, under the tab bar.
      await k.retry('F8', () => k.cursor().row === 20);
      await k.wait(2.4);
      await k.press('Ctrl+K', 'Opens in Edit mode, with "Fix: " and the problem typed', 'ctrl+k', 2.4);
      await k.press('Enter', 'Have Claude fix that line', 'Return', 0.5);
      await k.until(/offset, 3\.2\)/, 40);
      await k.wait(1.5);
      await k.press('Ctrl+S', 'Save the fix', 'ctrl+s', 1.5);
      k.chapter('carry-on-in-a-session');
      await select(k, 10, 6, 'Select height again');
      await k.press('Ctrl+K', 'Ask about it', 'ctrl+k', 0.6);
      await k.type('where does 12.42 come from?');
      k.key('Return');
      await k.until(/far side/, 40);
      await k.wait(1.5);
      await k.press('Alt+K', 'Carry the thread on in a new Claude Code tab', 'alt+k', 1);
      await k.until(/Want me to add it/, 40);
      await k.wait(3.5);
      k.chapter('turn-on-suggestions');
      k.say('Claude ▴', 'Suggest code as you type: off until you turn it on');
      await k.click('Claude ▴');
      await k.wait(1.6);
      // In the Kalipso window the list runs past the screen, so type to find the row.
      await k.type('suggest', 110);
      await k.wait(0.8);
      await k.press('Enter', 'Turn it on', 'Return', 1.4);
      k.key('Escape');
      k.say('Click', 'Back to the editor');
      await k.click('pub fn table');
      await k.wait(0.8);
      await k.press('Ctrl+End', 'The end of the file', 'ctrl+End', 0.6);
      k.say('"pub const MIN: f64 = "', 'Type, and pause at the end of a line');
      await k.type('\n/// The lowest the sea gets, in meters.\npub const MIN: f64 = ', 60);
      await k.until(/= 0\.4;/, 30);
      k.say('', "Claude's suggestion shows dim after the cursor");
      await k.wait(2.5);
      await k.press('Tab', 'Take it', 'Tab', 2);
    },
  },
  {
    name: 'find-and-read',
    async run(k) {
      k.chapter('find-a-file');
      await k.press('Ctrl+P', 'Open file: every file in the project', 'ctrl+p', 0.8);
      k.say('"wavrs"', 'A few letters of its name, in order');
      await k.type('wavrs', 120);
      await k.wait(1.4);
      await k.press('Enter', 'Open src/wave.rs', 'Return', 1.6);
      k.chapter('search-the-project');
      await k.press('Alt+F', 'Search the project', 'alt+f', 0.8);
      k.say('"height("', 'The text to find');
      await k.type('height(', 90);
      await k.wait(0.6);
      await k.press('Enter', 'Every match, as path:line: text', 'Return', 2.4);
      k.poster();
      await k.press('↓', 'Pick one: the call in table()', 'Down', 1);
      await k.press('Enter', 'Open it at its line', 'Return', 1.4);
      k.chapter('jump-to-definitions');
      k.key('Left');
      await k.press('F12', "Go to the definition of what's under the cursor", 'F12', 1.6);
      await k.press('y', 'The first time, say yes to the language server', 'y', 2);
      k.say('F12', 'Again, once rust-analyzer is up');
      // Line 11, under the tab bar.
      await k.retry('F12', () => k.cursor().row === 12);
      k.say('', 'pub fn height, the definition');
      await k.wait(2.4);
      await k.press('Shift+F12', 'Come back', 'shift+F12', 2.2);
      k.chapter('read-markdown-and-svg');
      await openFile(k, 'readme', 'README.md shows as GitHub renders it');
      await k.wait(2);
      await k.press('PgDn', 'Scroll the preview', 'Next', 2.4);
      await k.press('Alt+V', 'Switch to the code', 'alt+v', 2.4);
      await k.press('Alt+V', 'And back to the preview', 'alt+v', 1.6);
      await openFile(k, 'logo', 'An SVG shows as a picture');
      await k.wait(2.4);
      k.chapter('look-at-pictures');
      await openFile(k, 'harborpng', 'PNG, JPEG, GIF, WebP, BMP and ICO open as pictures');
      await k.wait(4);
    },
  },
  {
    name: 'projects-in-tabs',
    setup(root) {
      sibling(root, 'harbor', {
        'README.md': '# harbor\n\nBerths and arrivals for a small port, as a web page.\n',
        'package.json': '{\n  "name": "harbor",\n  "version": "0.1.0",\n  "type": "module"\n}\n',
        'src/berths.ts': 'export type Berth = { name: string; length: number };\n\nexport const berths: Berth[] = [\n  { name: "North quay", length: 120 },\n  { name: "Fish dock", length: 40 },\n];\n',
      });
      sibling(root, 'lighthouse', {
        'README.md': '# lighthouse\n\nThe light\'s sequence for each lighthouse on the coast.\n',
        'lighthouse.py': 'FLASHES = {"Cabo da Roca": (4, 18), "Bugio": (3, 5)}\n\n\ndef period(name: str) -> int:\n    return FLASHES[name][1]\n',
      });
    },
    async run(k) {
      // Right Alt is AltGr, as on most keyboards outside the US. Keycode 92 is AltGr too, and xdotool
      // would press that one, which isn't the Right Alt key that readies a switch.
      execFileSync('setxkbmap', ['us', '-option', 'lv3:ralt_switch'], { env: k.env });
      execFileSync('xmodmap', ['-e', 'keycode 92 = NoSymbol'], { env: k.env });
      k.chapter('open-another-project');
      k.say('', 'One window, one project: tides');
      await k.wait(2.5);
      await openTab(k, 'harbor', 'A new project tab, on the welcome');
      await k.wait(1.5);
      k.say('', 'The tab bar: each project, with its number');
      await k.wait(3.5);
      k.chapter('switch-with-altgr');
      k.say('AltGr', "Tap it: press AltGr and let it go. Don't hold it down");
      await k.wait(3);
      await altgr(k, 'Left', '←', 'Tap AltGr, then ←: the previous project', 0);
      await altgr(k, 'Right', '→', 'Tap AltGr again, then →: the next one', 1);
      k.chapter('go-straight-to-a-tab-by-its-number');
      await openTab(k, 'lighthouse', 'A third project');
      await k.wait(1);
      k.say('', 'Three projects, numbered 1 to 3');
      k.poster();
      await k.wait(2.5);
      await altgr(k, '1', '1', 'Tap AltGr, then 1: tab 1', 0);
      await altgr(k, '3', '3', 'Then 3: tab 3', 2);
      await altgr(k, '2', '2', 'Then 2: tab 2', 1);
      k.chapter('without-altgr');
      await k.press('Ctrl+Tab', 'The next project tab, on any keyboard', 'ctrl+Tab', 2);
      await k.press('Ctrl+Shift+Tab', 'The previous one', 'ctrl+shift+Tab', 2);
      await k.press('Ctrl+Shift+1', 'Tab 1, on a US keyboard', 'ctrl+shift+1', 2);
      if (k.focus() !== '0') throw new Error(`Ctrl+Shift+1 went to pane ${k.pane}`);
      k.chapter('close-a-project');
      await altgr(k, '3', '3', 'Back to lighthouse', 2);
      await k.press('Ctrl+Q', 'Quit: with other project tabs open, it asks what to quit', 'ctrl+q', 1.6);
      await k.press('Enter', 'This tab', 'Return', 1.6);
      await k.press('y', 'Yes: its tab closes, and the others stay', 'y', 1);
      await k.until(() => k.focus() !== '2', 10);
      await k.wait(3);
    },
  },
  {
    name: 'tab-menus',
    mouse: true,
    setup(root) {
      sibling(root, 'harbor', {
        'README.md': '# harbor\n\nBerths and arrivals for a small port, as a web page.\n',
        'src/berths.ts': 'export type Berth = { name: string; length: number };\n\nexport const berths: Berth[] = [\n  { name: "North quay", length: 120 },\n  { name: "Fish dock", length: 40 },\n];\n',
      });
    },
    async run(k) {
      k.chapter('right-click-an-editor-tab');
      await openFile(k, 'tide', 'Open two files');
      await openFile(k, 'wave', 'And another');
      k.say('Right-click', "On the first file's tab: its menu, with each row's keys");
      await k.click('tide.rs', 0, '3');
      await k.wait(2.6);
      k.poster();
      k.say('"close"', 'Type to filter the menu, as in every popover');
      await k.type('close', 110);
      await k.wait(1);
      await k.press('Enter', 'Close: the tab goes', 'Return', 1.8);
      await k.press('Alt+Shift+T', 'Reopen the tab closed last: the file comes back at its cursor', 'alt+shift+t', 2.2);
      await k.press('Alt+Shift+D', 'Duplicate: a copy of the file beside it, in a new tab', 'alt+shift+d', 2.6);
      await k.press('Alt+W', 'Close the copy’s tab', 'alt+w', 1.6);
      k.chapter('right-click-a-terminal-tab');
      k.say('Right-click', 'On the Claude Code tab: the same menu');
      await k.click('1 Claude Code', 0, '3');
      await k.wait(1.8);
      k.say('"new"', 'New tab');
      await k.type('new', 110);
      await k.wait(0.6);
      await k.press('Enter', 'It asks what to run', 'Return', 1.8);
      await k.press('1', 'A plain terminal', '1', 1.6);
      k.say('Right-click', 'On its tab');
      await k.click('2 terminal', 0, '3');
      await k.wait(1.8);
      k.say('"duplicate"', 'Duplicate');
      await k.type('duplicate', 90);
      await k.wait(0.8);
      await k.press('Enter', 'A new terminal in the same folder, after the last tab', 'Return', 2);
      await k.press('Alt+W', 'Close it', 'alt+w', 1.4);
      await k.press('Alt+Shift+T', 'Back again, with its name, in the folder it was in', 'alt+shift+t', 2.4);
      k.chapter('right-click-a-project-tab');
      await openTab(k, 'harbor', 'A second project, in a new project tab');
      await k.wait(1.5);
      k.say('Right-click', 'On project tab 1: its menu acts on that tab, though harbor is in front');
      await k.click('1: tides', 0, '3');
      await k.wait(2.4);
      k.say('"rename"', 'Rename');
      await k.type('rename', 110);
      await k.wait(0.8);
      await k.press('Enter', 'Type a name for the tab', 'Return', 1);
      await k.type('tide table', 90);
      await k.wait(0.6);
      await k.press('Enter', 'Enter: the tab takes it', 'Return', 2.4);
      k.chapter('drag-tabs-into-place');
      k.say('Drag', 'Drag a project tab onto another: it takes that place');
      await k.drag('2: harbor', '1: tide table');
      await k.wait(3);
    },
  },
  {
    name: 'carry-on',
    welcome: true,
    config: { theme: 'Northern Lights', accent: 'Magenta' },
    setup: (root) => sixteen(dirname(root)),
    ready: 'linkedin-spider',
    replies: [CARRY_ON, BUSY],
    async before(k) {
      k.focus();
      await k.until('for shortcuts', 60);
      for (const [title, task] of TASKS.slice(1)) {
        await prompt(k, title, task, title === 'kalipso' ? 1 : 0);
      }
      await k.wait(3);
    },
    async run(k) {
      k.chapter('put-two-agents-to-work');
      k.say('', 'Sixteen projects in one window, agents at work in three of them');
      await k.wait(3);
      k.say(`"${TASKS[0][1]}"`, 'One more task for Claude');
      await k.type(TASKS[0][1], 40);
      await k.wait(0.5);
      await k.press('Enter', 'Send it: ● on its tab, and on the project', 'Return', 3);
      await k.press('Ctrl+Shift+2', 'quantika: its agent at work too', 'ctrl+shift+2', 3);
      await k.press('Ctrl+Shift+8', 'And nexow-studio', 'ctrl+shift+8', 3);
      await k.press('Ctrl+Shift+3', 'Back to kalipso: two agents at work here', 'ctrl+shift+3', 3);
      k.chapter('pull-the-plug');
      k.say('kill -9', 'The window dies, as in a crash, a reboot or a dead battery');
      await k.wait(1.5);
      k.crash();
      await k.wait(3.5);
      k.chapter('open-it-again');
      k.say('', 'Open Kalipso again, as from its icon');
      await k.reopen();
      // The tab in front changes as the window reopens them all.
      await k.until(() => (k.focus(), k.screen().some((line) => line.includes('continue?'))), 40);
      k.say('', 'Every project is back, and one question for all their agents');
      k.poster();
      await k.wait(4.5);
      await k.press('y', 'Yes: each agent gets "continue" once it has started', 'y', 1);
      await k.until('Picking up where I stopped', 60);
      k.say('', 'Back at work where it stopped, in its own conversation');
      await k.wait(3.5);
      await k.press('Ctrl+Shift+2', 'quantika carries on too', 'ctrl+shift+2', 3.5);
      await k.press('Ctrl+Shift+8', 'And nexow-studio: one answer, every project', 'ctrl+shift+8', 3.5);
      await k.press('Ctrl+Shift+3', 'kalipso', 'ctrl+shift+3', 2.5);
    },
  },
  {
    // The tutorials page's overview: a minute of the rest.
    name: 'tour',
    welcome: true,
    ready: 'Open a folder',
    setup: (root) => hoursBranch(root, false),
    replies: [FIX_LOOP, COMMITS],
    async run(k) {
      k.say('kalipso', 'The multi-agent IDE that lives in your terminal');
      await k.wait(2);
      await k.press('Enter', 'Open a project', 'Return', 1);
      await k.until('for shortcuts');
      k.say('', 'Files, an editor, and Claude Code beside them');
      await k.wait(2.5);
      await k.press('Alt+3', 'History: every branch as a graph', 'alt+3', 2.4);
      await openFile(k, 'wave');
      await askAboutTheLoop(k);
      await acceptTheFix(k);
      await k.wait(2);
      k.say('Changes', 'Click it: every change on the branch');
      await k.click('Changes');
      await k.wait(1.6);
      await k.press('c', 'Claude writes Conventional Commits', 'c', 0.5);
      await k.until(/these 3 commits/, 40);
      await k.wait(3.5);
      await k.press('y', 'Make them', 'y', 2);
      k.say('Click', 'The Terminal pane');
      await k.click('Claude Code');
      await k.wait(0.8);
      await k.press('Alt+T', 'Twelve coding agents, side by side', 'alt+t', 3);
      k.key('Escape');
      await k.wait(0.5);
      k.say('Theme ▴', `${THEMES} themes`);
      await k.click('Theme ▴');
      await k.wait(1);
      for (let i = 0; i < 4; i++) k.key('Down'), await k.wait(0.9);
      k.key('Escape');
      k.say('', 'kalipso.sh/tutorials');
      await k.wait(2);
    },
  },
];
