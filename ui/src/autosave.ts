// PLAN §24.3 auto-save every session: Settings → History `# auto-save`. Pure.
import { t } from './i18n'
import { errorText } from './update'
import type { ExportStatus, Prefs } from './types'

/** The backend expands `~` and creates the folder if missing. */
export const DEFAULT_EXPORT_DIR = '~/Documents/timewent'

/** On → the folder used last (this settings visit), else the default; off → null. */
export const withAutoSave = (p: Prefs, on: boolean, remembered: string | null): Prefs => ({
  ...p,
  auto_export_dir: on ? (p.auto_export_dir ?? remembered ?? DEFAULT_EXPORT_DIR) : null,
})

/** `/Users/<name>/…` → `~/…` (macOS home folders). */
export const displayPath = (path: string): string => path.replace(/^\/Users\/[^/]+(?=\/|$)/, '~')

const baseName = (path: string): string => path.split('/').pop() || path

export type AutoSaveView = {
  on: boolean
  folder: string // shown (home as ~)
  folderTitle: string // full path
  status: { text: string; err: boolean; title: string } | null // dim: last saved file, or the error in dim red
}

export function autoSaveView(p: Prefs, st: ExportStatus | null, remembered: string | null): AutoSaveView {
  const dir = p.auto_export_dir ?? remembered ?? DEFAULT_EXPORT_DIR
  let status: AutoSaveView['status'] = null
  if (st?.last_export_error) status = { text: errorText(st.last_export_error), err: true, title: st.last_export_error.detail }
  else if (st?.last_export_path) status = { text: t('last_saved', { f: baseName(st.last_export_path) }), err: false, title: st.last_export_path }
  return { on: p.auto_export_dir !== null, folder: displayPath(dir), folderTitle: dir, status }
}
