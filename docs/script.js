// pydev site: tabs, terminal demo, tool explorer and small interactive pieces.
// Everything here is progressive enhancement: without JavaScript every panel
// is shown, stacked, and the static examples in the HTML stay readable.
(() => {
  'use strict';

  const DATA = window.PYDEV || { version: '', categories: [], tools: {}, demos: [] };
  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));
  const reduceMotion = window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  const esc = (text) => String(text).replace(/[&<>"']/g, (ch) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[ch]));
  const sleep = (ms) => new Promise((resolve) => window.setTimeout(resolve, ms));

  const tabs = $$('[role="tab"]');
  const panels = $$('[role="tabpanel"]');
  const panelIds = panels.map((panel) => panel.id);
  const modeLabel = $('#sl-mode');
  const posLabel = $('#sl-pos');
  let current = null;

  // ---------- scroll reveal ----------

  const revealObserver = 'IntersectionObserver' in window
    ? new IntersectionObserver((entries) => {
      entries.forEach((entry) => {
        if (entry.isIntersecting) {
          entry.target.classList.add('is-in');
          revealObserver.unobserve(entry.target);
        }
      });
    }, { rootMargin: '0px 0px -6% 0px' })
    : null;

  function armReveals(panel) {
    const items = $$('[data-reveal]', panel);
    items.forEach((el, index) => {
      el.classList.remove('is-in');
      el.style.setProperty('--d', `${Math.min(index, 8) * 55}ms`);
      if (revealObserver && !reduceMotion) revealObserver.observe(el);
      else el.classList.add('is-in');
    });
  }

  // ---------- tabs and routing ----------

  function parseHash() {
    const raw = decodeURIComponent(window.location.hash.replace(/^#/, ''));
    const [panel, sub] = raw.split('/');
    return { panel: panelIds.includes(panel) ? panel : 'start', sub: sub || '' };
  }

  function activate(id, { focus = false, scroll = true } = {}) {
    if (!panelIds.includes(id)) id = 'start';
    const changed = id !== current;
    tabs.forEach((tab) => {
      const selected = tab.getAttribute('aria-controls') === id;
      tab.setAttribute('aria-selected', String(selected));
      tab.tabIndex = selected ? 0 : -1;
      if (selected) {
        if (focus) tab.focus();
        if (tab.scrollIntoView) tab.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      }
    });
    if (changed) {
      panels.forEach((panel) => {
        const active = panel.id === id;
        panel.classList.toggle('is-active', active);
        if (active) armReveals(panel);
      });
      current = id;
      if (modeLabel) modeLabel.textContent = $(`#tab-${id}`) ? $(`#tab-${id}`).textContent.replace(/^\d/, '') : id;
      if (scroll) window.scrollTo(0, 0);
      document.dispatchEvent(new CustomEvent('pydev:tab', { detail: id }));
      updateProgress();
      updatePosition();
    }
  }

  function go(id, sub = '') {
    // Switch at once, so quick key presses build on each other, then record the hash.
    activate(id);
    const hash = `#${id}${sub ? `/${sub}` : ''}`;
    if (window.location.hash !== hash) window.location.hash = hash;
  }

  function route() {
    const { panel, sub } = parseHash();
    activate(panel);
    if (panel === 'tools' && sub && DATA.tools[sub]) selectTool(sub, { updateHash: false });
  }

  window.addEventListener('hashchange', route);

  // Arrow keys inside the tab strip move between tabs, as the ARIA pattern expects.
  tabs.forEach((tab, index) => {
    tab.addEventListener('keydown', (event) => {
      let next = null;
      if (event.key === 'ArrowRight') next = tabs[(index + 1) % tabs.length];
      else if (event.key === 'ArrowLeft') next = tabs[(index - 1 + tabs.length) % tabs.length];
      else if (event.key === 'Home') next = tabs[0];
      else if (event.key === 'End') next = tabs[tabs.length - 1];
      if (next) {
        event.preventDefault();
        event.stopPropagation();
        go(next.getAttribute('aria-controls'));
        next.focus();
      }
    });
  });

  // Page-wide shortcuts, ignored while the reader is typing or using modifiers.
  document.addEventListener('keydown', (event) => {
    if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) return;
    const target = event.target;
    const typing = target && (target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName));
    if (typing) {
      if (event.key === 'Escape' && target.id === 'tool-search') target.blur();
      return;
    }
    const index = panelIds.indexOf(current);
    if (event.key === 'ArrowRight' || event.key === 'ArrowLeft') {
      const step = event.key === 'ArrowRight' ? 1 : -1;
      event.preventDefault();
      go(panelIds[(index + step + panelIds.length) % panelIds.length]);
    } else if (/^[1-9]$/.test(event.key) && Number(event.key) <= panelIds.length) {
      event.preventDefault();
      go(panelIds[Number(event.key) - 1]);
    } else if (event.key === '/') {
      event.preventDefault();
      if (current !== 'tools') go('tools');
      const search = $('#tool-search');
      if (search) window.setTimeout(() => search.focus(), 0);
    }
  });

  // ---------- status line: less-style position in the current panel ----------

  function updatePosition() {
    if (!posLabel) return;
    const max = document.documentElement.scrollHeight - window.innerHeight;
    if (max <= 4) posLabel.textContent = 'all';
    else if (window.scrollY <= 2) posLabel.textContent = 'top';
    else if (window.scrollY >= max - 2) posLabel.textContent = 'bot';
    else posLabel.textContent = `${Math.round((window.scrollY / max) * 100)}%`;
  }
  window.addEventListener('scroll', updatePosition, { passive: true });
  window.addEventListener('resize', updatePosition);

  // ---------- copy buttons ----------

  async function copyText(button, text, selectNode) {
    const label = button.textContent;
    try {
      await navigator.clipboard.writeText(text);
      button.textContent = 'copied';
      button.classList.add('done');
    } catch {
      if (selectNode) {
        const range = document.createRange();
        range.selectNodeContents(selectNode);
        const selection = window.getSelection();
        selection.removeAllRanges();
        selection.addRange(range);
      }
      button.textContent = 'selected';
    }
    window.setTimeout(() => { button.textContent = label; button.classList.remove('done'); }, 1600);
  }

  const commandText = (node) => node.textContent.split('\n').map((line) => line.replace(/^\$ /, '')).join('\n').trim();

  $$('.copy[data-copy]').forEach((button) => {
    button.addEventListener('click', () => {
      const node = document.getElementById(button.dataset.copy);
      if (node) copyText(button, commandText(node), node);
    });
  });

  // ---------- editions ----------

  const EDITION_PATH = {
    c: (name) => `bin/c/${name}`,
    python: (name) => `python3 python/${name}.py`,
    rust: (name) => `rust/target/release/${name}`,
  };
  const withEdition = (edition, command) => {
    const space = command.indexOf(' ');
    const name = space < 0 ? command : command.slice(0, space);
    const rest = space < 0 ? '' : command.slice(space);
    return EDITION_PATH[edition](name) + rest;
  };

  // ---------- terminal demo ----------

  const demo = $('#demo code');
  const demoButtons = $$('.seg [data-edition]');
  let edition = 'c';
  let demoRun = 0;

  function renderDemo(entry, typed, outputLines) {
    const command = withEdition(edition, entry.command);
    const shown = command.slice(0, typed);
    const out = entry.output.split('\n').slice(0, outputLines).map((line) => esc(line)).join('\n');
    const caret = outputLines === 0 ? '<span class="caret"></span>' : '';
    demo.innerHTML = `<span class="p">$</span> ${esc(shown)}${caret}${out ? `\n${out}` : ''}`;
  }

  async function runDemo() {
    if (!demo || !DATA.demos.length) return;
    const run = ++demoRun;
    const alive = () => run === demoRun;
    if (reduceMotion) {
      const entry = DATA.demos[0];
      renderDemo(entry, Infinity, Infinity);
      return;
    }
    let index = 0;
    while (alive()) {
      if (current !== 'start' || document.hidden) { await sleep(400); continue; }
      const entry = DATA.demos[index % DATA.demos.length];
      const command = withEdition(edition, entry.command);
      for (let typed = 0; typed <= command.length && alive(); typed += 1) {
        renderDemo(entry, typed, 0);
        await sleep(28 + Math.random() * 40);
      }
      if (!alive()) return;
      await sleep(260);
      const lines = entry.output.split('\n').length;
      for (let shown = 1; shown <= lines && alive(); shown += 1) {
        renderDemo(entry, Infinity, shown);
        await sleep(55);
      }
      if (!alive()) return;
      await sleep(2600);
      index += 1;
    }
  }

  demoButtons.forEach((button) => {
    button.addEventListener('click', () => {
      edition = button.dataset.edition;
      demoButtons.forEach((other) => other.setAttribute('aria-pressed', String(other === button)));
      runDemo();
    });
  });

  // ---------- tool explorer ----------

  const list = $('#tool-list');
  const detail = $('#tool-detail');
  const search = $('#tool-search');
  const catBox = $('#tool-cats');
  const categoryOf = {};
  DATA.categories.forEach((cat) => cat.tools.forEach((name) => { categoryOf[name] = cat; }));
  const order = DATA.categories.flatMap((cat) => cat.tools);
  let activeCat = 'all';
  let selected = order[0] || '';

  function highlight(text, query) {
    if (!query) return esc(text);
    const at = text.toLowerCase().indexOf(query);
    if (at < 0) return esc(text);
    return `${esc(text.slice(0, at))}<mark>${esc(text.slice(at, at + query.length))}</mark>${esc(text.slice(at + query.length))}`;
  }

  function matches(name, query) {
    if (activeCat !== 'all' && (!categoryOf[name] || categoryOf[name].id !== activeCat)) return false;
    if (!query) return true;
    const tool = DATA.tools[name];
    return name.includes(query) || tool.about.toLowerCase().includes(query) || tool.usage.join(' ').toLowerCase().includes(query);
  }

  function renderList() {
    if (!list) return;
    const query = (search ? search.value : '').trim().toLowerCase();
    const names = order.filter((name) => matches(name, query));
    if (!names.length) {
      list.innerHTML = `<li class="empty">No tool matches “${esc(query)}”.</li>`;
      return;
    }
    list.innerHTML = names.map((name) => {
      const tool = DATA.tools[name];
      const cat = categoryOf[name];
      return `<li><button type="button" data-tool="${esc(name)}" aria-current="${name === selected}">`
        + `<span class="tn">${highlight(name, query)}</span><span class="tc">${esc(cat ? cat.id : '')}</span>`
        + `<span class="ts">${esc(tool.summary)}</span></button></li>`;
    }).join('');
  }

  function renderCats() {
    if (!catBox) return;
    const all = [{ id: 'all', title: 'All tools', tools: order }].concat(DATA.categories);
    catBox.innerHTML = all.map((cat) => `<button type="button" class="chip" data-cat="${esc(cat.id)}" aria-pressed="${cat.id === activeCat}" title="${esc(cat.title)}">${esc(cat.id)}<span class="n">${cat.tools.length}</span></button>`).join('');
  }

  function renderDetail(name) {
    const tool = DATA.tools[name];
    if (!detail || !tool) return;
    const cat = categoryOf[name];
    const usage = tool.usage.map((line, i) => `<span class="usage">${i === 0 ? 'usage: ' : '       '}${esc(line)}</span>`).join('\n');
    const runs = Object.keys(EDITION_PATH).map((ed) => {
      const command = `${EDITION_PATH[ed](name)} --help`;
      return `<li><span class="ed">${ed}</span><code>${esc(command)}</code><button type="button" class="copy" data-text="${esc(command)}" aria-label="Copy the ${ed} command">copy</button></li>`;
    }).join('');
    detail.innerHTML = `
      <div class="tool-head"><h3>${esc(name)}</h3>${cat ? `<span class="badge cat">${esc(cat.title.toLowerCase())}</span>` : ''}<span class="badge">${esc(tool.platform)}</span></div>
      <p class="tool-summary">${esc(tool.summary)}</p>
      <pre class="block help"><code><span class="p">$</span> ${esc(name)} --help
${usage}

<span class="about">${esc(tool.about)}</span></code></pre>
      <p class="subhead"># run it in any edition</p>
      <ul class="run">${runs}</ul>`;
    $$('.copy[data-text]', detail).forEach((button) => button.addEventListener('click', () => copyText(button, button.dataset.text)));
    if (!reduceMotion) {
      detail.animate([{ opacity: 0, transform: 'translateY(6px)' }, { opacity: 1, transform: 'none' }], { duration: 220, easing: 'ease-out' });
    }
  }

  function selectTool(name, { updateHash = true } = {}) {
    if (!DATA.tools[name]) return;
    selected = name;
    $$('button[data-tool]', list).forEach((button) => button.setAttribute('aria-current', String(button.dataset.tool === name)));
    renderDetail(name);
    if (updateHash && window.history && window.history.replaceState) {
      try {
        window.history.replaceState(null, '', `#tools/${encodeURIComponent(name)}`);
      } catch {
        // Some file:// contexts refuse history updates; the selection still works.
      }
    }
  }

  if (list && detail && order.length) {
    renderCats();
    renderList();
    renderDetail(selected);
    list.addEventListener('click', (event) => {
      const button = event.target.closest('button[data-tool]');
      if (button) selectTool(button.dataset.tool);
    });
    list.addEventListener('keydown', (event) => {
      if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
      const buttons = $$('button[data-tool]', list);
      const at = buttons.indexOf(document.activeElement);
      if (at < 0) return;
      event.preventDefault();
      const next = buttons[Math.max(0, Math.min(buttons.length - 1, at + (event.key === 'ArrowDown' ? 1 : -1)))];
      next.focus();
      selectTool(next.dataset.tool);
    });
    catBox.addEventListener('click', (event) => {
      const chip = event.target.closest('[data-cat]');
      if (!chip) return;
      activeCat = chip.dataset.cat;
      renderCats();
      renderList();
    });
    search.addEventListener('input', renderList);
    search.addEventListener('keydown', (event) => {
      if (event.key === 'Enter') {
        const first = $('button[data-tool]', list);
        if (first) { selectTool(first.dataset.tool); first.focus(); }
      }
    });
  }

  // ---------- quantum: probability bars and memory budget ----------

  const bars = $('#qsim-bars');
  const qsimDemo = DATA.demos.find((entry) => entry.command.startsWith('qsim '));
  if (bars && qsimDemo) {
    const rows = qsimDemo.output.split('\n').filter((line) => /^[01]+ [0-9.]+$/.test(line)).map((line) => line.split(' '));
    bars.innerHTML = rows.map(([state, p]) => `<div class="bar"><span class="k">|${esc(state)}⟩</span><span class="t"><span class="f" data-p="${Number(p)}"></span></span><span class="v">${Number(p).toFixed(3)}</span></div>`).join('');
    const fill = () => $$('.f', bars).forEach((bar) => { bar.style.width = `${Number(bar.dataset.p) * 100}%`; });
    const empty = () => $$('.f', bars).forEach((bar) => { bar.style.width = '0'; });
    document.addEventListener('pydev:tab', (event) => {
      if (event.detail === 'qasm') { empty(); window.setTimeout(fill, reduceMotion ? 0 : 280); }
    });
    if (current === 'qasm' || !document.documentElement.classList.contains('js')) fill();
  }

  const slider = $('#qubits');
  if (slider && typeof BigInt === 'function') {
    const out = $('#qubits-out');
    const big = $('#budget-value');
    const line = $('#budget-line code');
    const units = ['bytes', 'KiB', 'MiB', 'GiB', 'TiB', 'PiB', 'EiB'];
    const human = (bytes) => {
      let value = Number(bytes);
      let unit = 0;
      while (value >= 1024 && unit < units.length - 1) { value /= 1024; unit += 1; }
      return `${Number.isInteger(value) ? value : value.toFixed(1)} ${units[unit]}`;
    };
    const update = () => {
      const qubits = Number(slider.value);
      const amplitudes = 1n << BigInt(qubits);
      const bytes = amplitudes * 16n;
      const gib = (Number(bytes) / 1073741824).toFixed(9);
      out.textContent = String(qubits);
      big.textContent = human(bytes);
      line.innerHTML = `<span class="p">$</span> qbudget ${qubits}\nqubits=${qubits} amplitudes=${amplitudes} statevector_bytes=${bytes} GiB=${gib}`;
    };
    slider.addEventListener('input', update);
    update();
  }

  // ---------- level progress (the XP bar in the status line) ----------

  function updateProgress() {
    const bar = $('#sl-xp');
    if (!bar) return;
    const index = panelIds.indexOf(current);
    bar.style.width = `${Math.round(((index + 1) / panelIds.length) * 100)}%`;
  }

  // ---------- colour skins ----------

  const SKINS = ['amber', 'synth', 'matrix', 'arctic', 'ember'];
  const skinButtons = $$('.skins [data-skin]');

  function setSkin(skin, { save = true } = {}) {
    if (!SKINS.includes(skin)) skin = 'amber';
    document.documentElement.dataset.skin = skin;
    skinButtons.forEach((button) => button.setAttribute('aria-pressed', String(button.dataset.skin === skin)));
    if (save) {
      try { window.localStorage.setItem('pydev-skin', skin); } catch { /* private mode */ }
    }
    document.dispatchEvent(new CustomEvent('pydev:skin', { detail: skin }));
  }

  skinButtons.forEach((button) => button.addEventListener('click', () => setSkin(button.dataset.skin)));
  setSkin(document.documentElement.dataset.skin, { save: false });

  // ---------- start ----------

  route();
  runDemo();
})();
