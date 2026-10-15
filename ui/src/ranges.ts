// PLAN §24.4 any date range: month / between. Pure: the clock always arrives as `nowMs`.
import { lang, t } from './i18n'
import type { Range, Status } from './types'

const pad2 = (n: number) => String(n).padStart(2, '0')
const DATE = /^(\d{4})-(\d{2})-(\d{2})$/

/** Local `YYYY-MM-DD`. */
export const isoDay = (ms: number): string => {
  const d = new Date(ms)
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`
}

const parseDay = (s: string): Date | null => {
  const m = DATE.exec(s)
  return m ? new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3])) : null
}

const monthStart = (nowMs: number, offset: number): Date => {
  const d = new Date(nowMs)
  return new Date(d.getFullYear(), d.getMonth() + offset, 1)
}

/** Local [from, to) of a month / between range, in ms. Other ranges → null (the backend resolves them). */
export function rangeBounds(r: Range, nowMs: number): [number, number] | null {
  if (r.kind === 'month') {
    const a = monthStart(nowMs, r.offset)
    return [a.getTime(), new Date(a.getFullYear(), a.getMonth() + 1, 1).getTime()]
  }
  if (r.kind === 'between') {
    const a = parseDay(r.from)
    const b = parseDay(r.to)
    if (!a || !b) return null
    return [a.getTime(), new Date(b.getFullYear(), b.getMonth(), b.getDate() + 1).getTime()]
  }
  return null
}

/** Context strip text: `October 2026` / `Ekim 2026`, `01.10 – 15.10`, `All`. */
export function rangeLabel(r: Range, nowMs: number): string {
  switch (r.kind) {
    case 'month': {
      // Intl gives the localized month name; the first letter is capitalised (labels start with a capital)
      const s = new Intl.DateTimeFormat(lang(), { month: 'long', year: 'numeric' }).format(monthStart(nowMs, r.offset))
      return s.charAt(0).toLocaleUpperCase(lang()) + s.slice(1)
    }
    case 'between': {
      const a = parseDay(r.from)
      const b = parseDay(r.to)
      if (!a || !b) return `${r.from} – ${r.to}`
      const year = new Date(nowMs).getFullYear()
      const withYear = a.getFullYear() !== year || b.getFullYear() !== year
      const fmt = (d: Date) => `${pad2(d.getDate())}.${pad2(d.getMonth() + 1)}${withYear ? `.${d.getFullYear()}` : ''}`
      return r.from === r.to ? fmt(a) : `${fmt(a)} – ${fmt(b)}`
    }
    case 'all':
      return t('hr_all')
    case 'today':
      return t('tab_today')
    case 'week':
      return t('tab_week')
    case 'session':
      return t('tab_session')
  }
}

/** Two picked dates → an inclusive range, in order; null while either is empty / malformed. */
export function betweenRange(a: string, b: string): Range | null {
  if (!parseDay(a) || !parseDay(b)) return null
  const [from, to] = a <= b ? [a, b] : [b, a]
  return { kind: 'between', from, to }
}

/** Pick dates: the 1st of this month → today; nothing after today. */
export function pickDefaults(nowMs: number): { from: string; to: string; max: string } {
  const today = isoDay(nowMs)
  return { from: isoDay(monthStart(nowMs, 0).getTime()), to: today, max: today }
}

/** File-name friendly range name (export). */
export function rangeKey(r: Range, nowMs: number): string {
  switch (r.kind) {
    case 'session':
      return `session-${r.id}`
    case 'month':
      return isoDay(monthStart(nowMs, r.offset).getTime()).slice(0, 7)
    case 'between':
      return `${r.from}_${r.to}`
    default:
      return r.kind
  }
}

/** Tracking and the range contains the running session's "now". */
export function rangeIncludesNow(r: Range, st: Pick<Status, 'tracking' | 'session_id'> | null, nowMs: number): boolean {
  if (!st?.tracking) return false
  if (r.kind === 'session') return r.id === st.session_id
  const b = rangeBounds(r, nowMs)
  return b === null || (b[0] <= nowMs && nowMs < b[1])
}
