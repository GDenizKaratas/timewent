// The tape: a strip of LED cells, compact, in the same row as `▸ details` (DESIGN §11.2).
// Each cell links to the segment it shows. Cell height mirrors ▇ active, ▅ passive, ▃ glance.
import { h } from '../dom'
import { clockRange, clockTime } from '../format'
import { t } from '../i18n'
import { legendItems, tapeCells, tapeGlyph, TAPE_COMPACT, type Tone } from '../tape'
import type { SegmentDto } from '../types'

const ledCell = (tone: Tone) => h('i', { class: `led tone-${tone}` })

/** Fills the strip, its axis and its legend; returns the time span (`13:57–15:41`) for the row
 *  tooltip. The legend names only the kinds on the strip, each beside its own LED cell. */
export function renderTape(
  strip: HTMLElement,
  axis: HTMLElement,
  legend: HTMLElement,
  segments: readonly SegmentDto[],
  live: boolean,
): string {
  const cells = tapeCells(segments, TAPE_COMPACT, undefined, undefined, live)
  strip.setAttribute('role', 'img')
  strip.setAttribute('aria-label', `timeline ${cells.map((c) => tapeGlyph(c.tone)).join('')}`)
  strip.replaceChildren(
    ...cells.map((c) => {
      const s = segments[c.index]
      const cell = ledCell(c.tone)
      if (c.live) cell.classList.add('live')
      if (s && !s.key.startsWith('pass:')) {
        const label = s.kind === 'gap' ? t('not_tracked') : s.kind === 'screen_off' || s.kind === 'asleep' ? t(s.kind) : s.label
        cell.title = `${clockRange(s.start_ms, s.end_ms)}  ${label}${c.live ? ` · ${t('now')}` : ''}`
        cell.dataset.seg = String(c.index)
      }
      return cell
    }),
  )
  legend.replaceChildren(...legendItems(cells).map((x) => h('span', { class: 'lg-item' }, ledCell(x.tone), x.label)))
  const first = segments[0]
  const last = segments[segments.length - 1]
  axis.replaceChildren(h('span', null, first ? clockTime(first.start_ms) : ''), h('span', null, last ? clockTime(last.end_ms) : ''))
  return first && last ? clockRange(first.start_ms, last.end_ms) : ''
}
