// timewent download page: EN/TR toggle, copy buttons, LED cells. No dependencies.
;(function () {
  'use strict'

  // English lives in the HTML (works without JS); Turkish lives here. Strings are static and ours.
  var TR = {
    tagline: 'Zamanın nereye gittiğini gör',
    lede: 'macOS için küçük, yerelde çalışan bir zaman takipçisi. Zamanlayıcı yok, görev yok, etiket yok. Her zamanki gibi çalış, sonra bak.',
    alt_hero: 'timewent: o an ne üzerinde olduğunu gösteren küçük pencere ve zamanın nereye gittiğini gösteren panel',
    h_install: 'kurulum',
    step1: '<b>Terminal</b>’i aç. (<kbd>⌘</kbd> <kbd>Space</kbd>’e bas, <i>Terminal</i> yaz, <kbd>Enter</kbd>’a bas.)',
    step2: 'Bu satırı kopyala, Terminal’e yapıştır ve <kbd>Enter</kbd>’a bas:',
    step3: 'Bu kadar. timewent <b>Uygulamalar</b> klasörüne yerleşir ve açılır. Geliştirici aracı gerekmez.',
    first_launch: 'İlk açılışta küçük penceredeki <b>▶</b>’e bas, macOS sorunca <b>Erişilebilirlik</b> iznini ver. timewent dosya ve sayfa adlarını bu izinle görür.',
    req: 'macOS 12 veya üstü gerekir. Apple Silicon ve Intel Mac’lerde çalışır.',
    copy: 'Kopyala',
    copied: 'Kopyalandı',
    h_what: 'ne yapar',
    p1_t: 'Kendiliğinden takip eder.',
    p1: 'Hiç görev başlatmazsın. Önde hangi uygulama, proje, dosya ya da site olduğunu ve ne kadar kaldığını kendisi görür.',
    p2_t: 'Bağlamı anlar.',
    p2: 'İki kodlama arasında ChatGPT’de ya da dokümanlarda yaptığın araştırma o projeye sayılır. 2 saniyelik bir göz atma odağını bozmaz.',
    p3_t: 'Ne zaman uzakta olduğunu bilir.',
    p3: 'Okumak uzakta sayılmaz, görüntülü görüşme de boşta sayılmaz. 3 dakika uzaklaşırsan, kalktığın andan itibaren uzakta sayılır.',
    p4_t: 'Bakmak için tek tuş.',
    p4: '<kbd>⌥⇧Space</kbd> ile her yerden bakarsın; tekrar basınca işine dönersin. Bir oturumu JSON olarak kopyala, istediğin yapay zekâya ne yaptığını sor.',
    light: '~6 MB · takipte ~%0,4 CPU · durunca %0.',
    alt_panel: 'panel: zamanın nereye gittiği, proje ayrıntıları ve en çok kullanılanlar',
    h_privacy: 'gizlilik',
    priv_lead: 'Yalnızca üst bilgi. timewent öndeki uygulamayı, pencere başlığını, tarayıcı sekmesinin adresini ve klavyeye ya da fareye en son kaç saniye önce dokunduğunu okur.',
    never1: 'Tuş vuruşlarını asla okumaz. Klavye kancası yoktur; ne yazdığını bilemez.',
    never2: 'Ekran görüntüsü almaz, panoya bakmaz.',
    never3: 'Bir sayfanın ya da dosyanın içeriğini okumaz.',
    only1: 'Verilerin Mac’inde kalır: <code>~/Library/Application Support/dev.timewent.app/</code>',
    only2: 'Tek ağ isteği GitHub’a en yeni sürümü sormaktır. Hesap yok, telemetri yok.',
    perms: 'macOS bir kez Erişilebilirlik (pencere başlıkları) ve Otomasyon (tarayıcı adresleri, şarkı adları) izni ister.',
    h_updates: 'güncelleme ve kaldırma',
    upd1: 'timewent günde bir kez yeni sürüm var mı diye bakar. Varsa panelin altında bir satır belirir:',
    rib_ready: '↑ 0.1.2 hazır',
    rib_update: 'Güncelle',
    rib_later: 'Sonra',
    upd2: 'Tek tıkla güncellenir. Sen onaylamadan hiçbir şey kurulmaz. Günlük denetimi Ayarlar → Genel’den kapatabilirsin.',
    uninst: 'Kaldırmak için timewent’ten çık, sonra bunu Terminal’e yapıştır:',
    uninst_hist: 'Geçmişini de silmek için:',
    h_zip: 'ya da .zip’i indir',
    zip_lead: 'Terminal kullanmak istemiyor musun? Uygulamayı kendin indir.',
    zip1: '<a href="https://github.com/GDenizKaratas/timewent/releases/latest/download/timewent-macos-universal.zip">timewent-macos-universal.zip</a> dosyasını indir.',
    zip2: 'Aç ve <b>timewent.app</b>’i <b>Uygulamalar</b> klasörüne sürükle.',
    zip3: 'İlk seferde <b>timewent.app</b>’e sağ tıkla → <b>Aç</b>, sonra yine <b>Aç</b>. Uygulama Apple tarafından onaylanmadı (notarize edilmedi), bu yüzden macOS bir kez sorar.',
    zip4: 'macOS yine de engellerse: <i>Sistem Ayarları → Gizlilik ve Güvenlik</i>, aşağı kaydır, <b>Yine de Aç</b>’a tıkla.',
    zip_btn: '.zip’i indir',
    license: 'MIT lisansı',
    foot_req: 'macOS 12+',
    foot_local: 'Mac’inde kalır',
  }
  var DESC = {
    en: document.querySelector('meta[name="description"]').getAttribute('content'),
    tr: 'Zamanın nereye gittiğini gör. macOS için küçük, yerelde çalışan bir zaman takipçisi. Zamanlayıcı yok, görev yok, etiket yok.',
  }

  // Remember the English that the HTML shipped with, so switching back needs no second dictionary.
  var EN = {}
  var textEls = document.querySelectorAll('[data-i18n]')
  var altEls = document.querySelectorAll('[data-i18n-alt]')
  textEls.forEach(function (el) { EN[el.dataset.i18n] = el.innerHTML })
  altEls.forEach(function (el) { EN[el.dataset.i18nAlt] = el.getAttribute('alt') })
  EN.copied = 'Copied'

  var lang = 'en'
  function t(key) {
    return (lang === 'tr' && TR[key]) || EN[key] || key
  }

  function apply(next) {
    lang = next
    document.documentElement.lang = next
    textEls.forEach(function (el) {
      if (el.dataset.copied) return // a copy button mid-feedback keeps its label until it resets
      el.innerHTML = t(el.dataset.i18n)
    })
    altEls.forEach(function (el) { el.setAttribute('alt', t(el.dataset.i18nAlt)) })
    document.querySelectorAll('img[data-src-tr]').forEach(function (img) {
      if (!img.dataset.srcEn) img.dataset.srcEn = img.getAttribute('src')
      img.setAttribute('src', next === 'tr' ? img.dataset.srcTr : img.dataset.srcEn)
    })
    document.querySelector('meta[name="description"]').setAttribute('content', DESC[next])
    document.querySelectorAll('[data-lang]').forEach(function (b) {
      b.setAttribute('aria-pressed', String(b.dataset.lang === next))
    })
  }

  var saved = null
  try { saved = localStorage.getItem('timewent.lang') } catch (e) { /* storage blocked */ }
  var nav = (navigator.language || '').toLowerCase()
  var initial = saved === 'en' || saved === 'tr' ? saved : nav.indexOf('tr') === 0 ? 'tr' : 'en'
  if (initial !== 'en') apply(initial)

  document.querySelectorAll('[data-lang]').forEach(function (b) {
    b.addEventListener('click', function () {
      apply(b.dataset.lang)
      try { localStorage.setItem('timewent.lang', b.dataset.lang) } catch (e) { /* storage blocked */ }
    })
  })

  // Copy buttons
  function copyText(text) {
    if (navigator.clipboard && window.isSecureContext) return navigator.clipboard.writeText(text)
    return new Promise(function (resolve, reject) {
      var ta = document.createElement('textarea')
      ta.value = text
      ta.setAttribute('readonly', '')
      ta.style.position = 'fixed'
      ta.style.opacity = '0'
      document.body.appendChild(ta)
      ta.select()
      var ok = false
      try { ok = document.execCommand('copy') } catch (e) { ok = false }
      document.body.removeChild(ta)
      ok ? resolve() : reject(new Error('copy failed'))
    })
  }
  document.querySelectorAll('[data-copy]').forEach(function (btn) {
    var timer = 0
    btn.addEventListener('click', function () {
      var src = document.getElementById(btn.dataset.copy)
      copyText(src.textContent.trim()).then(
        function () {
          clearTimeout(timer)
          btn.dataset.copied = '1'
          btn.textContent = t('copied')
          btn.classList.add('done')
          timer = setTimeout(function () {
            delete btn.dataset.copied
            btn.classList.remove('done')
            btn.innerHTML = t('copy')
          }, 1600)
        },
        function () {
          // Clipboard refused: select the line so ⌘C works.
          var r = document.createRange()
          r.selectNodeContents(src)
          var s = window.getSelection()
          s.removeAllRanges()
          s.addRange(r)
        }
      )
    })
  })

  // LED cells: meters (10 cells, `n` lit) and the tape (one letter per cell).
  function cell(cls) {
    var i = document.createElement('i')
    i.className = cls
    return i
  }
  document.querySelectorAll('[data-meter]').forEach(function (m) {
    var on = Number(m.dataset.meter) || 0
    var now = m.hasAttribute('data-now')
    for (var k = 0; k < 10; k++) m.appendChild(cell(k < on ? (now ? 'on now' : 'on') : 'off'))
  })
  var TAPE = { a: '', p: 'p', g: 'g', x: 'away', _: 'gap', N: 'now' }
  document.querySelectorAll('[data-tape]').forEach(function (tape) {
    tape.dataset.tape.split('').forEach(function (ch) { tape.appendChild(cell(TAPE[ch] || '')) })
  })
})()
