(function () {
  "use strict";
  const $ = (id) => document.getElementById("gt-" + id);
  const all = (query) => Array.from($("app").querySelectorAll(query));
  const show = (id, visible) => {
    $(id).hidden = !visible;
  };

  // Each example is local to this document. Only carousel navigation goes to the host.
  const scenes = all("[data-slide]");
  let current, pending;
  const request = (action) => {
    pending = action;
  };
  window.__groveTakeResponse = () => {
    const action = pending;
    pending = null;
    return action;
  };
  const stops = () =>
    all("button:not(:disabled),input").filter(
      (b) => b.tabIndex >= 0 && b.getClientRects().length
    );
  window.focusExample = (reverse) => {
    const elements = stops();
    if (elements.length) focus(reverse ? elements.at(-1) : elements[0]);
  };
  window.showExample = (id) => {
    if (current === id) return;
    current = id;
    pending = null;
    for (const scene of scenes) {
      scene.hidden = scene.dataset.slide !== id;
      if (!scene.hidden) animate(scene);
    }
  };
  function animate(el) {
    if (
      !document.hidden &&
      !matchMedia("(prefers-reduced-motion: reduce)").matches &&
      el.animate
    ) {
      el.animate([{ opacity: 0.72 }, { opacity: 1 }], {
        duration: 140,
        easing: "ease-out",
      });
    }
  }
  function focus(el) {
    el.focus({ preventScroll: true });
  }
  $("permissions").onclick = () => {
    show("code", false);
    show("perm", true);
    animate($("perm"));
    focus($("showcode"));
  };
  $("showcode").onclick = () => {
    show("perm", false);
    show("code", true);
    animate($("code"));
    focus($("permissions"));
  };
  all("[data-grant]").forEach(
    (b) => (b.onclick = () => chooseGrant(b.dataset.grant))
  );
  function chooseGrant(g) {
    all("[data-grant]").forEach((b) =>
      b.setAttribute("aria-pressed", String(g == b.dataset.grant))
    );
  }
  const pickers = [
    ["dest", "pick"],
    ["project-choice", "project-menu"],
    ["tree-choice", "tree-menu"],
  ];
  const inputs = all("#gt-worktrees input");
  let chosen, roots, computer;
  function picker(trigger = null, move = false) {
    for (const [b, id] of pickers) {
      const expanded = trigger === b;
      $(b).setAttribute("aria-expanded", String(expanded));
      show(id, expanded);
      if (expanded && move)
        focus(
          $(id).querySelector("[aria-pressed=true]") ||
            $(id).querySelector("button")
        );
    }
  }
  function refreshProject() {
    const [project, tree] = chosen.split("/"),
      multiple = roots.length > 0;
    $("project").textContent = multiple
      ? roots.length + (roots.length === 1 ? " worktree" : " worktrees")
      : project;
    $("branch").textContent = tree;
    show("tree-choice", !multiple);
    const selected = multiple
      ? $("across")
      : all("[data-project]").find((b) => b.dataset.project === project);
    $("project-symbol").replaceChildren(
      selected.firstElementChild.cloneNode(true)
    );
    all("[data-project],#gt-across").forEach((b) =>
      b.setAttribute("aria-pressed", String(b === selected))
    );
    for (const b of all("[data-tree]")) {
      b.hidden =
        project === "Base"
          ? b.dataset.tree === "search"
          : b.dataset.tree === "maps";
      b.setAttribute("aria-pressed", String(b.dataset.tree === tree));
    }
  }
  function setComputer(remote) {
    all("[data-place]").forEach((b) =>
      b.setAttribute(
        "aria-pressed",
        String(Number(b.dataset.place) === Number(remote))
      )
    );
    $("dest").querySelector("span").textContent = remote
      ? "Studio Mac"
      : "This computer";
    if (computer !== remote) {
      computer = remote;
      chosen = remote ? "Atlas/search" : "Atlas/main";
      roots = [];
      refreshProject();
    }
  }
  function closePicker(name) {
    picker();
    focus($(name));
  }
  pickers.forEach(([b, id]) => {
    $(b).onclick = () => picker($(id).hidden ? b : null, true);
    $(b).onkeydown = (e) => {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        picker(b, true);
      }
    };
    $(id).onkeydown = (e) => {
      if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) return;
      e.preventDefault();
      e.stopPropagation();
      const rows = Array.from($(id).querySelectorAll("button:not([hidden])"));
      const i = rows.indexOf(document.activeElement);
      focus(
        rows[
          e.key === "Home"
            ? 0
            : e.key === "End"
            ? rows.length - 1
            : (i + (e.key === "ArrowDown" ? 1 : -1) + rows.length) % rows.length
        ]
      );
    };
  });
  all("[data-place]").forEach(
    (b) =>
      (b.onclick = () => {
        setComputer(b.dataset.place === "1");
        closePicker("dest");
      })
  );
  $("manage").onclick = () => {
    show("code", true);
    show("perm", false);
    request("pair");
  };
  all("[data-project]").forEach(
    (b) =>
      (b.onclick = () => {
        if (chosen.split("/")[0] !== b.dataset.project)
          chosen = b.dataset.project + "/main";
        roots = [];
        refreshProject();
        closePicker("project-choice");
      })
  );
  all("[data-tree]").forEach(
    (b) =>
      (b.onclick = () => {
        chosen = chosen.split("/")[0] + "/" + b.dataset.tree;
        refreshProject();
        closePicker("tree-choice");
      })
  );
  function countTrees() {
    const count = inputs.filter((i) => i.checked).length;
    $("selected-count").textContent = count + " selected";
    $("apply-trees").disabled = count === 0;
  }
  function treePanel(visible, move = true) {
    picker();
    show("worktrees", visible);
    show("place", !visible);
    if (visible) {
      inputs.forEach(
        (i) =>
          (i.checked = roots.length
            ? roots.includes(i.value)
            : chosen === i.value)
      );
      countTrees();
    }
    if (move)
      focus(
        visible
          ? inputs.find((i) => i.checked) || inputs[0]
          : $("project-choice")
      );
  }
  $("across").onclick = () => treePanel(true);
  inputs.forEach((i) => (i.onchange = countTrees));
  $("cancel-trees").onclick = () => treePanel(false);
  $("apply-trees").onclick = () => {
    const selected = inputs.filter((i) => i.checked).map((i) => i.value);
    if (!selected.length) return;
    roots = selected;
    if (!roots.includes(chosen)) chosen = roots[0];
    refreshProject();
    treePanel(false);
  };
  $("place").addEventListener("pointerdown", (e) => {
    if (!e.target.closest(".gt-menu,.gt-dropdown")) picker();
  });
  const tabs = all("[role=tab]");
  function chooseTab(t, move = false) {
    tabs.forEach((b, i) => {
      const el = document.getElementById(b.getAttribute("aria-controls"));
      el.setAttribute("role", "tabpanel");
      el.setAttribute("aria-labelledby", b.id);
      b.setAttribute("aria-selected", String(i === t));
      b.tabIndex = t === i ? 0 : -1;
      el.hidden = i !== t;
      if (i === t) {
        $("rail-name").textContent = b.dataset.label =
          b.getAttribute("aria-label");
        $("pageglyph").replaceChildren(b.firstElementChild.cloneNode(true));
        if (move) {
          focus(b);
          animate(el);
        }
      }
    });
  }
  tabs.forEach((b, i) => {
    b.dataset.label = b.getAttribute("aria-label");
    b.onclick = () => chooseTab(i, true);
    b.onkeydown = (e) => {
      let next;
      if (e.key === "ArrowUp") next = (i + tabs.length - 1) % tabs.length;
      if (e.key === "ArrowDown") next = (i + 1) % tabs.length;
      if (e.key === "Home") next = 0;
      if (e.key === "End") next = tabs.length - 1;
      if (next === undefined) return;
      e.preventDefault();
      e.stopPropagation();
      chooseTab(next, true);
    };
  });
  let saved = null;
  function reply(state, move = true) {
    show("editor", state === "edit");
    show("replybar", state === "start");
    show("added", state === "attached");
    show("chip", saved !== null);
    $("selected").classList.toggle("gt-has-reply", state === "attached");
    if (state === "edit") {
      $("reply-text").value =
        saved === null ? "Show kilometers by default." : saved;
      $("add-reply").lastChild.textContent =
        saved === null ? "Add reply" : "Save reply";
    }
    if (move) {
      const id =
        state === "edit" ? "reply-text" : state === "start" ? "reply" : "chip";
      focus($(id));
      if (state === "edit") $("reply-text").select();
    }
  }
  function cancelReply() {
    reply(saved === null ? "start" : "attached");
  }
  all(".gt-cancel").forEach((b) => (b.onclick = cancelReply));
  $("add-reply").onclick = () => {
    saved = $("reply-text").value;
    reply("attached");
    animate($("chip"));
  };
  $("reply").onclick = $("chip").onclick = () => reply("edit");
  $("reply-text").onkeydown = (e) => {
    if (e.key === "Enter" && !e.isComposing) {
      e.preventDefault();
      $("add-reply").click();
    }
  };
  function pin(id) {
    all("[data-pin]").forEach((b) =>
      b.setAttribute("aria-pressed", String(b.dataset.pin == id))
    );
  }
  all("[data-pin]").forEach((b) => (b.onclick = () => pin(b.dataset.pin)));
  function review(on, move = true) {
    show("review-demo", on);
    show("art-demo", !on);
    if (move) {
      focus(on ? $("edit-feedback") : $("review"));
      animate(on ? $("review-demo") : $("art-demo"));
    }
  }
  $("review").onclick = () => review(true);
  $("edit-feedback").onclick = () => review(false);

  setComputer(true);
  chooseTab(0);
  reply("edit", false);
  document.addEventListener("keydown", (e) => {
    if (
      e.defaultPrevented ||
      e.isComposing ||
      e.altKey ||
      e.ctrlKey ||
      e.metaKey
    )
      return;
    if (e.key === "Escape") {
      e.preventDefault();
      if (
        current === "inline-replies" &&
        !$("editor").hidden &&
        $("editor").contains(e.target)
      )
        return cancelReply();
      if (current === "artifact-feedback" && !$("review-demo").hidden)
        return review(false);
      if (current === "pair-computers" && !$("perm").hidden)
        return $("showcode").click();
      if (current === "session-location") {
        if (!$("worktrees").hidden) return treePanel(false);
        const open = pickers.find(
          ([, id]) => !$(id).hidden && $(id).contains(e.target)
        );
        if (open) return closePicker(open[0]);
      }
      return request("close");
    }
    if (e.key === "Tab") {
      const elements = stops();
      const i = elements.indexOf(document.activeElement);
      if (
        i < 0 ||
        (e.shiftKey && i === 0) ||
        (!e.shiftKey && i === elements.length - 1)
      ) {
        e.preventDefault();
        request(e.shiftKey ? "previous-focus" : "next-focus");
      }
      return;
    }
    if (e.target.matches("input[type=text]")) return;
    if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
      e.preventDefault();
      if (!e.repeat) request(e.key === "ArrowRight" ? "next" : "back");
    }
  });
})();
