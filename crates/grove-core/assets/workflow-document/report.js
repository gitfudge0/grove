// Normalize ordinary authored report content to the shared document structure.
(() => {
    const body = document.body;
    let header = body.querySelector(':scope > header');
    if (!header) {
        header = document.createElement('header');
        body.prepend(header);
    }
    header.dataset.documentKind ||= 'Report';
    if (!header.querySelector('h1')) {
        const title = body.querySelector('h1') || document.createElement('h1');
        if (!title.textContent.trim()) title.textContent = document.title || 'Report';
        header.prepend(title);
    }
    let main = body.querySelector(':scope > main');
    if (!main) {
        main = document.createElement('main');
        for (const node of [...body.childNodes]) {
            if (node !== header && !['SCRIPT', 'STYLE'].includes(node.nodeName)) main.append(node);
        }
        body.append(main);
    }
    let section = null;
    for (const node of [...main.childNodes]) {
        if (node.nodeName === 'SECTION') { section = null; continue; }
        if (['SCRIPT', 'STYLE'].includes(node.nodeName)) continue;
        if (!section && node.nodeType === Node.TEXT_NODE && !node.textContent.trim()) continue;
        if (node.nodeName === 'H2' || !section) {
            section = document.createElement('section');
            main.insertBefore(section, node);
        }
        section.append(node);
    }
})();
