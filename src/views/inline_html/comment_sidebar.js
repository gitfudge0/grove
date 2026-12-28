// Loaded only in the host-created sibling WebView. The artifact never runs
// here. The visible list and the outgoing groups share one parsed snapshot.
window.__groveMountSidebar = ({
  side,
  overlay,
  $,
  one,
  btn,
  small,
  glyph,
  esc,
  speak,
  focusAt,
  formatN,
  locationMap,
  scopeLine,
  noteRow,
  scrollItem,
}) => {
  let threads = [],
    unfinished = [],
    sentOverall = [],
    active,
    deleted,
    status = "",
    overall = window.__groveOverall || "",
    phase = "idle",
    error = "",
    showDetails = false,
    showPrevious = false,
    locked = false,
    version = "",
    timer,
    afterReceipt;
  const total = () => threads.reduce((n, t) => n + t.notes.length, 0);
  const unsent = () =>
    threads.reduce((n, t) => n + t.notes.filter((n) => !n.sent).length, 0);
  const queue = [];
  window.__groveTakeResponse = () => queue.shift() ?? null;
  function emit(action, response = "") {
    const packet = JSON.stringify({ action, response, answers: { version } });
    if (new TextEncoder().encode(packet).length > 65536) {
      speak("Shorten the comments before sending.");
      error = "Shorten the comments before sending.";
      phase = "failed";
      renderSide();
      return false;
    }
    queue.push(packet);
    return true;
  }
  // Only numbers enter unquoted geometry and identifier slots. All user
  // strings pass through esc, including text restored from old revisions.
  function target(a) {
    if (!["area", "text", "component", "whole"].includes(a.kind)) throw Error();
    const out = {
      kind: a.kind,
      name: String(a.label || a.name || ""),
      place: String(a.place || ""),
      path: String(a.path || ""),
      section: String(a.section || ""),
      unavailable: !!a.unavailable,
    };
    if (a.kind === "area") {
      for (const k of ["sw", "sh", "x", "y", "w", "h"]) {
        if (!Number.isSafeInteger(a[k])) throw Error();
        out[k] = a[k];
      }
      out.map = (a.map || [])
        .slice(0, 36)
        .filter(
          (b) =>
            Array.isArray(b) && b.length === 4 && b.every(Number.isSafeInteger)
        );
      out.scroll = String(a.scroll || "");
    }
    if (a.kind === "text") out.start = Number(a.start) || 0;
    return out;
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
    const stale = a.unavailable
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
      detailLine(a) +
      t.notes
        .filter((n) => !n.sent)
        .map((n) => noteRow(t, n))
        .join("") +
      '<div class="addmore">' +
      btn("add-" + t.no, "plus", "Add another") +
      "</div>" +
      "</div>"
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
  function reviewGroups() {
    return threads
      .filter((t) => t.notes.some((n) => !n.sent))
      .map(({ no, anchor: a, notes }) => {
        return {
          no,
          kind: a.kind,
          label: a.name,
          section: a.section || "",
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

  function clearStatus() {
    status = "";
    side.querySelector(".autoReceipt")?.remove();
  }
  function detailLine(a) {
    if (!showDetails || a.kind === "whole") return "";
    const extra =
      a.kind === "text"
        ? "Offset " + a.start
        : a.kind === "area"
        ? "Position " + a.x + ", " + a.y + " · " + a.w + " × " + a.h + " px"
        : "";
    return (
      '<div class="detail">' +
      esc(a.path) +
      (a.section ? "<div>" + esc(a.section) + "</div>" : "") +
      (extra ? "<div>" + esc(extra) + "</div>" : "") +
      "</div>"
    );
  }
  function sentMarkup() {
    const count = total() - unsent() + sentOverall.length;
    if (!count) return "";
    const heading = btn(
      "history",
      showPrevious ? "chev-down" : "chev-right",
      "Previously sent (" + count + ")",
      "disclosure",
      'aria-expanded="' + showPrevious + '"'
    );
    let list = "";
    if (showPrevious) {
      for (const t of threads) {
        const notes = t.notes.filter((n) => n.sent);
        if (!notes.length) continue;
        list +=
          '<div class="thread past"><div class="thread-top"><button type="button" class="jump" data-do="jump-' +
          t.no +
          '"><span class="tick">' +
          t.no +
          '</span><span class="target-name">' +
          esc(t.anchor.name) +
          "</span>" +
          locationMap(t.anchor) +
          "</button></div>" +
          detailLine(t.anchor) +
          notes.map((n) => noteRow(t, n, false)).join("") +
          "</div>";
      }
      for (const n of sentOverall)
        list +=
          '<div class="thread past"><div class="minor">Overall note</div><div class="historyCopy">' +
          esc(n) +
          "</div></div>";
    }
    return '<div class="history">' + heading + list + "</div>";
  }
  function readyToSend() {
    return !locked && !unfinished.length && unsent() > 0 && !overall.trim();
  }
  function actionButton() {
    let [icon, label] =
      phase === "sending"
        ? ["status-working", "Sending…"]
        : phase === "sent"
        ? ["check", "Sent"]
        : phase === "failed"
        ? ["refresh", "Retry"]
        : ["arrow-up", "Send to Session"];
    return btn(
      "send",
      icon,
      label,
      "primary submit " + phase,
      (readyToSend() ? "" : "disabled ") +
        'aria-busy="' +
        (phase === "sending") +
        '"'
    );
  }
  function updateSend() {
    const submit = one("send");
    if (submit) submit.disabled = !readyToSend();
    one("addOverall").disabled = locked || !overall.trim();
  }
  function growOverall() {
    const input = $("overall");
    if (!input) return;
    input.style.height = "auto";
    input.style.height = Math.min(110, Math.max(input.scrollHeight, 20)) + "px";
  }
  function renderSide() {
    const fresh = threads.filter((t) => t.notes.some((n) => !n.sent));
    const newCount = unsent();
    const sentCount = total() - newCount + sentOverall.length;
    const header =
      '<div class="sidehead"><div class="line"><span class="title">Comments</span><span class="count">' +
      newCount +
      '</span></div><div class="line">' +
      small("whole", "plus", "Add a general comment") +
      small("collapse", "collapse-right", "Hide comments") +
      "</div></div>";
    const empty =
      '<div class="empty">' +
      glyph("message-circle") +
      '<div class="title">No comments yet</div><div class="minor">Highlight text, click a component, choose Area to mark a region, or add an overall note below.</div></div>';
    const after =
      '<div class="empty after">' +
      glyph("status-success") +
      '<div class="title">Sent to session</div></div>';
    const ready = fresh.length || unfinished.length;
    const details = fresh.some((t) => t.anchor.kind !== "whole")
      ? '<div class="details">' +
        btn(
          "details",
          showDetails ? "chev-down" : "chev-right",
          "Target details",
          "disclosure",
          'aria-expanded="' + showDetails + '"'
        ) +
        "</div>"
      : "";
    const stream =
      '<div class="sidebody"><div class="stream" tabindex="0" aria-label="Comments by target">' +
      (ready
        ? unfinished.map(draftRow).join("") +
          fresh.map(thread).join("") +
          details
        : sentCount
        ? after
        : empty) +
      sentMarkup() +
      "</div></div>";
    const receipt =
      phase === "failed" || phase === "blocked"
        ? '<div class="receipt err" role="alert">' +
          glyph("status-failed") +
          '<span class="explanation">' +
          esc(error) +
          "</span></div>"
        : unfinished.length
        ? '<div class="receipt">' +
          glyph("status-info") +
          "<span>Finish or cancel " +
          formatN(unfinished.length, "draft") +
          " to send.</span></div>"
        : deleted
        ? '<div class="receipt">' +
          glyph("trash") +
          "<span>Comment deleted</span>" +
          btn("undo", "restore", "Undo") +
          "</div>"
        : status
        ? '<div class="receipt ok autoReceipt">' +
          glyph("status-success") +
          esc(status) +
          "</div>"
        : "";
    const field =
      '<div class="overall"><textarea id="overall" rows="1" maxlength="2400" placeholder="Overall note" aria-label="Overall note" ' +
      (locked ? "disabled" : "") +
      ">" +
      esc(overall) +
      "</textarea>" +
      btn(
        "addOverall",
        "plus",
        "Add",
        "secondary",
        'aria-label="Add comment on whole artifact" ' +
          (locked || !overall.trim() ? "disabled" : "")
      ) +
      "</div>";
    const foot =
      '<div class="foot">' +
      receipt +
      field +
      '<div class="actions">' +
      actionButton() +
      "</div></div>";
    side.innerHTML = header + stream + foot;
    growOverall();
    if (locked)
      side
        .querySelectorAll("button,textarea")
        .forEach((el) => (el.disabled = true));
  }
  function redraw() {
    const y = side.querySelector(".stream")?.scrollTop || 0;
    renderSide();
    side.querySelector(".stream").scrollTop = y;
  }
  window.__groveList = (raw, meta) => {
    if (phase === "sent") {
      afterReceipt = () => window.__groveList(raw, meta);
      return;
    }
    const focused = $("overall")?.matches(":focus");
    const start = $("overall")?.selectionStart,
      end = $("overall")?.selectionEnd;
    version = meta.version;
    overlay.classList.toggle("dark", meta.dark === "1");
    active = Number(meta.selected);
    deleted = meta.deleted === "1";
    status = meta.status;
    if (meta.added === "1") overall = "";
    try {
      const saved = raw ? JSON.parse(raw) : { threads: [], incomplete: [] };
      threads = saved.threads.map((t) => ({
        no: Number(t.no),
        anchor: target(t.anchor),
        notes: t.notes.map((n) => ({
          id: Number(n.id),
          text: String(n.text),
          sent: n.sent === true,
        })),
      }));
      unfinished = saved.incomplete.map((d) => ({
        anchor: target(d.anchor),
        noteId: Number(d.noteId),
        value: String(d.value),
      }));
      sentOverall = (saved.sentOverall || []).map(String);
    } catch {
      threads = [];
      unfinished = [];
      sentOverall = [];
      status = "Could not load comments.";
    }
    locked = false;
    error = meta.error || "";
    phase = error ? "failed" : "idle";
    redraw();
    clearTimeout(timer);
    timer = setTimeout(clearStatus, 1800);
    if (active) scrollItem(active);
    if (deleted) focusAt(one("undo"));
    if (meta.added === "1") {
      Array.from($("thread-" + active)?.querySelectorAll(".note") || [])
        .pop()
        ?.scrollIntoView({ block: "nearest" });
      focusAt($("overall"));
      speak("Comment added on the whole artifact.");
    } else if (focused) {
      focusAt($("overall"));
      $("overall").setSelectionRange(start, end);
    }
  };
  window.__groveResult = (state, message) => {
    phase = state;
    locked = state === "sent" || state === "blocked";
    error = message;
    if (state === "sent") {
      showPrevious = showDetails = false;
      setTimeout(() => {
        phase = "idle";
        locked = false;
        for (const t of threads) for (const n of t.notes) n.sent = true;
        if (afterReceipt) afterReceipt();
        else redraw();
        afterReceipt = null;
      }, 1100);
    }
    redraw();
    speak(message || "Sent to session");
  };
  side.addEventListener("input", (e) => {
    overall = e.target.value;
    growOverall();
    updateSend();
    if (queue.length && JSON.parse(queue[queue.length - 1]).action === "draft")
      queue.pop();
    emit("draft", overall);
  });
  side.addEventListener("click", (e) => {
    const button = e.target.closest("button[data-do]");
    if (!e.isTrusted || locked || !button || button.disabled) return;
    const cmd = button.dataset.do;
    if (cmd === "send") {
      if (!readyToSend() || !emit("send", JSON.stringify(reviewGroups())))
        return;
      locked = true;
      phase = "sending";
      redraw();
      speak("Sending to session");
    } else if (cmd === "details" || cmd === "history") {
      if (cmd === "details") showDetails = !showDetails;
      else {
        showPrevious = !showPrevious;
        emit("history", showPrevious ? "1" : "0");
      }
      redraw();
      focusAt(one(cmd));
      one(cmd).scrollIntoView({ block: "nearest" });
    } else if (cmd === "addOverall") {
      if (overall.trim() && emit(cmd, overall.trim())) {
        button.disabled = true;
        $("overall").disabled = true;
      }
    } else emit(cmd);
  });
  window.addEventListener(
    "keydown",
    (e) => {
      if (!locked && e.key === "Escape") emit("escape");
    },
    true
  );
  $("picker").hidden = true;
  overlay.style.setProperty("--panel", "clamp(284px,31vw,330px)");
  const motion = () =>
    overlay.classList.toggle(
      "reduced",
      document.documentElement.dataset.groveReduceMotion === "true"
    );
  motion();
  window.addEventListener("grove:preferences", motion);
  window.addEventListener("resize", growOverall);
  renderSide();
};
