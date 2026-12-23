// Sums up one `pnpm profile` run from what tracy-csvexport wrote: frames, frame times, startup,
// where the time goes (zones by total and by self time, per frame), and allocations.
// Usage: node scripts/profile-report.mjs <folder> <run> <seconds>
import { existsSync, readFileSync } from 'node:fs';

const [folder, run] = process.argv.slice(2);
const read = (suffix) => {
  const path = `${folder}/${run}.${suffix}`;
  return existsSync(path) ? readFileSync(path, 'utf8').split('\n').slice(1).filter(Boolean) : [];
};

// Names can hold commas (generics), so fields are counted from the right.
const zones = (lines) =>
  lines.map((line) => {
    const fields = line.split(',');
    const tail = fields.splice(-9);
    return {
      name: fields.join(','),
      file: tail[0],
      line: tail[1],
      total: +tail[2],
      count: +tail[4],
      mean: +tail[5],
      max: +tail[7],
    };
  });
const events = read('events.csv').map((line) => {
  const fields = line.split(',');
  const tail = fields.splice(-6);
  return { name: fields.join(','), at: +tail[2], time: +tail[3] };
});

const percentile = (values, p) => {
  if (!values.length) return 0;
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.floor((p / 100) * sorted.length))];
};
const ms = (ns) => (ns / 1e6).toFixed(ns < 1e5 ? 4 : 2);

const draws = events.filter((event) => event.name.endsWith('Window::draw'));
const presents = events
  .filter((event) => event.name.endsWith('Window::present'))
  .sort((a, b) => a.at - b.at);
// A hidden or covered window draws its frames but presents few or none, so then its frames are its
// draws.
const shown =
  presents.length >= draws.length * 0.9 ? presents : [...draws].sort((a, b) => a.at - b.at);
const frames = shown.length;
const span = shown.length > 1 ? (shown.at(-1).at - shown[0].at) / 1e9 : 0;
const intervals = shown.slice(1).map((frame, index) => frame.at - shown[index].at);
const drawTimes = draws.map((draw) => draw.time);
const drawTotal = drawTimes.reduce((sum, time) => sum + time, 0);

const out = [];
out.push(`# ${run}\n`);
out.push('| What | Value |', '| --- | --- |');
out.push(
  `| Frames (${shown === presents ? 'presented' : 'drawn; few presented, hidden or covered'}) | ${frames} in ${span.toFixed(1)} s (${(frames / (span || 1)).toFixed(1)}/s) |`,
);
out.push(`| First frame after start | ${shown.length ? ms(shown[0].at) : '-'} ms |`);
out.push(
  `| Window::draw p50 / p95 / p99 / max | ${ms(percentile(drawTimes, 50))} / ${ms(percentile(drawTimes, 95))} / ${ms(percentile(drawTimes, 99))} / ${ms(Math.max(0, ...drawTimes))} ms |`,
);
out.push(
  `| Frame interval p50 / p95 / p99 | ${ms(percentile(intervals, 50))} / ${ms(percentile(intervals, 95))} / ${ms(percentile(intervals, 99))} ms |`,
);

const stats = read('messages.csv')
  .map((line) =>
    Object.fromEntries([...line.matchAll(/(\w+)=(\d+)/g)].map(([, key, value]) => [key, +value])),
  )
  .filter((entry) => 'allocations' in entry);
if (stats.length > 1) {
  const [first, last] = [stats[0], stats.at(-1)];
  const seconds = stats.length - 1;
  const main = last.main_allocations - first.main_allocations;
  out.push(
    `| Allocations/s (all threads, main) | ${Math.round((last.allocations - first.allocations) / seconds)} / ${Math.round(main / seconds)} |`,
  );
  out.push(
    `| Main-thread allocations per frame | ${frames ? Math.round(main / seconds / (frames / (span || 1))) : '-'} |`,
  );
  out.push(
    `| Heap (tracked) start / end | ${(first.heap_bytes / 1048576).toFixed(1)} / ${(last.heap_bytes / 1048576).toFixed(1)} MB |`,
  );
  out.push(
    `| Terminal output | ${((last.terminal_bytes - first.terminal_bytes) / seconds / 1024).toFixed(0)} KB/s |`,
  );
}

const table = (title, rows, totalKey) => {
  out.push(`\n## ${title}\n`);
  out.push(
    '| Zone | Where | Calls | Calls/frame | Total ms | ms/frame | % of draw | Mean ms | Max ms |',
  );
  out.push('| --- | --- | --- | --- | --- | --- | --- | --- | --- |');
  for (const zone of rows) {
    const share = drawTotal ? ((zone[totalKey] / drawTotal) * 100).toFixed(1) : '-';
    out.push(
      `| ${zone.name.replace(/\|/g, '\\|')} | ${zone.file.replace(/^.*?(crates|vendor)\//, '$1/')}:${zone.line} | ${zone.count} | ${frames ? (zone.count / frames).toFixed(2) : '-'} | ${ms(zone[totalKey])} | ${frames ? ms(zone[totalKey] / frames) : '-'} | ${share} | ${ms(zone.mean)} | ${ms(zone.max)} |`,
    );
  }
};
table(
  'Zones by total time (inclusive)',
  zones(read('zones.csv'))
    .sort((a, b) => b.total - a.total)
    .slice(0, 45),
  'total',
);
table(
  'Zones by self time',
  zones(read('self.csv'))
    .sort((a, b) => b.total - a.total)
    .slice(0, 30),
  'total',
);
console.log(out.join('\n'));
