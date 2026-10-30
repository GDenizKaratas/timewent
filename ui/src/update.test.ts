import { afterEach, describe, expect, it } from 'vitest'
import { setLang } from './i18n'
import { errorText, IDLE_UPDATE, nextUpdate, parseAppError, ribbonView, updateView, type UpdateState } from './update'
import type { UpdateCheck } from './types'

const upToDate: UpdateCheck = { current: '0.1.0', latest: '0.1.0', newer: false, notes_url: null, error: null }
const ready: UpdateCheck = { current: '0.1.0', latest: '0.1.2', newer: true, notes_url: 'https://github.com/GDenizKaratas/timewent/releases/tag/v0.1.2', error: null }
const offline: UpdateCheck = { current: '0.1.0', latest: null, newer: false, notes_url: null, error: { code: 'network', detail: 'dns error' } }

const run = (...events: Parameters<typeof nextUpdate>[1][]): UpdateState => events.reduce(nextUpdate, IDLE_UPDATE)

describe('update group (PLAN §24.5)', () => {
  afterEach(() => setLang('en'))
  it('idle: version + [Check for updates], no result line', () => {
    expect(updateView(IDLE_UPDATE, '0.1.0')).toEqual({
      version: 'timewent 0.1.0',
      check: { text: 'Check for updates', disabled: false },
      result: null,
      ready: null,
    })
  })
  it('checking: the button says so and waits', () => {
    expect(updateView(run({ type: 'check' }), '0.1.0').check).toEqual({ text: 'Checking…', disabled: true })
  })
  it('up to date', () => {
    const v = updateView(run({ type: 'check' }, { type: 'checked', check: upToDate }), '0.1.0')
    expect(v.result).toEqual({ text: 'Up to date', err: false, title: '' })
    expect(v.ready).toBeNull()
    expect(v.check.disabled).toBe(false)
  })
  it('newer: `0.1.2 is ready [Install & restart]` + What\'s new', () => {
    const v = updateView(run({ type: 'check' }, { type: 'checked', check: ready }), '0.1.0')
    expect(v.result).toBeNull()
    expect(v.ready).toEqual({ text: '0.1.2 is ready', install: { text: 'Install & restart', disabled: false }, notesUrl: ready.notes_url })
  })
  it('a check error: translated code, detail only in the tooltip', () => {
    expect(updateView(run({ type: 'check' }, { type: 'checked', check: offline }), '0.1.0').result).toEqual({
      text: "✗ Couldn't reach GitHub",
      err: true,
      title: 'dns error',
    })
  })
  it('installing, then a failure keeps the ready line and says why', () => {
    const installing = run({ type: 'checked', check: ready }, { type: 'install' })
    expect(updateView(installing, '0.1.0').ready?.install).toEqual({ text: 'Installing…', disabled: true })
    expect(updateView(installing, '0.1.0').check.disabled).toBe(true)
    const failed = nextUpdate(installing, { type: 'install-failed', error: { code: 'not_writable', detail: '/Applications' } })
    const v = updateView(failed, '0.1.0')
    expect(v.ready?.install).toEqual({ text: 'Install & restart', disabled: false })
    expect(v.result).toEqual({ text: "✗ Can't replace the app where it is", err: true, title: '/Applications' })
  })
  it('the automatic `update` event shows the ready line without a click', () => {
    expect(updateView(run({ type: 'checked', check: ready }), '0.1.0').ready?.text).toBe('0.1.2 is ready')
  })
  it('turkish: no suffix glued to the version', () => {
    setLang('tr')
    const v = updateView(run({ type: 'checked', check: ready }), '0.1.0')
    expect(v.ready?.text).toBe('0.1.2 hazır')
    expect(v.ready?.install.text).toBe('Kur ve yeniden başlat')
    expect(updateView(run({ type: 'checked', check: upToDate }), '0.1.0').result?.text).toBe('Güncel')
  })
})

describe('errors from the backend', () => {
  it('install_update rejects with a JSON string of { code, detail }', () => {
    expect(parseAppError('{"code":"verify_failed","detail":"codesign"}')).toEqual({ code: 'verify_failed', detail: 'codesign' })
    expect(parseAppError(new Error('{"code":"no_asset","detail":"x"}'))).toEqual({ code: 'no_asset', detail: 'x' })
  })
  it('anything else is unknown, with the text as detail', () => {
    expect(parseAppError('boom')).toEqual({ code: 'unknown', detail: 'boom' })
    expect(parseAppError('{"code":"weird","detail":"x"}')).toEqual({ code: 'unknown', detail: 'x' })
  })
  it('every code reads as words in both languages', () => {
    for (const code of ['network', 'not_writable', 'verify_failed', 'no_asset', 'folder', 'unknown'] as const) {
      expect(errorText({ code, detail: '' })).toMatch(/^✗ [A-Z]/)
      setLang('tr')
      expect(errorText({ code, detail: '' })).toMatch(/^✗ \p{Lu}/u)
      setLang('en')
    }
  })
})

describe('update ribbon on the main card (PLAN §25.2)', () => {
  afterEach(() => setLang('en'))
  it('nothing to show until a newer version is found', () => {
    expect(ribbonView(IDLE_UPDATE, null)).toBeNull()
    expect(ribbonView(run({ type: 'check' }), null)).toBeNull()
    expect(ribbonView(run({ type: 'checked', check: upToDate }), null)).toBeNull()
    expect(ribbonView(run({ type: 'checked', check: offline }), null)).toBeNull()
  })
  it('found: `↑ 0.1.2 ready [Update] [Later]`', () => {
    expect(ribbonView(run({ type: 'checked', check: ready }), null)).toEqual({
      version: '0.1.2',
      text: '↑ 0.1.2 ready',
      notesUrl: ready.notes_url,
      install: { text: 'Update', disabled: false },
      later: 'Later',
      error: null,
    })
  })
  it('[later] hides it for that version only', () => {
    const s = run({ type: 'checked', check: ready })
    expect(ribbonView(s, '0.1.2')).toBeNull()
    expect(ribbonView(s, '0.1.1')?.version).toBe('0.1.2')
  })
  it('installing, then a failure says why on the ribbon (even if dismissed meanwhile)', () => {
    const installing = run({ type: 'checked', check: ready }, { type: 'install' })
    expect(ribbonView(installing, '0.1.2')?.install).toEqual({ text: 'Installing…', disabled: true })
    const failed = nextUpdate(installing, { type: 'install-failed', error: { code: 'network', detail: 'reset' } })
    expect(ribbonView(failed, null)?.error).toEqual({ text: "✗ Couldn't reach GitHub", title: 'reset' })
    expect(ribbonView(failed, null)?.install.disabled).toBe(false)
  })
  it('turkish', () => {
    setLang('tr')
    const r = ribbonView(run({ type: 'checked', check: ready }), null)
    expect([r?.text, r?.install.text, r?.later]).toEqual(['↑ 0.1.2 hazır', 'Güncelle', 'Sonra'])
  })
})
