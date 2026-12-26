// The light or dark switch, links to the project on GitHub, and the download button.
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
    const sys = await system();
    if (!sys) return;
    try {
      const reply = await fetch('https://api.github.com/repos/jparkerweb/paralign/releases/latest', { headers: { Accept: 'application/vnd.github+json' } });
      if (!reply.ok) return;
      const release = await reply.json();
      const asset = (release.assets || []).find((a) => a.name.endsWith(ENDINGS[sys]));
      if (!asset) return;
      const version = String(release.tag_name || '').replace(/^v/, '');
      button.href = asset.browser_download_url;
      button.textContent = 'Download for ' + NAMES[sys];
      picked.textContent = `Paralign ${version} for ${NAMES[sys]}. Other systems are under Get Paralign below.`;
    } catch (e) { /* offline or no release yet: the button keeps the releases page */ }
  }
  download();
})();
