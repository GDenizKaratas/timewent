import { afterEach, describe, expect, it } from 'vitest'
import { setLang } from './i18n'
import { betweenRange, pickDefaults, rangeBounds, rangeIncludesNow, rangeKey, rangeLabel } from './ranges'
import type { Status } from './types'

const NOW = new Date(2026, 9, 15, 10, 30).getTime() // Thu 15 Oct 2026, local

describe('rangeLabel (PLAN §24.4 context strip)', () => {
  afterEach(() => setLang('en'))
  it('month: localized month name and year', () => {
    expect(rangeLabel({ kind: 'month', offset: 0 }, NOW)).toBe('October 2026')
    expect(rangeLabel({ kind: 'month', offset: -1 }, NOW)).toBe('September 2026')
    setLang('tr')
    expect(rangeLabel({ kind: 'month', offset: 0 }, NOW)).toBe('Ekim 2026')
    expect(rangeLabel({ kind: 'month', offset: -1 }, NOW)).toBe('Eylül 2026')
  })
  it('month offsets cross the year', () => {
    expect(rangeLabel({ kind: 'month', offset: -10 }, NOW)).toBe('December 2025')
  })
  it('between: dd.mm – dd.mm in this year, with the year otherwise; one day once', () => {
    expect(rangeLabel({ kind: 'between', from: '2026-10-01', to: '2026-10-15' }, NOW)).toBe('01.10 – 15.10')
    expect(rangeLabel({ kind: 'between', from: '2025-12-20', to: '2026-01-05' }, NOW)).toBe('20.12.2025 – 05.01.2026')
    expect(rangeLabel({ kind: 'between', from: '2026-10-03', to: '2026-10-03' }, NOW)).toBe('03.10')
  })
  it('all: the dictionary word', () => {
    expect(rangeLabel({ kind: 'all' }, NOW)).toBe('All')
    setLang('tr')
    expect(rangeLabel({ kind: 'all' }, NOW)).toBe('Tümü')
  })
})

describe('rangeBounds: local [from, to) in ms', () => {
  it('this month: the 1st 00:00 → the next 1st', () => {
    expect(rangeBounds({ kind: 'month', offset: 0 }, NOW)).toEqual([new Date(2026, 9, 1).getTime(), new Date(2026, 10, 1).getTime()])
  })
  it('last month', () => {
    expect(rangeBounds({ kind: 'month', offset: -1 }, NOW)).toEqual([new Date(2026, 8, 1).getTime(), new Date(2026, 9, 1).getTime()])
  })
  it('between is inclusive of both days', () => {
    expect(rangeBounds({ kind: 'between', from: '2026-10-01', to: '2026-10-02' }, NOW)).toEqual([
      new Date(2026, 9, 1).getTime(),
      new Date(2026, 9, 3).getTime(),
    ])
  })
})

describe('betweenRange (pick dates)', () => {
  it('two dates → an inclusive range', () => {
    expect(betweenRange('2026-10-01', '2026-10-15')).toEqual({ kind: 'between', from: '2026-10-01', to: '2026-10-15' })
  })
  it('reversed dates are put in order', () => {
    expect(betweenRange('2026-10-15', '2026-10-01')).toEqual({ kind: 'between', from: '2026-10-01', to: '2026-10-15' })
  })
  it('an empty or malformed date → null', () => {
    expect(betweenRange('', '2026-10-01')).toBeNull()
    expect(betweenRange('2026-1-01', '2026-10-01')).toBeNull()
  })
  it('defaults: the 1st of this month → today, nothing after today', () => {
    expect(pickDefaults(NOW)).toEqual({ from: '2026-10-01', to: '2026-10-15', max: '2026-10-15' })
  })
})

describe('rangeKey (file names)', () => {
  it('session, today, week, all as before', () => {
    expect(rangeKey({ kind: 'session', id: 7 }, NOW)).toBe('session-7')
    expect(rangeKey({ kind: 'today' }, NOW)).toBe('today')
    expect(rangeKey({ kind: 'all' }, NOW)).toBe('all')
  })
  it('month → its year-month; between → from_to', () => {
    expect(rangeKey({ kind: 'month', offset: -1 }, NOW)).toBe('2026-09')
    expect(rangeKey({ kind: 'between', from: '2026-10-01', to: '2026-10-15' }, NOW)).toBe('2026-10-01_2026-10-15')
  })
})

describe('rangeIncludesNow (live row / live tape cell)', () => {
  const st = { tracking: true, session_id: 4 } as Status
  it('not tracking → never', () => {
    expect(rangeIncludesNow({ kind: 'today' }, { ...st, tracking: false }, NOW)).toBe(false)
  })
  it('session: only the running one', () => {
    expect(rangeIncludesNow({ kind: 'session', id: 4 }, st, NOW)).toBe(true)
    expect(rangeIncludesNow({ kind: 'session', id: 3 }, st, NOW)).toBe(false)
  })
  it('this month yes, last month no', () => {
    expect(rangeIncludesNow({ kind: 'month', offset: 0 }, st, NOW)).toBe(true)
    expect(rangeIncludesNow({ kind: 'month', offset: -1 }, st, NOW)).toBe(false)
  })
  it('between: only when it reaches today', () => {
    expect(rangeIncludesNow({ kind: 'between', from: '2026-10-01', to: '2026-10-15' }, st, NOW)).toBe(true)
    expect(rangeIncludesNow({ kind: 'between', from: '2026-10-01', to: '2026-10-14' }, st, NOW)).toBe(false)
  })
  it('today, week, all: yes', () => {
    for (const k of ['today', 'week', 'all'] as const) expect(rangeIncludesNow({ kind: k }, st, NOW)).toBe(true)
  })
})
