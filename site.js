(() => {
  'use strict';

  const $ = id => document.getElementById(id);
  const all = (selector, root = document) => [...root.querySelectorAll(selector)];
  const en = document.documentElement.lang === 'en';
  const lang = en ? 'en' : 'zh';
  const message = (zh, english) => en ? english : zh;
  const isFile = location.protocol === 'file:';
  const url = new URL(location.href);
  const mobile = matchMedia('(max-width: 960px)');

  // The public pages also work as a pair of standalone local files.
  if (en && !isFile) $('lang').setAttribute('href', './');
  function menu(open) {
    $('nav-switch').setAttribute('aria-expanded', String(open));
    $('nav-links').classList.toggle('open', open);
  }
  $('nav-switch').addEventListener('click', event => {
    const open = $('nav-switch').getAttribute('aria-expanded') !== 'true';
    menu(open);
    if (open && event.detail === 0) $('nav-links').querySelector('a').focus();
  });
  document.addEventListener('click', event => {
    if (!event.target.closest('#nav-switch')) menu(false);
  });
  document.addEventListener('focusin', event => {
    if (!event.target.closest('nav')) menu(false);
  });
  document.addEventListener('keydown', event => {
    if (event.key === 'Escape' && $('nav-switch').getAttribute('aria-expanded') === 'true') {
      menu(false);
      $('nav-switch').focus({ preventScroll: true });
    }
  });
  mobile.addEventListener('change', () => menu(false));

  const mast = document.querySelector('.mast');
  const links = all('a[href^="#"]', $('nav-links'));
  const sections = all('main > section');
  let activeSection = '', scheduled = false;
  function syncNavigation() {
    scheduled = false;
    mast.classList.toggle('scrolled', scrollY > 36);
    const threshold = Math.min(215, innerHeight * 0.32);
    const current = sections.filter(el => el.getBoundingClientRect().top <= threshold).pop();
    const id = current?.id || '';
    if (id === activeSection) return;
    activeSection = id;
    const group = id === 'tour' ? 'tasks' : id;
    for (const link of links) {
      if (link.hash === '#' + group) link.setAttribute('aria-current', 'location');
      else link.removeAttribute('aria-current');
    }
  }
  function updateNavigation() {
    if (!scheduled) requestAnimationFrame(syncNavigation);
    scheduled = true;
  }
  addEventListener('scroll', updateNavigation, { passive: true });
  addEventListener('resize', updateNavigation);
  addEventListener('pageshow', updateNavigation);

  const capsule = $('capsule');
  const expanded = () => capsule.getAttribute('aria-pressed') === 'true';
  capsule.addEventListener('click', () => capsule.setAttribute('aria-pressed', String(!expanded())));

  // The highlighted areas use the original 662 px panel as a coordinate system.
  const scenes = [
    ['queue', 233, message('待回看 2 条。先点开 Codex。', '2 to review. Open Codex first.'),
      message('展开 Codex', 'Open Codex'), message('Codex 和 Gemini 各有一条已完成记录。', 'Completed entries for Codex and Gemini.')],
    ['open', 358, message('仍有 2 条。看完再标记。', 'Still 2. Mark Codex when ready.'),
      message('标记处理', 'Mark reviewed'), message('Codex 报告展开，仍有两条待回看。', 'The Codex report is open. Both tasks remain in To review.')],
    ['next', 169, message('还剩 1 条：Gemini。', '1 left: Gemini.'),
      message('查看 Gemini', 'Check Gemini'), message('Codex 已标记处理，Gemini 还在队列中。', 'Only Gemini remains after marking Codex reviewed.')],
    ['gemini', 294, message('Gemini 的记录还在，随时能继续。', 'The Gemini report is still here.'),
      message('重新演示', 'Replay'), message('Gemini 的本地任务报告。', 'The local task report for Gemini.')]
  ];
  let step = 0;
  const warm = new Map();
  function preloadNext() {
    if (navigator.connection?.saveData) return;
    const next = scenes[step + 1];
    if (!next || warm.has(next[0])) return;
    const image = new Image();
    image.fetchPriority = 'low';
    image.src = 'media/' + next[0] + '-' + lang + '.png';
    warm.set(next[0], image);
  }
  let nearTour = false;
  if ('IntersectionObserver' in window) {
    const near = new IntersectionObserver(entries => {
      if (entries[0].isIntersecting) {
        nearTour = true;
        preloadNext();
        near.disconnect();
      }
    }, { rootMargin: '180px' });
    near.observe($('tour'));
  }
  function show(n) {
    step = Number.isInteger(n) && n >= 0 && n < scenes.length ? n : 0;
    const [name, h, note, next, desc] = scenes[step];
    $('stepnote').textContent = note;
    $('advance').querySelector('span').textContent = next;
    $('advance').querySelector('use').setAttribute('href', step === 3 ? '#i-RotateCcw' : '#i-ArrowRight');
    if (document.activeElement === $('hot') && step === 3) $('advance').focus({ preventScroll: true });
    $('hot').hidden = step === 3;
    $('hot').setAttribute('aria-label', next);
    const [left, top, width, height] = step === 1 ? (en ? [516,109,116,27.4] : [551,109,81,27.4]) : [27,104,127,37];
    Object.assign($('hot').style, {
      left: left / 662 * 100 + '%', top: (top + height / 2) / h * 100 + '%',
      width: width / 662 * 100 + '%', height: height / h * 100 + '%'
    });
    $('picture').style.borderRadius = '3.4% / ' + 22 / h * 100 + '%';
    const report = $('scene');
    report.alt = desc;
    report.height = h * 2;
    report.src = 'media/' + name + '-' + lang + '.png';
    all('[data-stage]').forEach(el => {
      el.setAttribute('aria-pressed', String(Number(el.dataset.stage) === Math.min(step, 2)));
    });
    if (nearTour) preloadNext();
  }
  all('[data-stage]').forEach(el => el.addEventListener('click', () => show(Number(el.dataset.stage))));
  for (const key of ['hot', 'advance']) $(key).addEventListener('click', () => show((step + 1) % scenes.length));

  // Only load images for the selected options, not every theme/layout combination.
  const groups = new Map(all('[data-picker]').map(el => [el.dataset.picker, el]));
  const options = name => all('[data-choice]', groups.get(name));
  const selected = name => options(name).find(el => el.getAttribute('aria-pressed') === 'true');
  const value = name => selected(name).dataset.choice;
  const defaults = new Map([...groups.keys()].map(name => [name, value(name)]));
  function select(name, choice) {
    if (!groups.has(name) || !options(name).some(el => el.dataset.choice === choice)) return;
    for (const el of options(name)) el.setAttribute('aria-pressed', String(el.dataset.choice === choice));
    for (const panel of all('[data-panel]')) {
      const [owner, item] = panel.dataset.panel.split(':');
      if (owner === name) panel.hidden = choice !== item;
    }
  }
  function setShot(id, file, alt) {
    const img = $(id);
    const path = 'media/' + file;
    if (path !== img.getAttribute('src')) img.src = path;
    img.alt = alt;
    img.closest('[data-zoom]').setAttribute('aria-label', message('放大截图：', 'Enlarge: ') + alt);
  }
  function refresh(name) {
    if (name === 'flow') {
      const { src, alt } = selected('flow').dataset;
      setShot('flow-image', src, alt);
    } else if (name === 'metric' || name === 'timing') {
      const { src, alt } = selected(value('metric') === 'speed' ? 'timing' : 'metric').dataset;
      setShot('metric-image', src, alt);
    } else if (name === 'layout' || name === 'finish') {
      const layout = value('layout'), finish = value('finish');
      const names = all('[data-catalog]').filter(el => el.dataset.catalog === layout ||
        (layout === 'code' && el.dataset.catalog === 'dev')).flatMap(el =>
          all('dt', el).slice(0, layout === 'code' ? (el.dataset.catalog === 'code' ? 3 : 2) : 4)
            .map(term => term.textContent.trim()));
      const alt = selected('finish').textContent.trim() + message('：', ': ') + names.join(message('、', ', '));
      const strip = document.querySelector('.rail-scroll');
      if (name === 'layout') strip.scrollLeft = 0;
      strip.closest('.rail-box').dataset.finish = finish;
      $('rail-image').width = layout === 'code' ? 1844 : 1484;
      $('rail-image').closest('figure').dataset.layout = layout;
      setShot('rail-image', 'rail-' + layout + '-' + finish + '-' + lang + '.jpg', alt);
      for (const item of all('[data-catalog]')) {
        item.classList.toggle('current', item.dataset.catalog === layout);
      }
    }
  }
  for (const [name, group] of groups) {
    group.addEventListener('click', event => {
      const option = event.target.closest('[data-choice]');
      if (!option || option.closest('[data-picker]') !== group) return;
      select(name, option.dataset.choice);
      refresh(name);
    });
    group.addEventListener('keydown', event => {
      if (!['ArrowRight', 'ArrowLeft', 'Home', 'End'].includes(event.key)) return;
      const buttons = options(name);
      let pos = buttons.indexOf(event.target);
      if (pos < 0) return;
      event.preventDefault();
      if (event.key === 'Home') pos = 0;
      else if (event.key === 'End') pos = buttons.length - 1;
      else pos = (pos + (event.key === 'ArrowRight' ? 1 : -1) + buttons.length) % buttons.length;
      buttons[pos].focus();
      buttons[pos].click();
    });
  }

  // Keep the active example when switching languages. No cookies or storage.
  const system = /Windows/i.test(navigator.userAgent) ? 'windows'
    : /Linux/i.test(navigator.userAgent) && !/Android/i.test(navigator.userAgent) ? 'linux' : 'mac';
  defaults.set('os', system);
  for (const [name, fallback] of defaults) {
    const request = url.searchParams.get(name);
    select(name, options(name).some(el => el.dataset.choice === request) ? request : fallback);
  }
  show(Number(url.searchParams.get('step')));
  if (url.searchParams.get('mini') === '1') capsule.setAttribute('aria-pressed', 'false');
  for (const name of ['flow','metric','layout']) refresh(name);
  document.documentElement.classList.add('enhanced');
  syncNavigation();

  $('lang').addEventListener('click', event => {
    if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey || event.button !== 0) return;
    const target = new URL($('lang').href);
    for (const [name, fallback] of defaults) {
      if (value(name) !== fallback) target.searchParams.set(name, value(name));
    }
    if (step) target.searchParams.set('step', step);
    if (!expanded()) target.searchParams.set('mini', 1);
    syncNavigation();
    if (activeSection) target.hash = activeSection;
    if (!target.search && !target.hash) return;
    event.preventDefault();
    location.assign(target.href);
  });

  // Named destinations can be shared without turning each interaction into a history entry.
  const examples = new Map([
    ['quota', ['metric', 'quota']], ['cost', ['metric', 'usage']],
    ['speed', ['metric', 'speed']], ['heatmap', ['metric', 'calendar']],
    ['approvals', ['flow', 'approve']], ['history', ['flow', 'history']],
    ['live', ['flow', 'live']], ['themes', ['layout', 'code']],
    ['dev', ['layout', 'dev']], ['tools', ['layout', 'desk']]
  ]);
  function visit() {
    const fragment = location.hash.slice(1);
    if (fragment === 'zh' || fragment === 'en') {
      location.replace(fragment === 'en' ? 'en.html' : 'index.html');
      return;
    }
    const destination = examples.get(fragment);
    if (!destination) return;
    const [name, choice] = destination;
    select(name, choice);
    refresh(name);
    updateNavigation();
  }
  window.addEventListener('hashchange', visit);
  visit();

  // WebKit can reset the initial fragment scroll to zero during its first
  // viewport resize. Repair only a missed initial link, never a restored tab.
  window.addEventListener('pageshow', event => {
    if (event.persisted || !url.hash) return;
    const nav = performance.getEntriesByType('navigation')[0];
    if (nav && nav.type !== 'navigate') return;
    const target = document.getElementById(url.hash.slice(1));
    if (!target || !target.closest('main')) return;
    requestAnimationFrame(() => requestAnimationFrame(() => {
      if (!scrollY && location.hash === url.hash && target.getBoundingClientRect().top > 180) {
        target.scrollIntoView({ block: 'start', behavior: 'instant' });
      }
    }));
  }, { once: true });

  // Native dialogs keep keyboard focus inside and support Escape.
  const player = $('player'), video = $('video'), viewer = $('viewer');
  for (const dialog of [player, viewer]) {
    dialog.addEventListener('click', event => { if (event.target === dialog) dialog.close(); });
    dialog.querySelector('[data-dismiss]').addEventListener('click', () => dialog.close());
  }
  $('watch').addEventListener('click', () => {
    const file = 'media/toprail-demo-' + lang;
    if (!player.showModal || !video.canPlayType('video/mp4')) {
      location.assign(file + '.mp4');
      return;
    }
    video.replaceChildren();
    video.poster = 'media/cover-' + lang + '.jpg';
    video.src = file + '.mp4';
    if (!isFile) {
      const track = document.createElement('track');
      track.kind = 'captions';
      track.srclang = en ? 'en' : 'zh-CN';
      track.label = message('简体中文', 'English');
      track.src = file + '.vtt';
      video.append(track);
    }
    player.showModal();
    video.play().catch(() => {});
  });
  player.addEventListener('close', () => {
    video.pause();
    video.removeAttribute('src');
    video.replaceChildren();
    video.load();
    $('watch').focus({ preventScroll: true });
  });
  let opener;
  const large = new Image(), scroll = viewer.querySelector('.scroll-view');
  large.id = 'large';
  scroll.append(large);
  function zoom(on) {
    const width = on ? Math.max(large.naturalWidth, Math.ceil(large.clientWidth * 1.5)) : 0;
    large.style.width = on ? width + 'px' : '';
    $('magnify').setAttribute('aria-pressed', String(on));
    scroll.classList.toggle('zoomed', on);
    scroll.scrollLeft = scroll.scrollTop = 0;
  }
  for (const button of all('[data-zoom]')) {
    button.addEventListener('click', () => {
      const image = button.querySelector('img');
      if (!viewer.showModal) {
        location.assign(image.src);
        return;
      }
      opener = button;
      $('viewer-title').textContent = image.alt;
      large.alt = image.alt;
      large.src = image.src;
      viewer.showModal();
      zoom(false);
    });
  }
  $('magnify').addEventListener('click', () => zoom(!scroll.classList.contains('zoomed')));
  large.addEventListener('click', () => $('magnify').click());
  viewer.addEventListener('close', () => {
    large.removeAttribute('src');
    opener?.focus({ preventScroll: true });
  });
})();
