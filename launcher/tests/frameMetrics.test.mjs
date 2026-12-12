import assert from 'node:assert/strict'
import test from 'node:test'
import { updateFrameMetrics } from '../src/frameMetrics.ts'

const session = () => ({ startedAt: 0, fps: null, frameMs: null })
const report = (n, us) =>
  'INFO times between presents over ' + n + ' frames: median 10.0, longest 95.0; total interval ' + us + ' us'
const lastSecond = '60.0 fps, 16.7 ms/frame (13.1 ms preparing)'

test('the one-second line cannot overwrite the matching window', () => {
  const stats = session()
  assert.ok(updateFrameMetrics(stats, report(100, 5000000)))
  assert.equal(updateFrameMetrics(stats, lastSecond), false)
  assert.deepEqual([stats.fps, stats.frameMs], [20, 50])
  assert.ok(updateFrameMetrics(stats, report(301, 5000000)))
  assert.deepEqual([stats.fps, stats.frameMs], [60.2, 5000 / 301])
})

test('a fresh session can still read an old runtime', () => {
  const stats = session()
  assert.equal(updateFrameMetrics(stats, 'times between presents over 50 frames: median 21.0'), false)
  assert.ok(updateFrameMetrics(stats, lastSecond))
  assert.deepEqual([stats.fps, stats.frameMs], [60, 16.7])
  assert.ok(updateFrameMetrics(stats, report(150, 5000000)))
  assert.deepEqual([stats.fps, stats.frameMs], [30, 1000 / 30])
})

test('a cap or invalid count cannot change either reading', () => {
  const stats = session()
  for (const line of ['cap 60 fps', report(0, 5000000), report(50, 0), report(3, '9007199254740992')]) {
    assert.equal(updateFrameMetrics(stats, line), false)
  }
  assert.deepEqual(stats, session())
})
