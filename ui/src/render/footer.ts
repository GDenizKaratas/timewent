// Footer: range tabs left; copy, json, settings right — plus a transient message slot.
// (Window controls — stop, collapse — live in the pill only.)
import { h } from '../dom'
import { onLangChange, t, type Key } from '../i18n'
import { tbtn } from './button'

export function createFooter(on: { copy: () => void; export: () => void; settings: () => void }) {
  const msg = h('span', { class: 'msg' })
  const rangeSlot = h('span', { class: 'range-slot' })
  const btn = (text: Key, title: Key, onclick: () => void, cls?: string) => {
    const b = tbtn(t(text), { title: t(title), onclick, ...(cls ? { cls } : {}) })
    onLangChange(() => {
      if (text !== title) b.textContent = t(text)
      b.title = t(title)
      b.setAttribute('aria-label', t(title))
    })
    return b
  }
  const settingsBtn = tbtn('⚙', { title: t('settings_title'), onclick: on.settings, cls: 'icon-sm' })
  // PLAN §24.5: a tiny dim dot on ⚙ when the weekly check found an update
  const dot = h('i', { class: 'upd-dot', attrs: { 'aria-hidden': 'true' } })
  dot.hidden = true
  settingsBtn.append(dot)
  let dotOn = false
  const paintGear = () => {
    const title = dotOn ? `${t('settings_title')} · ${t('update_dot_title')}` : t('settings_title')
    settingsBtn.title = title
    settingsBtn.setAttribute('aria-label', title)
    dot.hidden = !dotOn
  }
  onLangChange(paintGear)
  const el = h(
    'footer',
    { class: 'foot' },
    rangeSlot,
    msg,
    h('span', { class: 'grow' }),
    btn('copy', 'copy_title', on.copy),
    btn('download', 'download_title', on.export), // always JSON (Copy = JSON, Download = file)
    settingsBtn,
  )
  let timer: ReturnType<typeof setTimeout> | undefined

  function flash(text: string, ms = 4000) {
    msg.textContent = text
    msg.title = text
    el.classList.add('flashing')
    clearTimeout(timer)
    timer = setTimeout(() => {
      msg.textContent = ''
      el.classList.remove('flashing')
    }, ms)
  }

  function setDot(on: boolean) {
    dotOn = on
    paintGear()
  }

  return { el, rangeSlot, flash, setDot }
}
