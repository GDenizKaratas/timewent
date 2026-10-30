// PLAN §24.5 updates from inside the app: a tiny state machine + its display model. Pure.
import { t, type Key } from './i18n'
import type { AppError, ErrorCode, UpdateCheck } from './types'

export type UpdateState =
  | { kind: 'idle' }
  | { kind: 'checking' }
  | { kind: 'checked'; check: UpdateCheck }
  | { kind: 'installing'; check: UpdateCheck }
  | { kind: 'install-failed'; check: UpdateCheck; error: AppError }

export type UpdateEvent =
  | { type: 'check' }
  | { type: 'checked'; check: UpdateCheck } // a click's answer, or the weekly `update` event
  | { type: 'install' }
  | { type: 'install-failed'; error: AppError }

export const IDLE_UPDATE: UpdateState = { kind: 'idle' }

export function nextUpdate(s: UpdateState, e: UpdateEvent): UpdateState {
  switch (e.type) {
    case 'check':
      return s.kind === 'installing' ? s : { kind: 'checking' }
    case 'checked':
      return s.kind === 'installing' ? s : { kind: 'checked', check: e.check }
    case 'install':
      return s.kind === 'checked' || s.kind === 'install-failed' ? { kind: 'installing', check: s.check } : s
    case 'install-failed':
      return s.kind === 'installing' ? { kind: 'install-failed', check: s.check, error: e.error } : s
  }
}

const CODES: readonly ErrorCode[] = ['network', 'not_writable', 'verify_failed', 'no_asset', 'folder', 'unknown']

/** Backend errors are `{ code, detail }` (install_update rejects with it as a JSON string). */
export function parseAppError(e: unknown): AppError {
  const text = e instanceof Error ? e.message : typeof e === 'string' ? e : JSON.stringify(e)
  let v: unknown = e
  if (typeof e === 'string' || e instanceof Error) {
    try {
      v = JSON.parse(text)
    } catch {
      return { code: 'unknown', detail: text }
    }
  }
  if (v && typeof v === 'object' && 'code' in v) {
    const o = v as { code: unknown; detail?: unknown }
    const detail = typeof o.detail === 'string' ? o.detail : ''
    return { code: CODES.includes(o.code as ErrorCode) ? (o.code as ErrorCode) : 'unknown', detail }
  }
  return { code: 'unknown', detail: text }
}

/** `✗ Couldn't reach GitHub` — the code in words; the detail belongs in a tooltip. */
export const errorText = (e: AppError): string => `✗ ${t(`err.${e.code}` as Key)}`

export type UpdateView = {
  version: string // `timewent 0.1.0` (brand + data)
  check: { text: string; disabled: boolean }
  result: { text: string; err: boolean; title: string } | null // `Up to date` or an error
  ready: { text: string; install: { text: string; disabled: boolean }; notesUrl: string | null } | null
}

export function updateView(s: UpdateState, version: string): UpdateView {
  const busy = s.kind === 'checking' || s.kind === 'installing'
  const check = { text: t(s.kind === 'checking' ? 'checking' : 'check_updates'), disabled: busy }
  const c = s.kind === 'idle' || s.kind === 'checking' ? null : s.check
  const fail = (e: AppError) => ({ text: errorText(e), err: true, title: e.detail })
  const ready =
    c?.newer && c.latest
      ? {
          text: t('update_ready', { v: c.latest }),
          install: { text: t(s.kind === 'installing' ? 'installing' : 'install_restart'), disabled: s.kind === 'installing' },
          notesUrl: c.notes_url,
        }
      : null
  let result: UpdateView['result'] = null
  if (s.kind === 'install-failed') result = fail(s.error)
  else if (c?.error) result = fail(c.error)
  else if (c && !ready) result = { text: t('up_to_date'), err: false, title: '' }
  return { version: `timewent ${version}`, check, result, ready }
}

export type RibbonView = {
  version: string
  text: string // `↑ 0.1.2 ready`
  notesUrl: string | null
  install: { text: string; disabled: boolean }
  later: string
  error: { text: string; title: string } | null
}

/** PLAN §25.2 the one-line ribbon on the main card. `dismissed` = the version `[later]` hid; an
 *  install in progress or failed always shows (it answers the user's own click). */
export function ribbonView(s: UpdateState, dismissed: string | null): RibbonView | null {
  if (s.kind === 'idle' || s.kind === 'checking') return null
  const c = s.check
  if (!c.newer || !c.latest) return null
  if (s.kind === 'checked' && dismissed === c.latest) return null
  return {
    version: c.latest,
    text: `↑ ${t('ribbon_ready', { v: c.latest })}`,
    notesUrl: c.notes_url,
    install: { text: t(s.kind === 'installing' ? 'installing' : 'ribbon_update'), disabled: s.kind === 'installing' },
    later: t('ribbon_later'),
    error: s.kind === 'install-failed' ? { text: errorText(s.error), title: s.error.detail } : null,
  }
}
