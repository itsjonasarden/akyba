// What a launch argument can switch in the iPhone app is for screenshots and tests, so a release must
// have none of it. Every switch is read in one place, Scripted.swift, through a function that's empty
// outside debug builds. This fails when one is read anywhere else.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const ios = fileURLToPath(new URL('../ios/', import.meta.url));
const home = join('Akyba', 'Connection', 'Scripted.swift');
// Settings the app itself keeps, and the relay a test can name in any build.
const allowed = new Set(['akybaFolded', 'akybaRelayURL']);

/** Every way `source` lets a launch argument in that a release would keep, as "line: what". */
function leaks(source, isHome = false) {
  const found = [];
  const debug = [];
  source.split('\n').forEach((line, index) => {
    const code = line.replace(/^\s*\/\/.*$/, '');
    const say = (what) => found.push(`${index + 1}: ${what}`);
    if (/^\s*#if\b/.test(code)) debug.push(/^\s*#if DEBUG\s*$/.test(code));
    else if (/^\s*#(else|elseif)\b/.test(code)) debug[debug.length - 1] = false;
    else if (/^\s*#endif\b/.test(code)) debug.pop();
    if (/\b(ProcessInfo|CommandLine)\b/.test(code) && !debug.includes(true))
      say('reads how the app was launched');
    if (isHome) {
      if (/\bUserDefaults\b/.test(code) && !debug.includes(true))
        say('reads a switch outside #if DEBUG');
      return;
    }
    for (const [, name] of code.matchAll(/"-?(akyba[A-Z]\w*)"/g)) {
      if (!allowed.has(name)) say(`${name} is read outside Scripted.swift`);
    }
  });
  return found;
}

test('a switch read outside Scripted.swift is found', () => {
  assert.deepEqual(leaks('if UserDefaults.standard.bool(forKey: "akybaFakeChat") {'), [
    '1: akybaFakeChat is read outside Scripted.swift',
  ]);
  assert.deepEqual(leaks('#if DEBUG\nlet on = flag("akybaNew")\n#endif'), [
    '2: akybaNew is read outside Scripted.swift',
  ]);
  assert.deepEqual(leaks('let words = ProcessInfo.processInfo.arguments'), [
    '1: reads how the app was launched',
  ]);
});

test('Scripted.swift itself reads only in debug builds', () => {
  const read = 'UserDefaults.standard.string(forKey: name)';
  assert.deepEqual(leaks(`#if DEBUG\n${read}\n#else\nnil\n#endif`, true), []);
  assert.deepEqual(leaks(read, true), ['1: reads a switch outside #if DEBUG']);
  assert.deepEqual(leaks(`#if DEBUG\nnil\n#else\n${read}\n#endif`, true), [
    '4: reads a switch outside #if DEBUG',
  ]);
});

test("the app's own settings and comments are left alone", () => {
  assert.deepEqual(
    leaks('@AppStorage("akybaFolded") var folded = ""\n/// `-akybaOpenMac YES`, "akybaOpenMac"'),
    [],
  );
});

test('a release of the app has no switches', () => {
  const found = ['Akyba', 'Shared', 'Widgets', 'Notifications'].flatMap((folder) =>
    readdirSync(join(ios, folder), { recursive: true, withFileTypes: true })
      .filter((entry) => entry.isFile() && entry.name.endsWith('.swift'))
      .flatMap((entry) => {
        const path = relative(ios, join(entry.parentPath, entry.name));
        return leaks(readFileSync(join(ios, path), 'utf8'), path === home).map(
          (leak) => `ios/${path}:${leak}`,
        );
      }),
  );
  assert.deepEqual(found, [], 'read it in ios/Akyba/Connection/Scripted.swift, through word()');
});
