// The light or dark switch, links to the project on GitHub, the download button, and the tabs.
(() => {
  'use strict';

  const PROJECT = 'https://github.com/jparkerweb/paralign';
  const root = document.documentElement;

  document.querySelectorAll('[data-repo]').forEach((a) => { a.href = PROJECT + a.dataset.repo; });

  // ---- light or dark -------------------------------------------------------
  const mode = document.getElementById('mode');
  function show(dark) {
    if (dark) root.dataset.theme = 'dark'; else delete root.dataset.theme;
    mode.textContent = dark ? 'Light' : 'Dark';
    mode.setAttribute('aria-label', dark ? 'Switch to light colours' : 'Switch to dark colours');
  }
  show(root.dataset.theme === 'dark');
  mode.addEventListener('click', () => {
    const dark = root.dataset.theme !== 'dark';
    show(dark);
    try { localStorage.setItem('paralign-theme', dark ? 'dark' : 'light'); } catch (e) { /* private window */ }
  });
  // ---- the download button ---------------------------------------------------
  // Every Mac browser's user agent says "Intel", so only userAgentData's architecture can name an Intel Mac.
  const ENDINGS = { windows: '-windows-x64-setup.exe', 'mac-arm': '-macos-arm64.tar.gz', 'mac-intel': '-macos-x64.tar.gz', linux: '-linux-x64.tar.gz' };
  const NAMES = { windows: 'Windows', 'mac-arm': 'Mac (Apple silicon)', 'mac-intel': 'Mac (Intel)', linux: 'Linux' };

  async function system() {
    const ua = navigator.userAgentData;
    const text = ((ua && ua.platform) || navigator.userAgent || '').toLowerCase();
    if (text.includes('win')) return 'windows';
    if (text.includes('mac')) {
      try {
        const hints = ua && await ua.getHighEntropyValues(['architecture']);
        if (hints && hints.architecture === 'x86') return 'mac-intel';
      } catch (e) { /* no hints: assume Apple silicon */ }
      return 'mac-arm';
    }
    if (text.includes('linux') && !text.includes('android')) return 'linux';
    return '';
  }

  async function download() {
    const button = document.getElementById('download');
    const picked = document.getElementById('picked');
    // iPhones and iPads say "like Mac OS X", but there is no file for them.
    if (/iphone|ipad|ipod/i.test(navigator.userAgent)) return;
    const sys = await system();
    if (!sys) return;
    const block = document.getElementById('download-block');
    function say(state, note, label, href) {
      block.dataset.download = state;
      picked.textContent = note;
      if (label) button.textContent = label;
      if (href) button.href = href;
    }
    const none = () => say('none', 'No release is out yet. You can build Paralign from its code in three commands.', 'See the build steps', '#get');
    const failed = () => say('failed', "Couldn't reach GitHub to find the newest version. Open the releases page and pick the file for your computer.", 'Open the releases page');

    say('finding', 'Finding the newest version for your computer…');
    try {
      const reply = await fetch('https://api.github.com/repos/jparkerweb/paralign/releases/latest', { headers: { Accept: 'application/vnd.github+json' } });
      if (reply.status === 404) return none();
      if (!reply.ok) return failed();
      const release = await reply.json();
      const asset = (release.assets || []).find((a) => a.name.endsWith(ENDINGS[sys]));
      if (!asset) return none();
      const version = String(release.tag_name || '').replace(/^v/, '');
      say('ready', `Paralign ${version} for ${NAMES[sys]}. Other systems are under Get Paralign below.`, 'Download for ' + NAMES[sys], asset.browser_download_url);
    } catch (e) { failed(); }
  }
  download();

  // ---- the tabs --------------------------------------------------------------
  // The page arrives with all six screens stacked. If anything here fails, it stays that way.
  function tabs() {
    const box = document.getElementById('features');
    const screens = [...box.querySelectorAll('.screen')];
    const row = document.createElement('div');
    row.setAttribute('role', 'tablist');
    row.setAttribute('aria-label', 'Screens');
    const buttons = screens.map((screen) => {
      const tab = document.createElement('button');
      tab.type = 'button';
      tab.id = 'tab-' + screen.id;
      tab.textContent = screen.querySelector('h2').textContent;
      tab.setAttribute('role', 'tab');
      tab.setAttribute('aria-controls', screen.id);
      tab.addEventListener('click', () => choose(screen.id));
      row.append(tab);
      return tab;
    });

    function select(id) {
      screens.forEach((screen, i) => {
        const on = screen.id === id;
        buttons[i].setAttribute('aria-selected', String(on));
        buttons[i].tabIndex = on ? 0 : -1;
        screen.hidden = !on;
        if (!on) return;
        reveal(buttons[i]);
        const picture = screen.querySelector('img[data-src]');
        if (picture) {
          picture.src = picture.dataset.src;
          picture.removeAttribute('data-src');
        }
      });
    }

    // Scrolls the row only, never the page.
    function reveal(tab) {
      const left = tab.offsetLeft - row.offsetLeft;
      if (left < row.scrollLeft) row.scrollLeft = left;
      else if (left + tab.offsetWidth > row.scrollLeft + row.clientWidth) row.scrollLeft = left + tab.offsetWidth - row.clientWidth;
    }

    function choose(id) {
      select(id);
      history.replaceState(null, '', '#' + id);
    }

    // The screen the address names, or nothing for any other address.
    function named() {
      const id = location.hash.slice(1);
      return screens.some((screen) => screen.id === id) ? id : '';
    }

    row.addEventListener('keydown', (e) => {
      if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
      const now = buttons.indexOf(e.target);
      const last = buttons.length - 1;
      const next = { ArrowLeft: now ? now - 1 : last, ArrowRight: now === last ? 0 : now + 1, Home: 0, End: last }[e.key];
      if (now < 0 || next === undefined) return;
      e.preventDefault();
      choose(screens[next].id);
      buttons[next].focus();
    });

    window.addEventListener('hashchange', () => {
      const id = named();
      if (!id) return;
      select(id);
      box.scrollIntoView();
    });

    screens.forEach((screen, i) => {
      screen.setAttribute('role', 'tabpanel');
      screen.setAttribute('aria-labelledby', buttons[i].id);
      screen.tabIndex = 0;
    });
    box.prepend(row);
    select(named() || 'folders');
    root.dataset.tabs = 'on';
    // Again now that the row has its look, so a tab off its edge on a phone shows.
    reveal(buttons.find((tab) => tab.tabIndex === 0));
    // Straight there: a smooth scroll can stop part way while the page is still loading.
    if (named()) box.scrollIntoView({ behavior: 'instant' });
  }
  tabs();
})();
