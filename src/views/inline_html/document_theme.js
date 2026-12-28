// A manual switch lasts until Grove's appearance changes. Do not reset
// the reader's choice on reduced-motion updates or repeated renders.
(theme => {
    const root = document.documentElement;
    if (!document.querySelector('meta[name="grove-document-layout"][content="shared"], html[data-grove-document-layout="shared"], header[data-document-kind]')
        || root.dataset.groveAppearance === theme) return;
    root.dataset.groveAppearance = theme;
    root.dataset.theme = theme;
    // Saved documents embed their original runtime, which updates this
    // label on clicks only. Avoid clicking it or writing to localStorage.
    const toggle = document.querySelector('.document-tools .theme-toggle');
    if (!toggle) return;
    const dark = theme === 'dark';
    toggle.setAttribute('aria-pressed', String(dark));
    toggle.setAttribute('aria-label', dark ? 'Switch to light theme' : 'Switch to dark theme');
    toggle.textContent = dark ? 'Light mode' : 'Dark mode';
})
