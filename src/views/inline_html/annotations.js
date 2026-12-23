// Only a native confirmation can send these untrusted drafts.
(() => {
  "use strict";
  const catalog = {
    "message-circle":
      '<path d="M13.5 7.5a5.5 5.5 0 0 1-7.9 5l-3.1 1 1-3.1a5.5 5.5 0 1 1 10-2.9Z"/>',
    zen: '<path d="M5 2.5H2.5V5M11 2.5h2.5V5M5 13.5H2.5V11M11 13.5h2.5V11"/>',
    eye: '<path d="M1.5 8s2.5-4.5 6.5-4.5S14.5 8 14.5 8s-2.5 4.5-6.5 4.5S1.5 8 1.5 8Z"/><circle cx="8" cy="8" r="2"/>',
    close: '<path d="M4 4l8 8M12 4l-8 8"/>',
    plus: '<path d="M8 3v10M3 8h10"/>',
    edit: '<path d="M11.5 2.5l2 2L6 12l-2.5.5L4 10z"/>',
    trash:
      '<path d="M3 4.5h10M6 4.5V3a1 1 0 0 1 1-1h2a1 1 0 0 1 1 1v1.5M4.5 4.5l.5 8a1 1 0 0 0 1 .9h4a1 1 0 0 0 1-.9l.5-8"/>',
    check: '<path d="M3 8l4 4 6-7"/>',
    restore:
      '<path d="M3.2 8a4.8 4.8 0 1 0 1.5-3.5"/><path d="M2.6 2.6v3.1h3.1"/>',
    grid: '<g><rect x="2" y="2" width="5" height="5" rx="1"/><rect x="9" y="2" width="5" height="5" rx="1"/><rect x="2" y="9" width="5" height="5" rx="1"/><rect x="9" y="9" width="5" height="5" rx="1"/></g>',
    "rail-tree":
      '<path d="M4 2.5v9.5"/><path d="M4 6h4M4 11h4"/><path d="M10.5 6h3M10.5 11h3"/>',
    "arrow-left": '<path d="M13 8H3M7 4 3 8l4 4"/>',
    send: '<path d="m2 7 12-5-5 12-2-5-5-2zm5 2 7-7"/>',
    "collapse-right": '<path d="M6 4l4 4-4 4"/><path d="M13 3v10"/>',
    "panel-right":
      '<rect x="2" y="2.5" width="12" height="11" rx="1"/><path d="M10 2.5v11"/>',
    "status-success": '<circle cx="8" cy="8" r="6"/><path d="m5 8 2 2 4-4"/>',
    "status-failed":
      '<circle cx="8" cy="8" r="6"/><path d="m5.5 5.5 5 5m0-5-5 5"/>',
  };
  const page = document.body,
    host = document.createElement("div"),
    root = host.attachShadow({ mode: "closed" });
  host.style.cssText =
    "all:initial!important;position:fixed!important;inset:0!important;pointer-events:none!important;z-index:2147483647!important";
  const style = document.createElement("style"),
    layout = document.createElement("style");
  style.textContent = window.__groveAnnotationCSS;
  document.head.append(layout);
  const overlay = document.createElement("div");
  overlay.id = "annotations";
  overlay.innerHTML =
    '<div id="picker"></div><div id="ink"></div><div id="pins"></div><div id="hoverBox" hidden><span></span></div><div id="rubber" hidden></div><div id="quick" hidden></div><aside id="side" aria-label="Draft comments"></aside><span id="speak" class="sr" role="status"></span>';
  root.append(style, overlay);
  document.documentElement.append(host);
  const $ = (id) => root.getElementById(id),
    side = $("side"),
    scene = overlay;
  const general = { kind: "whole", key: "whole", name: "Whole artifact" };
  let view = "preview",
    mode = "select",
    panel = true,
    active = null,
    showMarks = true,
    editing = null,
    threads = [],
    sentOverall = [],
    unfinished = [],
    deleted = null,
    status = "",
    locked = false,
    seq = 0,
    noteID = 0,
    selectedRange = null,
    boxStart = null,
    pointerStart = null,
    consumeClick = false,
    hovered = null;
  const previous = window.__groveTakeResponse;
  let pending = null,
    counts = null,
    parts = [];
  window.__groveTakeResponse = () => {
    if (parts.length) return parts.shift();
    if (pending && !counts) {
      const p = pending;
      pending = null;
      return p;
    }
    if (counts) {
      const p = counts;
      counts = null;
      return p;
    }
    return previous?.() ?? null;
  };
  const getAll = (sel, root = overlay) =>
    Array.from(root.querySelectorAll(sel));
  const esc = (s) =>
    String(s ?? "").replace(
      /[&<>"']/g,
      (c) =>
        ({
          "&": "&amp;",
          "<": "&lt;",
          ">": "&gt;",
          '"': "&quot;",
          "'": "&#39;",
        }[c])
    );
  const glyph = (name, extra = "") =>
    '<svg class="sym ' +
    extra +
    '" aria-hidden="true" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round">' +
    catalog[name] +
    "</svg>";
  const btn = (cmd, icon, label = "", cls = "", attrs = "") =>
    '<button type="button" class="btn ' +
    cls +
    '" data-do="' +
    cmd +
    '" ' +
    attrs +
    ">" +
    glyph(icon) +
    (label ? "<span>" + esc(label) + "</span>" : "") +
    "</button>";
  const small = (cmd, icon, desc, cl = "", attrs = "") =>
    btn(
      cmd,
      icon,
      "",
      "sq " + cl,
      'title="' + esc(desc) + '" aria-label="' + esc(desc) + '" ' + attrs
    );
  const one = (cmd) =>
    getAll('[data-do="' + cmd + '"]').find((b) => !b.closest("[hidden]"));
  const focusAt = (el, scroll = false) => {
    if (!el) return;
    el.focus({ preventScroll: true });
    if (scroll) reveal(el);
  };
  const speak = (msg) => {
    $("speak").textContent = msg;
  };
  const reveal = (el, align = "nearest") => {
    if (!el) return;
    const r = el.getBoundingClientRect(),
      m = window.innerHeight - 68;
    if (r.top < 8 || r.bottom > m || align === "center")
      el.scrollIntoView({
        block: r.height > m ? "start" : "center",
        inline: "nearest",
        behavior: "instant",
      });
  };
  const formatN = (n, s) => n + " " + s + (n === 1 ? "" : "s");
  const total = () => threads.reduce((n, t) => n + t.notes.length, 0);
  const unsent = () =>
    threads.reduce((sum, t) => sum + t.notes.filter((n) => !n.sent).length, 0);
  const countText = () =>
    formatN(unsent(), "new comment") +
    " · " +
    formatN(total() - unsent(), "sent");
  const findThread = (anchor) =>
    threads.find((t) => t.anchor.key === anchor.key);
  const byNum = (n) => threads.find((t) => t.no === Number(n));
  const nextNote = (text) => ({ id: ++noteID, text });
  const append = (anchor, text) => {
    let t = findThread(anchor);
    if (!t) {
      t = { no: ++seq, anchor, notes: [] };
      threads.push(t);
    }
    t.notes.push(nextNote(text));
    return t;
  };
  function showThreads(num, focus = true) {
    preserveEdit();
    cancelPick();
    panel = true;
    showMarks = true;
    view = "comment";
    mode = "select";
    active = num || null;
    render();
    const target = one(num ? "jump-" + num : "collapse");
    if (target) {
      if (num) scrollItem(num);
      if (focus) focusAt(target, true);
    }
  }
  function scrollItem(num) {
    const row = $("thread-" + num),
      stream = side.querySelector(".stream");
    if (!row || !stream) return;
    const r = row.getBoundingClientRect(),
      s = stream.getBoundingClientRect();
    if (r.top < s.top || r.bottom > s.bottom)
      stream.scrollTop += r.top - s.top - 6;
  }
  function cancelPick() {
    pointerStart = null;
    boxStart = null;
    consumeClick = false;
    selectedRange = null;
    hovered = null;
    $("rubber").hidden = true;
    $("quick").hidden = true;
    $("hoverBox").hidden = true;
    const sel = window.getSelection();
    if (sel && sel.anchorNode && page.contains(sel.anchorNode))
      sel.removeAllRanges();
  }

  const identities = new WeakMap();
  let serial = 0;
  function keyFor(el) {
    if (!identities.has(el)) identities.set(el, ++serial);
    return identities.get(el);
  }
  function targetOf(node) {
    const el = node?.nodeType === 1 ? node : node?.parentElement;
    if (
      !el ||
      !page.contains(el) ||
      el === page ||
      el.closest("script,style,noscript")
    )
      return null;
    return (
      el.closest('button,a,input,textarea,select,[role="button"],svg') || el
    );
  }
  function parentOf(el) {
    return targetOf(el.parentElement);
  }
  function naming(el) {
    if (!el || el === page) return "Artifact";
    const label =
      el.getAttribute("data-name") ||
      el.getAttribute("aria-label") ||
      el.getAttribute("alt") ||
      el.getAttribute("title");
    if (label?.trim()) return label.trim().slice(0, 100);
    const name = el.innerText?.trim().replace(/\s+/g, " ");
    return name && name.length < 65
      ? name + (el.localName === "button" ? " button" : "")
      : el.id || el.getAttribute("role") || el.localName;
  }
  function component(el) {
    return {
      kind: "component",
      key: "c/" + keyFor(el),
      el,
      name: naming(el),
      place: naming(parentOf(el)),
      path: pathFor(el),
    };
  }
  function pathFor(el) {
    const parts = [];
    for (; el && el !== page; el = el.parentElement) {
      if (el.id) {
        parts.unshift("#" + CSS.escape(el.id));
        break;
      }
      let n = 1;
      for (let p = el.previousElementSibling; p; p = p.previousElementSibling)
        n++;
      parts.unshift(el.localName + ":nth-child(" + n + ")");
    }
    return parts.join(" > ");
  }
  function quoteFor(range) {
    if (
      !range ||
      range.collapsed ||
      !page.contains(range.commonAncestorContainer)
    )
      return null;
    const raw = range.toString(),
      text = raw.replace(/\s+/g, " ").trim();
    if (!text) return null;
    const el = targetOf(range.commonAncestorContainer) || page;
    const prefix = document.createRange();
    prefix.selectNodeContents(el);
    prefix.setEnd(range.startContainer, range.startOffset);
    const start = prefix.toString().length;

    return {
      el,
      path: pathFor(el),
      key: "q/" + keyFor(el) + "/" + start + "/" + raw.length + "/" + text,
      kind: "text",
      name: "“" + text + "”",
      text,
      raw,
      start,
      place: naming(el),
      range: range.cloneRange(),
    };
  }
  function selectedQuote() {
    const selection = window.getSelection();
    if (!selection || selection.rangeCount === 0 || selection.isCollapsed)
      return null;
    return quoteFor(selection.getRangeAt(0));
  }
  const clamp = (n, lo, hi) => Math.max(lo, Math.min(n, hi));
  function at(el, r) {
    el.style.left = r.x + "px";
    el.style.top = r.y + "px";
    el.style.width = r.w + "px";
    el.style.height = r.h + "px";
  }
  function anchorRects(a) {
    const s = scene.getBoundingClientRect(),
      el = a.el;
    if (!el?.isConnected || el.getClientRects().length === 0) return [];
    const r = el.getBoundingClientRect();
    if (a.kind === "text")
      return el.contains(a.range.commonAncestorContainer) &&
        a.range.toString() === a.raw
        ? Array.from(a.range.getClientRects())
            .filter((r) => r.width && r.height)
            .map((r) => ({ x: r.x, y: r.y, w: r.width, h: r.height }))
        : [];
    if (a.kind === "area") {
      return [
        {
          x: r.left - s.left + a.frac.x * r.width,
          y: r.top - s.top + a.frac.y * r.height,
          w: a.frac.w * r.width,
          h: a.frac.h * r.height,
        },
      ];
    }
    if (
      a.kind === "whole" ||
      r.bottom <= 0 ||
      r.top >= innerHeight ||
      r.right <= 0 ||
      r.left >= innerWidth
    )
      return [];
    const gutter = 4,
      x = Math.max(2, r.left - s.left - gutter),
      y = Math.max(2, r.top - s.top - gutter);
    return [
      {
        x,
        y,
        w: Math.min(s.width - x - 2, r.right - s.left + gutter - x),
        h: Math.min(s.height - y - 2, r.bottom - s.top + gutter - y),
      },
    ];
  }
  function currentAnchor() {
    return editing?.anchor || byNum(active)?.anchor;
  }
  function pinLocation(rect, used, occupied) {
    const w = $("picker").clientWidth,
      h = scene.clientHeight;
    const right = clamp(rect.x + rect.w - 6, 3, w - 32),
      left = clamp(rect.x - 22, 3, w - 32),
      above = clamp(rect.y - 22, 41, h - 32),
      below = clamp(rect.y + rect.h - 4, 41, h - 32);
    const outside = clamp(rect.x + rect.w + 2, 3, w - 32);
    const candidates = [
      [right, above],
      [outside, above],
      [outside, clamp(rect.y - 14, 41, h - 32)],
      [left, above],
      [right, below],
      [left, below],
      [w - 32, above],
      [3, above],
    ];
    for (let n = 1; n < Math.ceil(w / 32); n++) {
      candidates.push(
        [clamp(right - n * 32, 3, w - 32), above],
        [clamp(right + n * 32, 3, w - 32), above]
      );
    }
    for (let y = 42; y < h - 28; y += 32) candidates.push([w - 32, y], [4, y]);
    const clear = ([x, y]) =>
      used.every(([u, v]) => Math.abs(x - u) > 30 || Math.abs(y - v) > 30);
    const uncovered = ([x, y]) =>
      occupied.every(
        ([l, t, r, b]) => x + 27 <= l || x + 2 >= r || y + 27 <= t || y + 2 >= b
      );
    let coord =
      candidates.find((pos) => clear(pos) && uncovered(pos)) ||
      candidates.find(clear);
    if (!coord) return null;
    used.push(coord);
    return coord;
  }
  function paint() {
    if (view !== "comment") return;
    let used = [],
      occupied = [],
      found = new Set(),
      markHTML = document.createDocumentFragment(),
      current = currentAnchor();
    const display = showMarks ? threads.slice() : [];
    if (current && !display.some((t) => t.anchor.key === current.key))
      display.push({ anchor: current, no: 0, notes: [] });
    for (const t of display) {
      const a = t.anchor,
        on = a.key === current?.key,
        rects = anchorRects(a);
      if (!rects.length) continue;
      if (a.kind === "text")
        for (const b of rects) occupied.push([b.x, b.y, b.x + b.w, b.y + b.h]);
      for (const rect of rects) {
        const el = document.createElement("div");
        el.className =
          "mark " +
          (a.kind === "area" ? "area" : a.kind === "text" ? "words" : "block") +
          (on ? " chosen" : "");
        at(el, rect);
        markHTML.appendChild(el);
      }
      if (!t.no || !showMarks) continue;
      const visible = rects.find(
        (b) =>
          b.y + b.h >= 40 &&
          b.y < innerHeight &&
          b.x + b.w >= 0 &&
          b.x < innerWidth
      );
      if (!visible) continue;
      const pos = pinLocation(visible, used, occupied);
      if (!pos) continue;
      found.add(t.no);
      let pin = $("pin-" + t.no);
      if (!pin) {
        pin = document.createElement("button");
        pin.id = "pin-" + t.no;
        pin.dataset.do = "pin-" + t.no;
        pin.type = "button";
        pin.textContent = t.no;
        $("pins").appendChild(pin);
      }
      pin.className = "pin" + (on ? " active" : "");
      pin.setAttribute("aria-pressed", String(on));
      const caption =
        "Pin " +
        t.no +
        " · " +
        a.name +
        " · " +
        formatN(t.notes.length, "comment");
      pin.setAttribute("aria-label", caption);
      pin.title = caption;
      pin.style.left = pos[0] + "px";
      pin.style.top = pos[1] + "px";
    }
    getAll(".pin", $("pins")).forEach((p) => {
      if (!found.has(Number(p.textContent))) p.remove();
    });
    $("ink").replaceChildren(markHTML);
    if (hovered) hover(hovered);
  }
  function hover(el) {
    const box = $("hoverBox");
    if (
      !el ||
      view !== "comment" ||
      mode !== "select" ||
      pointerStart ||
      !page.contains(el) ||
      (currentAnchor()?.el === el && currentAnchor()?.kind === "component")
    ) {
      box.hidden = true;
      hovered = null;
      return;
    }
    hovered = el;
    const rect = anchorRects(component(el))[0];
    if (!rect) {
      box.hidden = true;
      return;
    }
    box.hidden = false;
    at(box, rect);
    box.classList.toggle("inside", rect.y < 65);
    box.classList.toggle("toLeft", rect.x + 165 > scene.clientWidth);
    box.firstElementChild.textContent = naming(el);
  }
  function quickQuote(a) {
    const q = $("quick");
    selectedRange = a;
    if (!a || !["preview", "comment"].includes(view)) {
      q.hidden = true;
      return;
    }
    const r = anchorRects(a).at(-1);
    if (!r) {
      q.hidden = true;
      return;
    }
    if (!q.childNodes.length)
      q.innerHTML = btn("quick", "message-circle", "Comment", "primary");
    q.hidden = false;
    q.style.left =
      clamp(
        r.x + r.w / 2 - q.offsetWidth / 2,
        4,
        scene.clientWidth - q.offsetWidth - 4
      ) + "px";
    q.style.top =
      (r.y + r.h + q.offsetHeight + 6 < scene.clientHeight
        ? r.y + r.h + 5
        : Math.max(2, r.y - q.offsetHeight - 6)) + "px";
    hover(null);
  }

  function mapLayout() {
    // Use layout geometry only. Never copy page markup, images or form values.
    const boxes = [];
    for (const node of page.querySelectorAll(
      "h1,h2,h3,p,button,img,svg,canvas,[role=heading],[role=img]"
    )) {
      const b = node.getBoundingClientRect();
      if (b.width && b.height && b.bottom > 0 && b.top < innerHeight)
        boxes.push([b.x, b.y, b.width, b.height].map(Math.round));
      if (boxes.length >= 36) break;
    }
    return boxes;
  }
  function locationMap(a) {
    if (a.kind !== "area") return "";
    return (
      '<svg class="location-map" role="img" aria-label="Region in original viewport" viewBox="0 0 ' +
      a.sw +
      " " +
      a.sh +
      '"><rect width="100%" height="100%" fill="var(--surface)"/>' +
      (a.map || [])
        .map(
          ([x, y, w, h]) =>
            '<rect x="' +
            x +
            '" y="' +
            y +
            '" width="' +
            w +
            '" height="' +
            h +
            '" rx="5" fill="var(--muted)" opacity=".32"/>'
        )
        .join("") +
      '<rect x="' +
      a.x +
      '" y="' +
      a.y +
      '" width="' +
      a.w +
      '" height="' +
      a.h +
      '" stroke="var(--edge)" stroke-width="3%" fill="var(--marker)"/></svg>'
    );
  }
  function scopeLine(a) {
    if (a.kind === "whole") return "General feedback";
    if (a.kind === "text") return "Text · " + a.place;
    if (a.kind === "area") return "Area · " + a.w + " × " + a.h + " px";
    return "Component · " + a.place;
  }
  function reviewButton() {
    return btn(
      "review",
      "edit",
      "Review feedback",
      "primary",
      !unsent() || unfinished.length ? "disabled" : ""
    );
  }
  function noteActions(t, n, del = true) {
    return (
      '<div class="row">' +
      small(
        "edit-" + t.no + "-" + n.id,
        "edit",
        "Edit comment on " + t.anchor.name
      ) +
      (del
        ? small(
            "remove-" + t.no + "-" + n.id,
            "trash",
            "Delete comment on " + t.anchor.name
          )
        : "") +
      "</div>"
    );
  }
  function noteRow(t, n, editable = true) {
    return (
      '<div class="note" data-note="' +
      n.id +
      '"><div class="text">' +
      esc(n.text) +
      "</div>" +
      (n.sent
        ? '<span class="sent">Sent</span>'
        : editable
        ? noteActions(t, n)
        : "") +
      "</div>"
    );
  }
  function thread(t) {
    const a = t.anchor;
    const number = '<span class="tick" aria-hidden="true">' + t.no + "</span>";
    const title =
      '<span class="flex"><span class="line tmeta">' +
      esc(scopeLine(a)) +
      '</span><span class="target-name">' +
      esc(a.kind === "area" ? a.place : a.name) +
      "</span>" +
      "</span>" +
      locationMap(a);
    const titleRow =
      '<button type="button" class="jump" data-do="jump-' +
      t.no +
      '" aria-label="Go to target ' +
      t.no +
      ", " +
      esc(a.name) +
      '">' +
      number +
      title +
      "</button>";
    const stale =
      a.kind !== "whole" && !anchorRects(a).length
        ? '<div class="minor">Target is hidden in this view. Your original reference is saved.</div>'
        : "";
    return (
      '<div class="thread' +
      (active === t.no ? " focus" : "") +
      '" id="' +
      "thread-" +
      t.no +
      '"><div class="thread-top">' +
      titleRow +
      "</div>" +
      stale +
      t.notes.map((n) => noteRow(t, n)).join("") +
      '<div class="addmore">' +
      btn("add-" + t.no, "plus", "Add another") +
      "</div>" +
      "</div>"
    );
  }
  const draftKey = (e) => e.anchor.key + "_" + (e.noteId || "new");
  function preserveEdit() {
    if (!editing) return;
    const text = $("noteInput")?.value ?? editing.value;
    if (text.trim() && text !== editing.original) {
      const draft = { ...editing, value: text };
      unfinished = unfinished.filter((d) => draftKey(d) !== draftKey(draft));
      unfinished.push(draft);
    }
    editing = null;
  }
  function openEditor(anchor, noteId = 0, resume = null) {
    if (!anchor) return;
    if (editing) preserveEdit();
    cancelPick();
    panel = true;
    mode = "select";
    showMarks = true;
    view = "comment";
    status = "";
    const t = findThread(anchor),
      note = t?.notes.find((n) => n.id === Number(noteId));
    const expected = { anchor, noteId: note?.id || 0 },
      prior =
        resume || unfinished.find((e) => draftKey(e) === draftKey(expected));
    if (prior)
      unfinished = unfinished.filter((d) => draftKey(d) !== draftKey(prior));
    editing = prior || {
      anchor,
      noteId: note?.id || 0,
      original: note?.text || "",
      value: note?.text || "",
      source: anchor,
    };
    active = t?.no || null;
    render();
    focusAt($("noteInput"), true);
    speak((note ? "Edit comment on " : "Add a comment on ") + anchor.name);
  }
  function updateScope(id) {
    if (!editing || editing.noteId || !editing.parts?.[id]) return;
    editing.value = $("noteInput").value;
    editing.anchor = component(editing.parts[id]);
    active = findThread(editing.anchor)?.no || null;
    render();
    focusAt($("noteInput"), true);
  }
  function scopeControls(e) {
    if (e.noteId || e.source.kind !== "component") return "";
    let el = e.source.el,
      parts = [];
    while (el && parts.length < 3) {
      parts.unshift(el);
      el = parentOf(el);
    }
    e.parts = parts;
    if (parts.length < 2) return "";
    const tree = parts
      .map((item, level) => {
        const selected = item === e.anchor.el;
        return (
          '<button type="button" class="btn" data-do="scope-' +
          level +
          '" style="--level:' +
          level +
          '" aria-pressed="' +
          selected +
          '">' +
          glyph(level === parts.length - 1 ? "grid" : "rail-tree") +
          "<span>" +
          esc(naming(item)) +
          "</span>" +
          (selected ? glyph("check") : "") +
          "</button>"
        );
      })
      .join("");
    return (
      '<div class="target-preview"><div class="minor">Choose the component</div><div class="scopeTree" role="group" aria-label="Comment target">' +
      tree +
      "</div></div>"
    );
  }
  function describeTarget(e) {
    const a = e.anchor,
      choices = scopeControls(e);
    if (choices) return choices;
    if (a.kind === "area")
      return (
        '<div class="region-meta">' +
        locationMap(a) +
        '<div class="target-preview"><div class="minor">' +
        esc(scopeLine(a)) +
        '</div><div class="name">' +
        esc(a.place) +
        "</div></div></div>"
      );
    return (
      '<div class="target-preview"><div class="minor">' +
      esc(scopeLine(a)) +
      '</div><div class="name">' +
      esc(a.name) +
      "</div></div>"
    );
  }
  function editorMarkup() {
    const e = editing,
      a = e.anchor,
      t = findThread(a);
    const title = e.noteId
      ? "Edit comment"
      : t
      ? "Add another comment"
      : "New comment";
    const prev = t?.notes.filter((n) => n.id !== e.noteId) || [];

    return (
      '<div class="sidehead"><span class="title">' +
      title +
      "</span>" +
      small("dismiss", "close", "Close and keep draft") +
      "</div>" +
      '<div class="sidebody"><div class="stream"><div class="note-editor sheet-in">' +
      describeTarget(e) +
      '<label class="well"><span>Comment</span><textarea id="noteInput" aria-label="Comment" rows="2" maxlength="2400" placeholder="What should change?">' +
      esc(e.value) +
      "</textarea></label>" +
      '<div class="actions">' +
      btn("cancel", "close", "Cancel", "secondary") +
      btn(
        "save",
        "check",
        e.noteId ? "Save changes" : "Save comment",
        "primary",
        e.value.trim() ? "" : "disabled"
      ) +
      "</div>" +
      '<div class="helper">Saved comments stay here until you send.</div>' +
      (prev.length
        ? '<div class="existing"><div class="minor">Also on this target</div>' +
          prev.map((n) => noteRow(t, n, false)).join("") +
          "</div>"
        : "") +
      "</div></div></div>"
    );
  }
  function draftRow(e, i) {
    return (
      '<div class="thread"><div class="tmeta">Unfinished ' +
      (e.noteId ? "edit" : "comment") +
      '</div><div class="target-name">' +
      esc(e.anchor.name) +
      '</div><div class="note"><div class="text">' +
      esc(e.value) +
      "</div></div>" +
      btn("resume-" + i, "edit", "Resume draft", "secondary") +
      "</div>"
    );
  }
  function renderSide() {
    if (editing) {
      side.innerHTML = editorMarkup();
      return;
    }
    const receipt = deleted
      ? '<div class="receipt">' +
        glyph("trash") +
        "<span>Comment deleted</span>" +
        btn("undo", "restore", "Undo") +
        "</div>"
      : status
      ? '<div class="receipt ok">' +
        glyph("status-success") +
        esc(status) +
        "</div>"
      : "";
    const head =
      '<div class="sidehead"><div class="line"><span class="title">Comments</span><span class="count">' +
      total() +
      '</span></div><div class="line">' +
      small("whole", "plus", "Add a general comment") +
      small("collapse", "collapse-right", "Hide comments") +
      "</div></div>";
    const ready = threads.length || unfinished.length;
    const empty =
      '<div class="empty">' +
      glyph("message-circle") +
      '<div class="title">Start a review</div><div class="minor">Highlight a phrase, click a component, or choose Area to mark a region.</div><div>' +
      btn("whole", "edit", "Comment on whole artifact", "secondary") +
      "</div></div>";
    side.innerHTML =
      head +
      '<div class="sidebody"><div class="stream" tabindex="0" aria-label="Drafts by target">' +
      (ready
        ? unfinished.map(draftRow).join("") +
          threads.map((t) => thread(t)).join("") +
          sentOverall
            .map(
              (note) =>
                '<div class="thread"><div class="minor">Overall note · Sent</div><div class="note"><div class="text">' +
                esc(note) +
                "</div></div></div>"
            )
            .join("")
        : empty) +
      "</div></div>" +
      '<div class="foot">' +
      receipt +
      '<div class="minor">' +
      (unfinished.length
        ? "Finish or cancel " +
          formatN(unfinished.length, "draft") +
          " to review."
        : total()
        ? countText()
        : "No comments yet") +
      '</div><div class="actions">' +
      reviewButton() +
      "</div></div>";
  }
  function saveNote() {
    const e = editing,
      v = $("noteInput")?.value.trim();
    if (!v || !e) return;
    const t = findThread(e.anchor),
      n = t?.notes.find((n) => n.id === e.noteId);
    let updated = t;
    if (n) n.text = v;
    else updated = append(e.anchor, v);
    editing = null;
    deleted = null;
    active = updated.no;
    status = n ? "Changes saved" : "Comment saved";
    speak(status + " on " + e.anchor.name + ". " + countText() + ".");
    render();
    scrollItem(active);
    focusAt(one("add-" + active), true);
  }
  function dismissEditor(keep) {
    if (!editing) return;
    const e = editing,
      t = findThread(e.anchor);
    if (keep) preserveEdit();
    else editing = null;
    showThreads(t?.no, false);
    const btnTarget =
      keep && unfinished.length
        ? one("resume-" + (unfinished.length - 1))
        : t
        ? one("add-" + t.no)
        : e.anchor.kind === "whole"
        ? one("whole")
        : one("select");
    focusAt(btnTarget, true);
    speak(
      keep && unfinished.length ? "Unfinished draft kept." : "Editor closed."
    );
  }
  function removeNote(no, nid) {
    const t = byNum(no);
    if (!t) return;
    const i = t.notes.findIndex((n) => n.id === Number(nid));
    if (i < 0) return;
    deleted = {
      t,
      i,
      idx: threads.indexOf(t),
      n: t.notes[i],
      pending: unfinished.find((d) => d.noteId === Number(nid)),
    };
    t.notes.splice(i, 1);
    if (!t.notes.length) {
      threads.splice(deleted.idx, 1);
      if (active === t.no) active = null;
    }
    unfinished = unfinished.filter((d) => d.noteId !== Number(nid));
    status = "";
    render();
    focusAt(one("undo"), true);
    speak("Comment deleted. Undo available.");
  }
  function undo() {
    if (!deleted) return;
    const { t, i, idx, n, pending } = deleted;
    if (!threads.includes(t)) threads.splice(idx, 0, t);
    t.notes.splice(i, 0, n);
    if (pending) unfinished.push(pending);
    deleted = null;
    status = "Comment restored";
    render();
    if (view === "comment") scrollItem(t.no);
    focusAt(one("edit-" + t.no + "-" + n.id), true);
    speak("Comment restored.");
  }
  // The native review and the outgoing message use the same ordered notes.
  function reviewGroups() {
    return threads
      .filter((t) => t.notes.some((n) => !n.sent))
      .map(({ no, anchor: a, notes }) => {
        const section = a.el?.closest("section,article,main");
        const title = section?.querySelector("h1,h2,h3,[role=heading]");
        const heading =
          title &&
          Array.from(title.childNodes)
            .filter(
              (node) => !node.matches?.("button, [hidden], [aria-hidden=true]")
            )
            .map((node) =>
              node.nodeType === Node.TEXT_NODE ? node.data : node.innerText
            )
            .join("")
            .trim()
            .slice(0, 96);
        let label = a.name;
        if (
          a.kind === "component" &&
          a.el &&
          (label === a.el.localName || label === a.el.id)
        ) {
          const excerpt = a.el.innerText?.trim().replace(/\s+/g, " ");
          if (excerpt)
            label =
              excerpt.length > 128 ? excerpt.slice(0, 127) + "…" : excerpt;
        }
        return {
          no,
          kind: a.kind,
          label,
          section: heading && heading !== label ? heading : "",
          target:
            (a.path || "") +
            (a.kind === "text" ? " · offset " + a.start : "") +
            (a.kind === "area" ? " · scroll " + a.scroll : ""),
          area:
            a.kind === "area"
              ? {
                  viewport: [a.sw, a.sh],
                  selection: [a.x, a.y, a.w, a.h],
                  boxes: a.map || [],
                }
              : null,
          notes: notes.filter((n) => !n.sent).map((n) => n.text.trim()),
        };
      });
  }

  function dispatch(cmd) {
    if (locked) return;
    const [act, a, b] = cmd.split("-");
    switch (act) {
      case "whole":
        openEditor(general);
        break;
      case "select":
      case "area":
        pickMode(act);
        break;
      case "marks":
        showMarks = !showMarks;
        if (!showMarks && !editing) active = null;
        render();
        focusAt(one("marks"));
        speak(showMarks ? "Pins shown" : "Pins hidden");
        break;
      case "collapse":
        panel = false;
        active = null;
        cancelPick();
        render();
        focusAt(one("expand"));
        break;
      case "expand":
        showThreads(null);
        break;
      case "jump":
        gotoTarget(a);
        break;
      case "pin": {
        showThreads(Number(a), false);
        scrollItem(a);
        focusAt(one("add-" + a), innerWidth <= 635);
        speak("Pin " + a + ". " + byNum(a).anchor.name);
        break;
      }
      case "quick":
        if (selectedRange) openEditor(selectedRange);
        break;
      case "scope":
        updateScope(a);
        break;
      case "add":
        openEditor(byNum(a)?.anchor);
        break;
      case "resume": {
        const d = unfinished[Number(a)];
        if (d) openEditor(d.anchor, d.noteId, d);
        break;
      }
      case "save":
        saveNote();
        break;
      case "cancel":
        dismissEditor(false);
        break;
      case "dismiss":
        dismissEditor(true);
        break;
      case "edit":
        openEditor(byNum(a)?.anchor, b);
        break;
      case "remove":
        removeNote(a, b);
        break;
      case "undo":
        undo();
        break;
      case "review":
        openReview();
        break;
    }
  }
  overlay.addEventListener("input", (ev) => {
    const el = ev.target;
    if (el.id === "noteInput" && editing) {
      editing.value = el.value;
      one("save").disabled = !el.value.trim();
    }
    notifyHost();
  });
  overlay.addEventListener("click", (ev) => {
    const button = ev.target.closest("button[data-do]");
    if (button && !button.disabled) {
      ev.preventDefault();
      ev.stopPropagation();
      dispatch(button.dataset.do);
      return;
    }
  });

  // Stage the review once. Only the native review action can send it.
  function openReview() {
    if (locked || !unsent() || editing || unfinished.length) return;
    cancelPick();
    const packet = JSON.stringify({
      action: "feedback",
      response: JSON.stringify(reviewGroups()),
      answers: { annotations: "1", groups: "1" },
    });
    if (new TextEncoder().encode(packet).length > 65536) {
      status = "Shorten this review before sending.";
      render();
      speak(status);
      return;
    }
    notifyHost();
    if (!JSON.parse(counts).answers.draft && !parts.length) {
      status = "Save a smaller batch before reviewing.";
      render();
      return;
    }
    pending = packet;
    locked = true;
  }
  function preview() {
    preserveEdit();
    cancelPick();
    view = "preview";
    active = null;
    render();
  }
  function toggle() {
    if (locked) return;
    if (view !== "preview") preview();
    else showThreads(null);
  }
  window.__groveAnnotations = {
    toggle,
    preview,
    resume() {
      locked = false;
      showThreads(null, false);
      focusAt(one("review"));
    },
    accepted(overall) {
      for (const thread of threads)
        for (const note of thread.notes) note.sent = true;
      if (overall?.trim()) sentOverall.push(overall.trim());
      locked = false;
      deleted = null;
      status = "Sent to session";
      preview();
    },
    clear() {
      sentOverall = [];
      locked = false;
      threads = [];
      status = "";
      deleted = null;
      unfinished = [];
      seq = noteID = 0;
      preview();
    },
  };

  // Only compact target descriptions cross the native boundary. Never serialize DOM nodes.
  function snapshot() {
    const incomplete = unfinished.slice();
    if (editing?.value.trim() && editing.value !== editing.original)
      incomplete.push(editing);
    if (!incomplete.length && !threads.length) return "";
    return JSON.stringify({ threads, incomplete, sentOverall }, (key, value) =>
      ["el", "range", "parts", "source", "key", "textContent"].includes(key)
        ? undefined
        : value
    );
  }
  function notifyHost() {
    const answers = {
      active: view === "preview" ? "0" : "1",
      draft: snapshot(),
    };
    const packet = {
      action: "annotation-count",
      response: String(total() + unfinished.length),
      answers,
    };
    parts = [];
    counts = JSON.stringify(packet);
    const encoder = new TextEncoder();
    if (encoder.encode(counts).length > 65536) {
      // The bridge accepts 64 KiB per packet. Only the final count commits
      // the snapshot, so an interrupted transfer leaves the prior copy intact.
      const draft = answers.draft;
      delete answers.draft;
      if (encoder.encode(draft).length <= 2 * 1024 * 1024) {
        for (let i = 0; i < draft.length; ) {
          let end = Math.min(i + 15000, draft.length);
          if (end < draft.length && /[\uD800-\uDBFF]/.test(draft[end - 1]))
            end--;
          parts.push(
            JSON.stringify({
              action: "annotation-part",
              response: draft.slice(i, end),
              answers: { first: i === 0 ? "1" : "0" },
            })
          );
          i = end;
        }
        answers.segmented = "1";
      } else {
        answers.overflow = "1";
        speak("Comment history is too large to save.");
      }
      counts = JSON.stringify(packet);
    }
  }
  function restoreQuote(el, start, raw) {
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    const range = document.createRange();
    let node,
      offset = 0,
      found = false;
    while ((node = walker.nextNode())) {
      if (!found && start >= offset && start < offset + node.length) {
        range.setStart(node, start - offset);
        found = true;
      }
      if (found && start + raw.length <= offset + node.length) {
        range.setEnd(node, start + raw.length - offset);
        return range.toString() === raw ? quoteFor(range) : null;
      }
      offset += node.length;
    }
  }
  function restoreAnchor(a) {
    if (a.kind === "whole") return general;
    const el = a.path ? document.querySelector(a.path) : page;
    if (el && a.kind === "text") {
      const quote = restoreQuote(el, a.start, a.raw);
      if (quote) return quote;
    }
    if (el && a.kind === "component" && naming(el) === a.name)
      return component(el);
    const inactive = {
      ...a,
      map: [],
      el: null,
      key: "unavailable/" + a.path + "/" + a.name,
    };
    if (a.kind === "area") {
      for (const key of ["x", "y", "w", "h", "sw", "sh"])
        if (!Number.isFinite(a[key])) throw Error("Invalid bounds");
      const valid =
        Array.isArray(a.map) &&
        a.map.length <= 36 &&
        a.map.every(
          (b) => Array.isArray(b) && b.length === 4 && b.every(Number.isFinite)
        );
      inactive.map = valid ? a.map : [];
      if (el)
        return {
          ...a,
          el,
          map: valid ? a.map : mapLayout(),
          key: ["a", keyFor(el), a.x, a.y, a.w, a.h, a.scroll].join("/"),
        };
    }
    return inactive;
  }
  function restore() {
    if (!window.__groveAnnotationDraft) return;
    try {
      const saved = JSON.parse(window.__groveAnnotationDraft);
      const groups = saved.threads.map((t) => {
        const anchor = restoreAnchor(t.anchor);
        return {
          no: ++seq,
          anchor,
          notes: t.notes.map((n) => ({
            id: Number(n.id),
            text: String(n.text),
            sent: n.sent === true,
          })),
        };
      });
      for (const group of groups)
        for (const n of group.notes) noteID = Math.max(noteID, n.id);
      const edits = saved.incomplete.map((d) => {
        const anchor = restoreAnchor(d.anchor);
        return {
          anchor,
          source: anchor,
          original: String(d.original),
          value: String(d.value),
          noteId: Number(d.noteId),
        };
      });
      threads = groups;
      sentOverall = Array.isArray(saved.sentOverall)
        ? saved.sentOverall.map(String)
        : [];
      unfinished = edits;
      if (unsent() || unfinished.length) view = "comment";
    } catch {
      status = "Could not restore previous comments";
    }
  }

  function render() {
    const comment = view === "comment",
      wide = innerWidth > 635;
    notifyHost();
    const width = comment && panel && wide ? "clamp(268px,31vw,330px)" : "0px";
    overlay.style.setProperty("--panel", width);
    const rule = comment
      ? "html{margin-right:" +
        width +
        "!important;padding-top:40px!important;padding-bottom:" +
        (panel && !wide ? "min(45vh,420px)" : "0px") +
        "!important} body,body *{cursor:" +
        (mode === "area" ? "crosshair" : "default") +
        "!important;" +
        (mode === "area"
          ? "user-select:none!important;-webkit-user-select:none!important;touch-action:none!important"
          : "") +
        "}"
      : "";
    if (layout.textContent !== rule) layout.textContent = rule;
    side.hidden = !comment || !panel;
    side.classList.toggle("editor", !!editing);
    $("picker").hidden = !comment;
    if (!side.hidden) renderSide();
    else side.replaceChildren();
    $("picker").innerHTML = comment
      ? '<div class="tools"><div class="modes">' +
        btn(
          "select",
          "message-circle",
          "Select",
          "",
          'aria-pressed="' + (mode === "select") + '"'
        ) +
        btn(
          "area",
          "zen",
          "Area",
          "",
          'aria-pressed="' + (mode === "area") + '"'
        ) +
        '</div><span class="microhint" id="pickHint">' +
        (mode === "area"
          ? "Drag a box or click two corners."
          : "Highlight text or click a component.") +
        "</span>" +
        small(
          "marks",
          "eye",
          showMarks ? "Hide pins" : "Show pins",
          "",
          'aria-pressed="' + !showMarks + '"'
        ) +
        (!panel ? small("expand", "panel-right", "Show comments") : "") +
        "</div>"
      : "";
    $("ink").hidden = $("pins").hidden = !comment;
    paint();
  }
  function pickMode(next) {
    preserveEdit();
    cancelPick();
    active = null;
    mode = next;
    showMarks = true;
    render();
    focusAt(one(next));
  }
  function gotoTarget(no) {
    const t = byNum(no);
    if (!t) return;
    showThreads(t.no, false);
    const a = t.anchor;
    if (a.kind === "whole") {
      focusAt(one("add-" + no), true);
      return;
    }
    if (a.el?.isConnected)
      a.el.scrollIntoView({ block: "center", inline: "nearest" });
    paint();
    focusAt($("pin-" + no) || one("jump-" + no));
  }
  $("quick").addEventListener("pointerdown", (e) => e.preventDefault());
  function areaAt(p) {
    const r = {
      x: Math.min(p.x, boxStart.x),
      y: Math.min(p.y, boxStart.y),
      w: Math.abs(p.x - boxStart.x),
      h: Math.abs(p.y - boxStart.y),
    };
    $("rubber").hidden = false;
    at($("rubber"), r);
    return r;
  }
  function finishArea(p) {
    const r = areaAt(p);
    if (r.w < 6 || r.h < 6) {
      $("pickHint").textContent = "Click the opposite corner.";
      return;
    }
    let el = boxStart.el;
    while (el && el !== page) {
      const b = el.getBoundingClientRect();
      if (
        b.left <= r.x &&
        b.top <= r.y &&
        b.right >= r.x + r.w &&
        b.bottom >= r.y + r.h
      )
        break;
      el = el.parentElement;
    }
    el = el || page;
    const b = el.getBoundingClientRect(),
      place = naming(el);
    const frac = {
      x: (r.x - b.x) / (b.width || 1),
      y: (r.y - b.y) / (b.height || 1),
      w: r.w / (b.width || 1),
      h: r.h / (b.height || 1),
    };
    const [x, y, w, h] = [r.x, r.y, r.w, r.h].map(Math.round);
    openEditor({
      kind: "area",
      el,
      place,
      name: "Area · " + place,
      key: ["a", keyFor(el), x, y, w, h, scrollX, scrollY].join("/"),
      path: pathFor(el),
      frac,
      x,
      y,
      w,
      h,
      sw: innerWidth,
      sh: innerHeight,
      scroll: [scrollX, scrollY].join(", "),
      map: mapLayout(),
      nearby: [],
    });
  }
  function block(e) {
    e.preventDefault();
    e.stopImmediatePropagation();
  }
  function point(e) {
    return { x: e.clientX, y: e.clientY, el: targetOf(e.target) };
  }
  function listen(type, fn) {
    window.addEventListener(
      type,
      (e) => {
        if (e.target === host || locked) return;
        fn(e);
      },
      true
    );
  }
  listen("pointerdown", (e) => {
    if (e.button !== 0) return;
    selectedRange = null;
    $("quick").hidden = true;
    consumeClick = false;
    if (!page.contains(e.target)) return;
    pointerStart = point(e);
    hover(null);
    if (view !== "comment") return;
    e.stopImmediatePropagation();
    if (mode === "area") {
      e.preventDefault();
      boxStart ??= pointerStart;
      areaAt(pointerStart);
      try {
        page.setPointerCapture(e.pointerId);
      } catch {}
    }
  });
  listen("pointermove", (e) => {
    if (view !== "comment") return;
    if (boxStart) areaAt(point(e));
    else if (!pointerStart) hover(targetOf(e.target));
  });
  listen("pointercancel", cancelPick);
  listen("pointerup", (e) => {
    if (!pointerStart) return;
    const drag =
      Math.hypot(e.clientX - pointerStart.x, e.clientY - pointerStart.y) > 4;
    pointerStart = null;
    if (view === "comment") e.stopImmediatePropagation();
    if (boxStart) {
      block(e);
      finishArea(point(e));
      consumeClick = true;
      return;
    }
    const a = selectedQuote();
    if (a && drag) {
      if (view === "comment") openEditor(a);
      else quickQuote(a);
      consumeClick = true;
    }
  });
  for (const type of [
    "mousedown",
    "mouseup",
    "dblclick",
    "dragstart",
    "submit",
  ])
    listen(type, (e) => {
      if (view === "comment") {
        e.stopImmediatePropagation();
        if (
          mode === "area" ||
          type === "submit" ||
          type === "dragstart" ||
          e.target.closest?.("button,input,select,textarea")
        )
          e.preventDefault();
      }
    });
  listen("click", (e) => {
    if (view !== "comment" && !consumeClick) return;
    block(e);
    if (consumeClick) {
      consumeClick = false;
      return;
    }
    const el = targetOf(e.target);
    if (el && mode === "select") openEditor(selectedQuote() || component(el));
  });
  document.addEventListener("selectionchange", () => {
    if (locked || view !== "preview" || pointerStart) return;
    const a = selectedQuote();
    if (a) quickQuote(a);
    else if (!$("quick").contains(root.activeElement)) {
      $("quick").hidden = true;
      selectedRange = null;
    }
  });
  window.addEventListener(
    "keydown",
    (e) => {
      if (e.isComposing || locked) return;
      const el = root.activeElement || e.target;
      if (e.key === "Escape" && (view !== "preview" || selectedRange)) {
        block(e);
        if (selectedRange || boxStart) {
          cancelPick();
          if (mode === "area") pickMode(mode);
        } else if (editing) dismissEditor(true);
        else if (mode === "area") pickMode("select");
        else preview();
        return;
      }
      if (el.matches?.("input,textarea,select,[contenteditable]")) {
        if (
          el === $("noteInput") &&
          e.key === "Enter" &&
          (e.ctrlKey || e.metaKey)
        ) {
          block(e);
          saveNote();
        }
        return;
      }
      if (
        !e.metaKey &&
        !e.altKey &&
        !e.ctrlKey &&
        !e.shiftKey &&
        e.key.toLowerCase() === "c" &&
        !e.repeat
      ) {
        block(e);
        toggle();
        return;
      }
      if (
        view === "comment" &&
        e.target !== host &&
        ["Enter", " "].includes(e.key)
      ) {
        const target = targetOf(el);
        if (target) {
          block(e);
          openEditor(selectedQuote() || component(target));
        }
      }
    },
    true
  );
  let wide = innerWidth > 635;
  window.addEventListener("resize", () => {
    const nextWide = innerWidth > 635;
    if (wide !== nextWide) {
      wide = nextWide;
      render();
    } else paint();
  });
  function refresh() {
    if (view === "comment" || selectedRange) {
      hover(null);
      paint();
      if (selectedRange) quickQuote(selectedRange);
    }
  }
  window.addEventListener("scroll", refresh, true);
  new ResizeObserver(refresh).observe(page);
  new MutationObserver(refresh).observe(page, {
    childList: true,
    subtree: true,
    characterData: true,
  });
  document.fonts?.addEventListener("loadingdone", refresh);
  const theme = () =>
    overlay.classList.toggle(
      "dark",
      document.documentElement.dataset.theme === "dark"
    );
  theme();
  new MutationObserver(theme).observe(document.documentElement, {
    attributes: true,
    attributeFilter: ["data-theme"],
  });
  restore();
  render();
})();
