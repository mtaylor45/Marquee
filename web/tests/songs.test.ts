import { test } from 'node:test';
import assert from 'node:assert/strict';
import { formatSize, searchUrl, splitPath, title } from '../src/lib/songs.ts';

test('song path helpers', () => {
  assert.deepEqual(splitPath('Bing Crosby/White Christmas (1947)/01 White Christmas.flac'), { file: '01 White Christmas.flac', folder: 'Bing Crosby/White Christmas (1947)' });
  assert.deepEqual(splitPath('Carol.mp3'), { file: 'Carol.mp3', folder: '' });
  assert.equal(title('a/Rockin\' Around.mp3'), "Rockin' Around");
  assert.equal(formatSize(4_300_000), '4.3 MB');
  assert.equal(searchUrl(' white  christmas ', 10, true), '/api/audio?q=white++christmas&limit=10&refresh=true');
});
