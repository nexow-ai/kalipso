// Records the tutorial videos in videos/ from the real Kalipso window, on a hidden X server.
//
//   node record.ts                  every video
//   node record.ts first-session    only those named
//
// Needs Xvfb, xdotool, ffmpeg (with libass), git, Claude Code, the Kalipso app (~/.local/lib/kalipso,
// or KALIPSO_LIB) and kalipso-cli (KALIPSO_CLI, or the one on PATH). Each video gets a fresh HOME
// with the demo project from scenes.ts. Claude Code talks to a stub on localhost that answers with
// the scene's scripted replies, so no account, key or network is involved.

import { type ChildProcess, execFileSync, spawn } from 'node:child_process';
import { mkdirSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { homedir, tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { type Reply, type Scene, SCENES, project } from './scenes.ts';

const HERE = dirname(fileURLToPath(import.meta.url));
const OUT = join(HERE, 'videos');
const LIB = process.env.KALIPSO_LIB ?? join(homedir(), '.local/lib/kalipso');
const which = (cmd: string) => execFileSync('sh', ['-c', `command -v ${cmd}`], { encoding: 'utf8' }).trim();
const CLI = process.env.KALIPSO_CLI ?? which('kalipso-cli');
const CLAUDE = which('claude');
/** The video: the window on top, and a band for the captions under it. */
const [W, H, BAND] = [1600, 832, 68];
/** Cyberpunk Base, Kalipso's first theme, and its Magenta accent. */
const [BG, FG, ACCENT, MUTED] = ['090B10', 'AEE2FF', 'FA4DB1', '5D6A85'];
const KEY = 'sk-ant-api03-videos-stub-0000000000000000000000000000';
const sleep = (s: number) => new Promise((r) => setTimeout(r, s * 1000));
const run = (cmd: string, args: string[], env?: NodeJS.ProcessEnv) => execFileSync(cmd, args, { encoding: 'utf8', env });

// ---- The stub Claude API ----

type Body = { model?: string; stream?: boolean; tools?: { name: string }[]; messages?: { role: string; content: unknown }[] };
const texts = (content: unknown): string[] =>
  typeof content === 'string' ? [content] : Array.isArray(content) ? content.filter((b) => b?.type === 'text').map((b) => b.text) : [];

/** Answers /v1/messages from the scene's replies: the reply whose `ask` matches the last thing the user said. */
function stub(replies: Reply[], root: string) {
  const server = createServer((req, res) => {
    let raw = '';
    req.on('data', (c) => (raw += c));
    req.on('end', async () => {
      if (!req.url?.startsWith('/v1/messages') || req.url.includes('count_tokens')) return res.writeHead(404).end('{}');
      const body: Body = JSON.parse(raw || '{}');
      const msgs = (body.messages ?? []).filter((m) => m.role === 'user');
      // What the user said last, and how many tool results came back since.
      const at = msgs.findLastIndex((m) => texts(m.content).some((t) => !t.startsWith('<')));
      const said = at < 0 ? '' : texts(msgs[at].content).join('\n');
      const turn = msgs.slice(at + 1).length;
      const tools = new Set((body.tools ?? []).map((t) => t.name));
      const session = tools.has('Read');
      const reply = replies.find((r) => r.ask.test(said) && (r.tools ?? session) === session);
      let blocks = reply?.turns[turn] ?? [{ text: tools.size ? 'Done.' : 'Tides' }];
      // --json-schema asks for its answer through a StructuredOutput tool, and ends when it has it.
      if (tools.has('StructuredOutput') && reply?.json && !turn) blocks = [{ tool: 'StructuredOutput', input: reply.json }];
      const ends = blocks.some((b) => 'tool' in b) ? 'tool_use' : 'end_turn';
      // A client that dies mid-answer, as when its window is killed, ends it.
      res.on('error', () => {});
      const gone = new Promise((r) => res.on('close', r));
      res.writeHead(200, { 'content-type': 'text/event-stream' });
      const ev = (type: string, data: object) => res.write(`event: ${type}\ndata: ${JSON.stringify({ type, ...data })}\n\n`);
      const usage = { input_tokens: 2000, output_tokens: 1, cache_read_input_tokens: 0, cache_creation_input_tokens: 0 };
      ev('message_start', { message: { id: `msg_${Date.now()}`, type: 'message', role: 'assistant', model: body.model, content: [], stop_reason: null, stop_sequence: null, usage } });
      // Unref'd, so a long think left behind by a killed client doesn't keep node running.
      await Promise.race([new Promise((r) => setTimeout(r, (reply?.think ?? 0.6) * 1000).unref()), gone]);
      if (res.destroyed) return;
      for (const [index, b] of blocks.entries()) {
        if ('text' in b) {
          ev('content_block_start', { index, content_block: { type: 'text', text: '' } });
          // A few characters at a time, as a model writes.
          for (const piece of b.text.match(/[\s\S]{1,6}/g) ?? []) {
            ev('content_block_delta', { index, delta: { type: 'text_delta', text: piece } });
            await sleep(0.018);
          }
        } else {
          ev('content_block_start', { index, content_block: { type: 'tool_use', id: `toolu_${Date.now()}_${index}`, name: b.tool, input: {} } });
          ev('content_block_delta', { index, delta: { type: 'input_json_delta', partial_json: JSON.stringify(b.input).replaceAll('"@/', `"${root}/`) } });
        }
        ev('content_block_stop', { index });
      }
      ev('message_delta', { delta: { stop_reason: ends, stop_sequence: null }, usage: { output_tokens: 200 } });
      ev('message_stop', {});
      res.end();
    });
  });
  return new Promise<{ url: string; close: () => void }>((ok) =>
    server.listen(0, '127.0.0.1', () => ok({ url: `http://127.0.0.1:${(server.address() as AddressInfo).port}`, close: () => server.close() })),
  );
}

// ---- A fresh HOME ----

function sandbox(scene: Scene, dir: string, api: string) {
  rmSync(dir, { recursive: true, force: true });
  const home = join(dir, 'home');
  const root = join(home, 'tides');
  const put = (path: string, text: string) => (mkdirSync(dirname(path), { recursive: true }), writeFileSync(path, text));
  // The system's profile resets PATH, which would lose cargo.
  put(join(home, '.zshrc'), `export PATH="${join(homedir(), '.cargo/bin')}:$PATH"\nPS1='%F{6}%~%f %F{5}❯%f '\nunsetopt beep\n`);
  put(join(home, '.gitconfig'), '[user]\n\tname = Marina Costa\n\temail = marina@tides.dev\n[init]\n\tdefaultBranch = main\n[advice]\n\tdetachedHead = false\n');
  put(join(home, '.config/kalipso/config.json'), JSON.stringify({ theme: 'Cyberpunk Base', accent: 'Magenta', auto_update: false, market_quotes: false, ...scene.config }));
  put(join(home, '.claude/settings.json'), JSON.stringify({ autoUpdates: false, theme: 'dark', permissions: { defaultMode: 'default' } }));
  put(
    join(home, '.claude.json'),
    JSON.stringify({
      hasCompletedOnboarding: true,
      lastOnboardingVersion: '9.9.9',
      theme: 'dark',
      autoUpdates: false,
      hasSeenAutoDefaultNotice: true,
      hasSeenAutoDefaultNudge: true,
      lspRecommendationDisabled: true,
      customApiKeyResponses: { approved: [KEY.slice(-20)], rejected: [] },
      projects: { [root]: { hasTrustDialogAccepted: true, hasCompletedProjectOnboarding: true, allowedTools: [] } },
    }),
  );
  project(root, home);
  scene.setup?.(root);
  const env = {
    // Only these two, so the other agents show as not installed.
    PATH: [join(dir, 'bin'), join(homedir(), '.cargo/bin'), '/usr/local/bin:/usr/bin:/bin'].join(':'),
    HOME: home,
    USER: 'marina',
    LANG: 'en_US.UTF-8',
    SHELL: '/bin/zsh',
    XDG_RUNTIME_DIR: join(dir, 'run'),
    // rust-analyzer's toolchain stays where rustup put it.
    RUSTUP_HOME: process.env.RUSTUP_HOME ?? join(homedir(), '.rustup'),
    CARGO_HOME: process.env.CARGO_HOME ?? join(homedir(), '.cargo'),
    ANTHROPIC_API_KEY: KEY,
    ANTHROPIC_BASE_URL: api,
    CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: '1',
    DISABLE_AUTOUPDATER: '1',
    // As the Kalipso app sets it: kalipso-cli then knows it's in the window, and draws its project tabs.
    KALIPSO_APP: join(LIB, 'kalipso'),
  };
  mkdirSync(env.XDG_RUNTIME_DIR, { mode: 0o700 });
  mkdirSync(join(dir, 'bin'));
  symlinkSync(CLAUDE, join(dir, 'bin/claude'));
  symlinkSync(CLI, join(dir, 'bin/kalipso-cli'));
  return { root, env };
}

// ---- Driving the window ----

type Caption = { t: number; keys: string; text: string };

export class Kalipso {
  t0 = 0;
  captions: Caption[] = [];
  chapters: Record<string, number> = {};
  posterAt = 0;
  cell = { w: 0, h: 0, x: 0, y: 0 };
  env: NodeJS.ProcessEnv;
  sock: string;
  constructor(env: NodeJS.ProcessEnv, sock: string) {
    this.env = env;
    this.sock = sock;
  }
  now() {
    return (Date.now() - this.t0) / 1000;
  }
  xdo(...args: string[]) {
    run('xdotool', args, this.env);
  }
  cli(...args: string[]) {
    return run(join(LIB, 'wezterm/usr/bin/wezterm'), ['cli', '--no-auto-start', ...args], { ...this.env, WEZTERM_UNIX_SOCKET: this.sock });
  }
  /** The pane screen() reads: the first project's, until focus() follows another project tab. */
  pane = '0';
  /** The pane the window shows now, which screen() then reads. */
  focus() {
    this.pane = String(JSON.parse(this.cli('list-clients', '--format', 'json'))[0].focused_pane_id);
    return this.pane;
  }
  /** The window's text, one line per row. */
  screen() {
    return this.cli('get-text', '--pane-id', this.pane).split('\n');
  }
  /** The cursor's row and column on the screen. */
  cursor(): { row: number; col: number } {
    const [pane] = JSON.parse(this.cli('list', '--format', 'json'));
    return { row: pane.cursor_y, col: pane.cursor_x };
  }
  /** Waits until the screen shows `what`, or `what()` is true. */
  async until(what: string | RegExp | (() => boolean), timeout = 30) {
    const found = typeof what === 'function' ? what : () => this.screen().some((l) => (typeof what === 'string' ? l.includes(what) : what.test(l)));
    for (const end = Date.now() + timeout * 1000; Date.now() < end; await sleep(0.2)) if (found()) return;
    throw new Error(`never showed ${what}:\n${this.screen().join('\n')}`);
  }
  wait = sleep;
  /** Kills the window, as a crash would, and opens it again as its icon does: record() sets them. */
  crash = () => {};
  reopen = async () => {};
  /** Starts a section of the tutorial: its heading's id in the Markdown. */
  chapter(id: string) {
    this.chapters[id] = Math.max(0, this.now());
  }
  /** Shows a caption until the next one: keys in the accent, then what they do. */
  say(keys: string, text = '') {
    this.captions.push({ t: this.now(), keys, text });
  }
  poster() {
    this.posterAt = this.now();
  }
  /** xdotool key names, such as alt+Right or ctrl+p. */
  key(...keys: string[]) {
    this.xdo('key', '--delay', '120', ...keys);
  }
  /** Types `text` as a person would. A newline presses Enter. */
  async type(text: string, delay = 55) {
    for (const [i, line] of text.split('\n').entries()) {
      if (i) this.key('Return');
      if (line) this.xdo('type', '--delay', String(delay), line);
    }
  }
  /** Says what a key does, presses it, then lets it show. */
  async press(label: string, text: string, keys: string | string[], pause = 1.6) {
    this.say(label, text);
    await sleep(0.5);
    this.key(...[keys].flat());
    await sleep(pause);
  }
  /** Presses `key` every few seconds until `done()`, for a language server that's still starting. */
  async retry(key: string, done: () => boolean, timeout = 90) {
    for (const end = Date.now() + timeout * 1000; Date.now() < end; ) {
      this.key(key);
      await sleep(0.8);
      if (done()) return;
      await sleep(2.5);
    }
    throw new Error(`${key} never got there:\n${this.screen().join('\n')}`);
  }
  /** The pixel in the middle of the `nth` place the screen shows `what`. */
  at(what: string, nth = 0) {
    const hits = this.screen().flatMap((line, row) => [...line.matchAll(new RegExp(what.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'g'))].map((m) => ({ row, col: [...line.slice(0, m.index)].length })));
    const hit = hits.at(nth);
    if (!hit) throw new Error(`no ${what} on screen:\n${this.screen().join("\n")}`);
    const { w, h, x, y } = this.cell;
    return [Math.round(x + (hit.col + [...what].length / 2) * w), Math.round(y + (hit.row + 0.5) * h)].map(String);
  }
  /** Moves the pointer to the `nth` place the screen shows `what`, and clicks there. */
  async click(what: string, nth = 0, button = '1') {
    this.xdo('mousemove', ...this.at(what, nth));
    await sleep(0.35);
    this.xdo('click', button);
  }
  /** Drags the `nth` `from` on the screen onto the first `to`, slowly enough to see. */
  async drag(from: string, to: string, nth = 0) {
    const [a, b] = [this.at(from, nth), this.at(to)];
    this.xdo('mousemove', ...a);
    await sleep(0.35);
    this.xdo('mousedown', '1');
    for (let i = 1; i <= 8; i++) {
      this.xdo('mousemove', String(Math.round(+a[0] + ((+b[0] - +a[0]) * i) / 8)), String(Math.round(+a[1] + ((+b[1] - +a[1]) * i) / 8)));
      await sleep(0.06);
    }
    await sleep(0.3);
    this.xdo('mouseup', '1');
  }
}

async function record(scene: Scene) {
  const dir = join(tmpdir(), `kv-${scene.name}`);
  const api = await stub(scene.replies ?? [], join(dir, 'home/tides'));
  const { root, env } = sandbox(scene, dir, api.url);
  const display = `:${90 + SCENES.indexOf(scene)}`;
  Object.assign(env, { DISPLAY: display });
  const procs: ChildProcess[] = [];
  const bg = (cmd: string, args: string[], log: string) => {
    const p = spawn(cmd, args, { env, cwd: root, stdio: ['pipe', 'ignore', 'pipe'] });
    p.stderr?.on('data', (d) => writeFileSync(join(dir, log), d, { flag: 'a' }));
    procs.push(p);
    return p;
  };
  try {
    bg('Xvfb', [display, '-screen', '0', `${W}x${H}x24`, '-nolisten', 'tcp', '-br'], 'xvfb.log');
    await sleep(1);
    // From home the window reopens the tabs its record has, as from its icon, or else the welcome.
    const home = scene.welcome;
    const launch = () => {
      const gui = bg(
        join(LIB, 'wezterm/usr/bin/wezterm-gui'),
        ['--config-file', join(LIB, 'config/kalipso.lua'), '--config', 'font_size=15.0', '--config', 'window_padding={left=16,right=16,top=14,bottom=10}',
          'start', '--class', 'kalipso', '--cwd', home ? env.HOME! : root, '--', CLI, ...(home ? [] : [root])],
        'wezterm.log',
      );
      const win = run('xdotool', ['search', '--sync', '--class', 'kalipso'], env).trim().split('\n')[0];
      run('xdotool', ['windowmove', win, '0', '0', 'windowsize', win, String(W), String(H), 'windowfocus', win, 'mousemove', String(W - 2), String(H - 2)], env);
      return gui;
    };
    let gui = launch();
    const k = new Kalipso(env, join(env.XDG_RUNTIME_DIR!, `wezterm/gui-sock-${gui.pid}`));
    const ready = async () => {
      for (let i = 0; ; i++) {
        try {
          await k.until(scene.ready ?? 'for shortcuts', 20);
          break;
        } catch (e) {
          if (i > 1) throw e;
        }
      }
    };
    await ready();
    k.crash = () => gui.kill('SIGKILL');
    k.reopen = async () => {
      gui = launch();
      k.sock = join(env.XDG_RUNTIME_DIR!, `wezterm/gui-sock-${gui.pid}`);
      await k.until(() => {
        try {
          return !!k.focus();
        } catch {
          return false;
        }
      });
    };
    const pane = JSON.parse(k.cli('list', '--format', 'json'))[0].size;
    const [w, h] = [pane.pixel_width / pane.cols, pane.pixel_height / pane.rows];
    k.cell = { w, h, x: (W - pane.pixel_width) / 2, y: 14 };
    await sleep(2);
    await scene.before?.(k);
    // HOLD=1 leaves the window up to drive by hand, with the DISPLAY and socket it prints.
    if (process.env.HOLD) {
      writeFileSync(join(dir, 'display'), display);
      writeFileSync(join(dir, 'sock'), k.sock);
      console.log(`holding ${scene.name}: DISPLAY=${display} WEZTERM_UNIX_SOCKET=${k.sock}`);
      await new Promise((r) => process.on('SIGTERM', r));
      return;
    }
    const raw = join(dir, 'raw.mkv');
    const ff = spawn('ffmpeg', ['-loglevel', 'error', '-y', '-progress', 'pipe:1', '-stats_period', '0.1', '-f', 'x11grab', '-draw_mouse', scene.mouse ? '1' : '0', '-framerate', '30', '-video_size', `${W}x${H}`, '-i', `${display}+0,0`, '-c:v', 'libx264rgb', '-preset', 'ultrafast', '-crf', '0', raw], { env, stdio: ['pipe', 'pipe', 'inherit'] });
    procs.push(ff);
    // The video's clock: where ffmpeg says it is, now. It starts capturing a second or two after it starts.
    k.t0 = await new Promise<number>((ok) => {
      ff.stdout!.on('data', (d: Buffer) => {
        const us = +(String(d).match(/out_time_us=(\d+)/)?.[1] ?? 0);
        if (us > 0 && !k.t0) ok(Date.now() - us / 1000);
      });
    });
    await scene.run(k);
    await sleep(1.5);
    const length = k.now();
    ff.stdin!.write('q');
    await new Promise((r) => ff.on('exit', r));
    encode(scene, k, raw, length);
  } finally {
    for (const p of procs.reverse()) p.kill();
    api.close();
  }
}

// ---- The video ----

/** Heading ids of a tutorial's Markdown, as build.ts makes them, with their text. */
function headings(name: string) {
  const dir = join(HERE, '../docs/tutorials');
  const file = readdirSync(dir).find((f) => f.replace(/^\d+-/, '') === `${name}.md`);
  if (!file) return new Map<string, string>();
  const slug = (s: string) => s.toLowerCase().trim().replace(/[^\w\- ]/g, '').replace(/ /g, '-');
  const plain = (s: string) => s.replace(/[`*_]|\[([^\]]*)\]\([^)]*\)/g, '$1');
  return new Map([...readFileSync(join(dir, file), 'utf8').matchAll(/^##+ (.+)$/gm)].map(([, h]) => [slug(plain(h)), plain(h)]));
}

/** Where captions start, after the chapter's name, and how wide they may get before kalipso.sh. */
const [CAPTION_X, CAPTION] = [500, 920];
const cut = (s: string, n: number) => ([...s].length > n ? `${[...s].slice(0, n - 1).join('')}…` : s);
const clock = (s: number) => `${Math.floor(s / 3600)}:${String(Math.floor(s / 60) % 60).padStart(2, '0')}:${(s % 60).toFixed(2).padStart(5, '0')}`;
/** ASS colors are &HBBGGRR. */
const ass = (hex: string) => `&H${hex.slice(4, 6)}${hex.slice(2, 4)}${hex.slice(0, 2)}&`;
const escAss = (s: string) => s.replace(/[{}\\]/g, '');

function encode(scene: Scene, k: Kalipso, raw: string, length: number) {
  const heads = headings(scene.name);
  for (const id of Object.keys(k.chapters)) if (!heads.has(id)) throw new Error(`${scene.name}: no heading #${id} in its tutorial`);
  const marks = Object.entries(k.chapters).sort((a, b) => a[1] - b[1]);
  const y = H + BAND / 2;
  const lines = k.captions.map((c, i) => {
    const end = Math.min(k.captions[i + 1]?.t ?? length, length);
    const keys = c.keys
      .split(', ')
      .map((part) => (/^".*"$/.test(part) ? `{\\c${ass(FG)}}${escAss(part)}{\\c${ass(ACCENT)}}` : escAss(part).replace(/(?<=.)\+(?=.)/g, ' + ')))
      .join(`{\\b0\\c${ass(MUTED)}}  then  {\\b1\\c${ass(ACCENT)}}`);
    const text = c.text ? `{\\b0\\c${ass(FG)}}   ${escAss(c.text)}` : '';
    // Fira Code's characters are 0.6 em wide: a long caption gets smaller, to fit between the chapter and kalipso.sh.
    const chars = [...c.keys.replaceAll(', ', '  then  ').replace(/(?<=.)\+(?=.)/g, ' + ')].length + [...c.text].length + 3;
    const size = Math.min(29, Math.floor(CAPTION / (0.6 * chars)));
    return `Dialogue: 0,${clock(c.t)},${clock(end)},Cap,,0,0,0,,{\\an4\\pos(${CAPTION_X},${y})\\fs${size}\\fad(120,0)\\b1\\c${ass(ACCENT)}}${keys}${text}`;
  });
  const chapters = marks.map(([id, t], i) => {
    const end = marks[i + 1]?.[1] ?? length;
    return `Dialogue: 0,${clock(t)},${clock(end)},Side,,0,0,0,,{\\an4\\pos(26,${y})}{\\c${ass(ACCENT)}}${String(i + 1).padStart(2, '0')} {\\c${ass(MUTED)}}${escAss(cut(heads.get(id)!, 34))}`;
  });
  const sub = join(dirname(raw), 'captions.ass');
  writeFileSync(
    sub,
    `[Script Info]\nScriptType: v4.00+\nPlayResX: ${W}\nPlayResY: ${H + BAND}\nWrapStyle: 2\n\n[V4+ Styles]\n` +
      'Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n' +
      `Style: Cap,Fira Code,29,${ass(FG)},${ass(FG)},${ass(BG)},${ass(BG)},0,0,0,0,100,100,0,0,1,0,0,5,0,0,0,1\n` +
      `Style: Side,Fira Code,19,${ass(MUTED)},${ass(MUTED)},${ass(BG)},${ass(BG)},0,0,0,0,100,100,0,0,1,0,0,4,0,0,0,1\n` +
      `\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n` +
      `Dialogue: 0,${clock(0)},${clock(length)},Side,,0,0,0,,{\\an6\\pos(${W - 26},${y})}kalipso.sh\n` +
      [...chapters, ...lines].join('\n') +
      '\n',
  );
  mkdirSync(OUT, { recursive: true });
  const mp4 = join(OUT, `${scene.name}.mp4`);
  run('ffmpeg', ['-loglevel', 'error', '-y', '-i', raw, '-t', length.toFixed(2), '-vf', `pad=${W}:${H + BAND}:0:0:color=0x${BG},ass=${sub}`,
    '-c:v', 'libx264', '-preset', 'veryslow', '-crf', '27', '-tune', 'animation', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', '-an', mp4]);
  run('ffmpeg', ['-loglevel', 'error', '-y', '-ss', String(k.posterAt || length / 2), '-i', mp4, '-frames:v', '1', '-c:v', 'libwebp', '-quality', '82', join(OUT, `${scene.name}.webp`)]);
  const chaps = Object.fromEntries(marks.map(([id, t]) => [id, +t.toFixed(1)]));
  writeFileSync(join(OUT, `${scene.name}.json`), `${JSON.stringify({ duration: +length.toFixed(1), chapters: chaps }, null, 2)}\n`);
  console.log(`${scene.name}: ${length.toFixed(0)}s, ${marks.length} chapters`);
}

const wanted = process.argv.slice(2);
for (const name of wanted) if (!SCENES.some((s) => s.name === name)) throw new Error(`no scene ${name}: ${SCENES.map((s) => s.name).join(', ')}`);
for (const scene of SCENES) if (!wanted.length || wanted.includes(scene.name)) await record(scene);
