const headers = {
  "Cache-Control": "no-store",
  "Referrer-Policy": "no-referrer",
  "X-Robots-Tag": "noindex, nofollow, noarchive",
  "X-Content-Type-Options": "nosniff",
  "Permissions-Policy":
    "camera=(), microphone=(), geolocation=(), payment=(), usb=()",
};

export function response(body, status = 200, extra = {}) {
  return new Response(body, { status, headers: { ...headers, ...extra } });
}
export function json(body, status = 200) {
  return response(JSON.stringify(body), status, {
    "Content-Type": "application/json",
  });
}
const htmlHeaders = { "Content-Type": "text/html; charset=utf-8" };
function escape(value) {
  return value.replace(
    /[&<>"']/g,
    (c) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        c
      ],
  );
}
export function viewer(row, env) {
  const title = escape(row.title);
  const content = escape(env.CONTENT_ORIGIN + "/c/" + row.id);
  return response(
    `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>${title}</title><style>body{margin:0;display:flex;flex-direction:column;height:100dvh;font:1rem system-ui}header{display:flex;align-items:center;justify-content:space-between;gap:1rem;padding:.6rem 1rem}strong{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}button{white-space:nowrap}iframe{flex:1;border:0;width:100%}</style><header><strong>${title}</strong><form action="/s/${row.id}/report" method="post"><button>Report abuse</button></form></header><iframe title="${title}" sandbox="allow-scripts" referrerpolicy="no-referrer" src="${content}"></iframe></html>`,
    200,
    {
      ...htmlHeaders,
      "Content-Security-Policy": `default-src 'none'; frame-src ${env.CONTENT_ORIGIN}; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'`,
    },
  );
}
export function documentResponse(body, env) {
  // Grove's saved presentation script waits for the host to activate its view.
  // Append browser defaults at render time so R2 retains the original document.
  const host = `<style>:where(:root){color-scheme:light dark;--grove-bg:Canvas;--grove-fg:CanvasText;--grove-muted:GrayText;--grove-surface:ButtonFace;--grove-border:GrayText;--grove-info:LinkText;--grove-success:light-dark(#176b36,#8be4a0);--grove-warning:light-dark(#795000,#ffd583);--grove-font:system-ui,sans-serif;--grove-body:16px;--grove-title:24px;--grove-display:32px;--grove-gap:16px;--grove-section:20px;--grove-radius:8px}</style><script>addEventListener('load',()=>window.dispatchEvent(new Event('grove:activate-view')),{once:true})</script>`;
  const stream = new Response(body).body.pipeThrough(
    new TransformStream({
      flush(controller) {
        controller.enqueue(new TextEncoder().encode(host));
      },
    }),
  );
  return response(stream, 200, {
    ...htmlHeaders,
    "Content-Security-Policy": `sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; frame-ancestors ${env.VIEWER_ORIGIN}; form-action 'none'; base-uri 'none'`,
  });
}
