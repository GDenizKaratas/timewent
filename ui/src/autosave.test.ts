import { afterEach, describe, expect, it } from 'vitest'
import { setLang } from './i18n'
import { autoSaveView, DEFAULT_EXPORT_DIR, displayPath, withAutoSave } from './autosave'
import type { Prefs } from './types'

const prefs: Prefs = {
  always_on_top: true, peek_shortcut: 'Alt+Shift+Space', auto_track: false, launch_at_login: true, auto_split_after_s: 1800,
  language: 'system', auto_export_dir: null, update_check_weekly: false,
}

describe('auto-save (PLAN §24.3)', () => {
  afterEach(() => setLang('en'))
  it('off by default; the folder line suggests ~/Documents/timewent, dim', () => {
    expect(autoSaveView(prefs, null, null)).toEqual({ on: false, folder: '~/Documents/timewent', folderTitle: '~/Documents/timewent', status: null })
  })
  it('turning it on uses the folder last used, else the default; off clears it', () => {
    expect(withAutoSave(prefs, true, null).auto_export_dir).toBe(DEFAULT_EXPORT_DIR)
    expect(withAutoSave(prefs, true, '/Users/d/Exports').auto_export_dir).toBe('/Users/d/Exports')
    expect(withAutoSave({ ...prefs, auto_export_dir: '/x' }, false, '/x').auto_export_dir).toBeNull()
  })
  it('the home folder shows as ~', () => {
    expect(displayPath('/Users/deniz/Documents/timewent')).toBe('~/Documents/timewent')
    expect(displayPath('/Volumes/Backup/timewent')).toBe('/Volumes/Backup/timewent')
  })
  it('last saved file: just its name, the full path in the tooltip', () => {
    const p = '/Users/d/Documents/timewent/timewent-2026-10-15-0912-s13.json'
    expect(autoSaveView({ ...prefs, auto_export_dir: '/Users/d/Documents/timewent' }, { last_export_path: p, last_export_error: null }, null)).toEqual({
      on: true,
      folder: '~/Documents/timewent',
      folderTitle: '/Users/d/Documents/timewent',
      status: { text: 'Last saved timewent-2026-10-15-0912-s13.json', err: false, title: p },
    })
    setLang('tr')
    expect(autoSaveView(prefs, { last_export_path: p, last_export_error: null }, null).status?.text).toBe('Son kayıt: timewent-2026-10-15-0912-s13.json')
  })
  it('an error wins, in words; the detail only in the tooltip', () => {
    expect(
      autoSaveView(prefs, { last_export_path: '/a.json', last_export_error: { code: 'folder', detail: 'permission denied' } }, null).status,
    ).toEqual({ text: "✗ Can't write to that folder", err: true, title: 'permission denied' })
  })
})
