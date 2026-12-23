// Busy terminals for `pnpm profile`: odd panes redraw the whole screen like an agent streaming
// with a spinner (30 frames a second, inside synchronized updates); even panes stream log lines, a
// burst of 40 every 100 ms, as a build or a dev server does. With `agent`, every pane draws a screen
// once and then only its spinner line ten times a second, as an agent at work does. Runs for
// <seconds>, then stops.
// Usage: node scripts/profile-load.mjs <seconds> [agent]
const seconds = Number(process.argv[2] ?? 30);
const pane = Number(process.env.AKYBA_PANE_ID ?? 0);
const spinner = ['·', '✢', '✳', '✶', '✻', '✽'];
const words = [
  'permission',
  'worktree',
  'pipeline',
  'review',
  'ticket',
  'branch',
  'compiling',
  'finished',
];
let frame = 0;

const redraw = () => {
  const { columns = 80, rows = 24 } = process.stdout;
  let out = '\u001b[?2026h\u001b[H';
  for (let y = 0; y < rows - 1; y++) {
    let line = `\u001b[3${(y + frame) % 7}m${spinner[frame % spinner.length]} `;
    while (line.length < columns) line += `${words[(y * 7 + frame + line.length) % words.length]} `;
    out += `${line.slice(0, columns)}\u001b[0m\u001b[K\r\n`;
  }
  out += `frame ${frame}\u001b[K\u001b[?2026l`;
  process.stdout.write(out);
  frame++;
};

const stream = () => {
  let out = '';
  for (let i = 0; i < 40; i++) {
    const word = words[(frame + i) % words.length];
    out += `\u001b[2m${new Date().toISOString().slice(11, 23)}\u001b[0m \u001b[32m${word}\u001b[0m line ${frame * 40 + i} of the build log\r\n`;
  }
  process.stdout.write(out);
  frame++;
};

const agent = () => {
  const { columns = 80, rows = 24 } = process.stdout;
  if (frame === 0) {
    let out = '\u001b[2J\u001b[H';
    for (let y = 0; y < rows - 3; y++) {
      let line = `\u001b[3${y % 7}m`;
      while (line.length < columns - 8) line += `${words[(y * 3 + line.length) % words.length]} `;
      out += `${line.slice(0, columns - 8)}\u001b[0m\r\n`;
    }
    process.stdout.write(out);
  }
  const elapsed = (frame / 10).toFixed(1);
  process.stdout.write(
    `\u001b[${rows - 1};1H\u001b[1;33m${spinner[frame % spinner.length]} Working… (${elapsed}s · esc to interrupt)\u001b[0m\u001b[K`,
  );
  frame++;
};

const timer =
  process.argv[3] === 'agent'
    ? setInterval(agent, 100)
    : pane % 2 === 1
      ? setInterval(redraw, 1000 / 30)
      : setInterval(stream, 100);
setTimeout(() => clearInterval(timer), seconds * 1000);
