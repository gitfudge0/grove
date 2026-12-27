/* Public GTK3/WebKitGTK/X11 APIs only. Documents have no host IPC bridge. */
#include <gtk/gtk.h>
#include <gdk/gdkx.h>
#include <webkit2/webkit2.h>
#include <X11/Xlib.h>
#include <X11/extensions/shape.h>
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <glib/gstdio.h>

typedef struct {
    unsigned refs;
    gboolean reading_response;
    gchar *pending_response;
    gboolean disposed, initial, visible, integrated, measuring;
    int status, origin_x, origin_y;
    int viewport_width, viewport_height, gtk_scale;
    double zoom;
    GdkRectangle clip_rect, exclusion;
    gboolean exclusion_valid;
    double content_height;
    uint64_t generation;
    Display *display;
    Window parent, clip, inner;
    GtkWidget *host;
    WebKitWebView *web;
    WebKitUserContentFilterStore *store;
    GCancellable *cancel;
    gchar *source, *filter_dir;
    GByteArray *capture_png;
    int capture_state;
    gboolean capture;
    gchar *capture_metadata;
} GroveLinuxHtml;
static GList *documents;
/* Wheel input over an integrated report, in parent-window physical pixels and
   GDK scroll units (+y down); drained into GPUI after each GTK turn. */
typedef struct { unsigned long parent; double x, y, dx, dy; unsigned modifiers; } GroveLinuxWheel;
static GArray *wheels;
static gboolean initialized;
static const char *document_uri = "grove-html://document/";
static void release(GroveLinuxHtml *doc) {
    if (--doc->refs) return;
    if (doc->filter_dir) {
        GDir *dir = g_dir_open(doc->filter_dir, 0, NULL);
        if (dir) { const gchar *name; while ((name = g_dir_read_name(dir))) {
            gchar *path = g_build_filename(doc->filter_dir, name, NULL);
            g_unlink(path); g_free(path);
        } g_dir_close(dir); }
        g_rmdir(doc->filter_dir);
    }
    if (doc->capture_png) g_byte_array_unref(doc->capture_png);
    g_free(doc->pending_response);
    g_free(doc->capture_metadata);
    g_free(doc->source); g_free(doc->filter_dir); g_free(doc);
}
static gboolean policy(WebKitWebView *web, WebKitPolicyDecision *decision,
                       WebKitPolicyDecisionType type, GroveLinuxHtml *doc) {
    if (type == WEBKIT_POLICY_DECISION_TYPE_NAVIGATION_ACTION) {
        WebKitNavigationAction *action = webkit_navigation_policy_decision_get_navigation_action(
            WEBKIT_NAVIGATION_POLICY_DECISION(decision));
        const gchar *uri = webkit_uri_request_get_uri(webkit_navigation_action_get_request(action));
        if (doc->initial && g_strcmp0(uri, document_uri) == 0 &&
            webkit_navigation_action_get_navigation_type(action) == WEBKIT_NAVIGATION_TYPE_OTHER) {
            doc->initial = FALSE; webkit_policy_decision_use(decision); return TRUE;
        }
        /* Local fragment navigation is safe; every changed document is denied. */
        const gchar *current = webkit_web_view_get_uri(web);
        gchar *requested_base = g_strdup(uri), *current_base = g_strdup(current);
        gchar *fragment = requested_base ? strchr(requested_base, '#') : NULL;
        gchar *old_fragment = current_base ? strchr(current_base, '#') : NULL;
        gboolean changes_fragment = (fragment || old_fragment) && g_strcmp0(fragment, old_fragment);
        if (fragment) *fragment = '\0';
        if (old_fragment) *old_fragment = '\0';
        gboolean same = changes_fragment && g_strcmp0(requested_base, document_uri) == 0 &&
                        g_strcmp0(requested_base, current_base) == 0;
        g_free(requested_base); g_free(current_base);
        if (same) { webkit_policy_decision_use(decision); return TRUE; }
    }
    /* load_html's synthetic response is the only admissible resource response. */
    if (type == WEBKIT_POLICY_DECISION_TYPE_RESPONSE) {
        WebKitURIRequest *request = webkit_response_policy_decision_get_request(WEBKIT_RESPONSE_POLICY_DECISION(decision));
        if (g_strcmp0(webkit_uri_request_get_uri(request), document_uri) == 0) {
            webkit_policy_decision_use(decision); return TRUE;
        }
    }
    webkit_policy_decision_ignore(decision); return TRUE;
}
static gboolean permission(WebKitWebView *web, WebKitPermissionRequest *request, gpointer unused) {
    (void)web; (void)unused; webkit_permission_request_deny(request); return TRUE;
}
static void download(WebKitWebContext *context, WebKitDownload *download, gpointer unused) {
    (void)context; (void)unused; webkit_download_cancel(download);
}
static WebKitWebView *popup(WebKitWebView *web, WebKitNavigationAction *action, gpointer unused) {
    (void)web; (void)action; (void)unused; return NULL;
}
static gboolean chooser(WebKitWebView *web, WebKitFileChooserRequest *request, gpointer unused) {
    (void)web; (void)unused; webkit_file_chooser_request_cancel(request); return TRUE;
}
static gboolean dialog(WebKitWebView *web, WebKitScriptDialog *dialog, gpointer unused) {
    (void)web; (void)unused; (void)dialog;
    /* Synchronous handled return closes dialogs without exposing application UI. */
    return TRUE;
}
static gboolean context_menu(WebKitWebView *web, WebKitContextMenu *menu,
                              GdkEvent *event, WebKitHitTestResult *hit, gpointer unused) {
    (void)web; (void)menu; (void)event; (void)hit; (void)unused; return TRUE;
}
static gboolean fullscreen(WebKitWebView *web, gpointer unused) { (void)web; (void)unused; return TRUE; }
static gboolean printing(WebKitWebView *web, WebKitPrintOperation *operation, gpointer unused) {
    (void)web; (void)operation; (void)unused; return TRUE;
}
static gboolean wheel(GtkWidget *web, GdkEventScroll *event, GroveLinuxHtml *doc) {
    (void)web;
    if (doc->disposed || !doc->integrated || !doc->visible) return FALSE;
    double dx = 0, dy = 0, x = event->x, y = event->y;
    switch (event->direction) {
    case GDK_SCROLL_UP: dy = -1; break;
    case GDK_SCROLL_DOWN: dy = 1; break;
    case GDK_SCROLL_LEFT: dx = -1; break;
    case GDK_SCROLL_RIGHT: dx = 1; break;
    case GDK_SCROLL_SMOOTH: gdk_event_get_scroll_deltas((GdkEvent *)event, &dx, &dy); break;
    default: break;
    }
    GdkWindow *top = gtk_widget_get_window(doc->host), *window = event->window;
    for (; window && window != top; window = gdk_window_get_effective_parent(window))
        gdk_window_coords_to_parent(window, x, y, &x, &y);
    if (window != top || !isfinite(dx) || !isfinite(dy) || (dx == 0 && dy == 0)) return TRUE;
    if (!wheels) wheels = g_array_new(FALSE, FALSE, sizeof(GroveLinuxWheel));
    if (wheels->len >= 256) return TRUE;
    int scale = gtk_widget_get_scale_factor(doc->host);
    GroveLinuxWheel item = { doc->parent, doc->origin_x + x * scale, doc->origin_y + y * scale, dx, dy,
        ((event->state & GDK_CONTROL_MASK) ? 1u : 0u) | ((event->state & GDK_MOD1_MASK) ? 2u : 0u) |
        ((event->state & GDK_SHIFT_MASK) ? 4u : 0u) | ((event->state & GDK_MOD4_MASK) ? 8u : 0u) };
    g_array_append_val(wheels, item);
    return TRUE;
}
bool grove_html_linux_next_wheel(GroveLinuxWheel *out) {
    if (!wheels || !wheels->len) return false;
    *out = g_array_index(wheels, GroveLinuxWheel, 0); g_array_remove_index(wheels, 0);
    return true;
}
static void loaded(WebKitWebView *web, WebKitLoadEvent event, GroveLinuxHtml *doc) {
    (void)web; if (!doc->disposed && event == WEBKIT_LOAD_FINISHED && doc->status != 2) doc->status = 1;
}
static gboolean failed(WebKitWebView *web, WebKitLoadEvent event, gchar *uri, GError *error, GroveLinuxHtml *doc) {
    (void)web; (void)event; (void)uri;
    if (!doc->disposed && !g_error_matches(error, WEBKIT_POLICY_ERROR, WEBKIT_POLICY_ERROR_FRAME_LOAD_INTERRUPTED_BY_POLICY_CHANGE)) doc->status = 2;
    return TRUE;
}
static void terminated(WebKitWebView *web, WebKitWebProcessTerminationReason reason, GroveLinuxHtml *doc) {
    (void)web; (void)reason; if (!doc->disposed) doc->status = 2;
}
static void filter_ready(GObject *store, GAsyncResult *result, gpointer data) {
    GroveLinuxHtml *doc = data;
    GError *error = NULL;
    WebKitUserContentFilter *filter = webkit_user_content_filter_store_save_finish(
        WEBKIT_USER_CONTENT_FILTER_STORE(store), result, &error);
    if (!doc->disposed) {
        if (filter && !error) {
            webkit_user_content_manager_add_filter(webkit_web_view_get_user_content_manager(doc->web), filter);
            doc->initial = TRUE;
            webkit_web_view_load_html(doc->web, doc->source, document_uri);
        } else doc->status = 2;
    }
    if (filter) webkit_user_content_filter_unref(filter);
    g_clear_error(&error); release(doc);
}
void *grove_html_linux_create(const unsigned char *bytes, size_t length, unsigned long parent) {
    g_main_context_wakeup(NULL);
    if (!initialized) {
        gdk_set_allowed_backends("x11");
        if (!gtk_init_check(NULL, NULL)) return NULL;
        initialized = TRUE;
    }
    GdkDisplay *gdk = gdk_display_get_default();
    if (!GDK_IS_X11_DISPLAY(gdk)) return NULL;
    GroveLinuxHtml *doc = g_new0(GroveLinuxHtml, 1);
    doc->refs = 1; doc->display = gdk_x11_display_get_xdisplay(gdk); doc->parent = parent ? parent : DefaultRootWindow(doc->display);
    parent = doc->parent;
    doc->source = g_strndup((const gchar *)bytes, length);
    doc->clip = XCreateSimpleWindow(doc->display, parent, 0, 0, 1, 1, 0, 0, 0);
    /* GTK owns its native window and event registration. Reparent only its XID;
       the outer X11 child performs clipping without altering the HTML viewport. */
    doc->host = gtk_window_new(GTK_WINDOW_POPUP);
    gtk_window_set_accept_focus(GTK_WINDOW(doc->host), TRUE);
    gtk_widget_realize(doc->host);
    doc->inner = gdk_x11_window_get_xid(gtk_widget_get_window(doc->host));
    XReparentWindow(doc->display, doc->inner, doc->clip, 0, 0);
    WebKitWebContext *context = webkit_web_context_new_ephemeral();
    g_signal_connect(context, "download-started", G_CALLBACK(download), NULL);
    doc->web = WEBKIT_WEB_VIEW(webkit_web_view_new_with_context(context));
    g_object_unref(context);
    WebKitSettings *settings = webkit_web_view_get_settings(doc->web);
    g_object_set(settings, "enable-webrtc", FALSE, "enable-developer-extras", FALSE,
        "javascript-can-open-windows-automatically", FALSE,
        "javascript-can-access-clipboard", FALSE, "enable-html5-database", FALSE,
        "enable-html5-local-storage", FALSE, "allow-file-access-from-file-urls", FALSE,
        "allow-universal-access-from-file-urls", FALSE, "enable-fullscreen", FALSE,
        "media-playback-requires-user-gesture", TRUE, NULL);
    const gchar *guard = "for(const name of ['RTCPeerConnection','webkitRTCPeerConnection','RTCIceGatherer','WebTransport','Worker','SharedWorker','ServiceWorker','Notification']){try{Object.defineProperty(globalThis,name,{value:undefined,writable:false,configurable:false});}catch{}}";
    WebKitUserScript *script = webkit_user_script_new(guard, WEBKIT_USER_CONTENT_INJECT_ALL_FRAMES,
        WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START, NULL, NULL);
    webkit_user_content_manager_add_script(webkit_web_view_get_user_content_manager(doc->web), script);
    webkit_user_script_unref(script);
    g_signal_connect(doc->web, "decide-policy", G_CALLBACK(policy), doc);
    g_signal_connect(doc->web, "permission-request", G_CALLBACK(permission), NULL);
    g_signal_connect(doc->web, "create", G_CALLBACK(popup), NULL);
    g_signal_connect(doc->web, "run-file-chooser", G_CALLBACK(chooser), NULL);
    g_signal_connect(doc->web, "script-dialog", G_CALLBACK(dialog), NULL);
    g_signal_connect(doc->web, "context-menu", G_CALLBACK(context_menu), NULL);
    g_signal_connect(doc->web, "enter-fullscreen", G_CALLBACK(fullscreen), NULL);
    g_signal_connect(doc->web, "print", G_CALLBACK(printing), NULL);
    g_signal_connect(doc->web, "load-changed", G_CALLBACK(loaded), doc);
    g_signal_connect(doc->web, "load-failed", G_CALLBACK(failed), doc);
    g_signal_connect(doc->web, "web-process-terminated", G_CALLBACK(terminated), doc);
    g_signal_connect(doc->web, "scroll-event", G_CALLBACK(wheel), doc);
    gtk_container_add(GTK_CONTAINER(doc->host), GTK_WIDGET(doc->web));
    gtk_widget_show_all(doc->host);
    XUnmapWindow(doc->display, doc->clip);
    documents = g_list_prepend(documents, doc);
    doc->filter_dir = g_dir_make_tmp("grove-html-filter-XXXXXX", NULL);
    if (!doc->filter_dir) { doc->status = 2; return doc; }
    doc->store = webkit_user_content_filter_store_new(doc->filter_dir);
    doc->cancel = g_cancellable_new();
    const char *rules = "[{\"trigger\":{\"url-filter\":\".*\"},\"action\":{\"type\":\"block\"}},{\"trigger\":{\"url-filter\":\"^grove-html://document/\"},\"action\":{\"type\":\"ignore-previous-rules\"}},{\"trigger\":{\"url-filter\":\"^about:blank\"},\"action\":{\"type\":\"ignore-previous-rules\"}},{\"trigger\":{\"url-filter\":\"^data:\"},\"action\":{\"type\":\"ignore-previous-rules\"}}]";
    GBytes *source = g_bytes_new_static(rules, strlen(rules));
    doc->refs++;
    webkit_user_content_filter_store_save(doc->store, "grove-self-contained-html-v1", source,
        doc->cancel, filter_ready, doc);
    g_bytes_unref(source);
    return doc;
}
int grove_html_linux_status(void *handle) { return ((GroveLinuxHtml *)handle)->status; }
static void run_script(GroveLinuxHtml *doc, const gchar *script, GAsyncReadyCallback done, gpointer data) {
#if WEBKIT_CHECK_VERSION(2, 40, 0)
    webkit_web_view_evaluate_javascript(doc->web, script, -1, NULL, NULL, done ? doc->cancel : NULL, done, data);
#else
    webkit_web_view_run_javascript(doc->web, script, done ? doc->cancel : NULL, done, data);
#endif
}
static void measured(GObject *web, GAsyncResult *result, gpointer data) {
    GroveLinuxHtml *doc = data;
    GError *error = NULL;
#if WEBKIT_CHECK_VERSION(2, 40, 0)
    JSCValue *value = webkit_web_view_evaluate_javascript_finish(WEBKIT_WEB_VIEW(web), result, &error);
#else
    WebKitJavascriptResult *js = webkit_web_view_run_javascript_finish(WEBKIT_WEB_VIEW(web), result, &error);
    JSCValue *value = js ? g_object_ref(webkit_javascript_result_get_js_value(js)) : NULL;
    if (js) webkit_javascript_result_unref(js);
#endif
    if (!doc->disposed) {
        doc->measuring = FALSE;
        double height = value && !error && jsc_value_is_number(value) ? jsc_value_to_double(value) : 0;
        if (isfinite(height) && height > 0) doc->content_height = height;
    }
    if (value) g_object_unref(value);
    g_clear_error(&error); release(doc);
}
/* A pull-only, read-only measurement. No arbitrary document payload reaches Rust. */
double grove_html_linux_report_height(void *handle) {
    GroveLinuxHtml *doc = handle;
    if (!doc->disposed && doc->status == 1 && !doc->measuring) {
        doc->measuring = TRUE; doc->refs++;
        run_script(doc, "Math.ceil(document.body ? document.body.getBoundingClientRect().height : 0)", measured, doc);
    }
    return doc->content_height;
}
static void received_response(GObject *web, GAsyncResult *result, gpointer data) {
    GroveLinuxHtml *doc = data;
    GError *error = NULL;
#if WEBKIT_CHECK_VERSION(2, 40, 0)
    JSCValue *value = webkit_web_view_evaluate_javascript_finish(WEBKIT_WEB_VIEW(web), result, &error);
#else
    WebKitJavascriptResult *js = webkit_web_view_run_javascript_finish(WEBKIT_WEB_VIEW(web), result, &error);
    JSCValue *value = js ? g_object_ref(webkit_javascript_result_get_js_value(js)) : NULL;
    if (js) webkit_javascript_result_unref(js);
#endif
    doc->reading_response = FALSE;
    if (!doc->disposed && !error && value && jsc_value_is_string(value)) {
        gchar *response = jsc_value_to_string(value);
        if (response && strlen(response) <= 65536) doc->pending_response = response;
        else g_free(response);
    }
    if (value) g_object_unref(value);
    g_clear_error(&error);
    release(doc);
}

char *grove_html_linux_take_workflow_response(void *handle) {
    GroveLinuxHtml *doc = handle;
    // Transfer a libc-allocated copy to Rust, independently of GLib's allocator.
    char *previous = doc->pending_response ? strdup(doc->pending_response) : NULL;
    g_clear_pointer(&doc->pending_response, g_free);
    if (!doc->disposed && doc->status == 1 && !doc->reading_response) {
        doc->reading_response = TRUE;
        doc->refs++;
        run_script(doc, "globalThis.__groveTakeResponse?.() ?? null", received_response, doc);
    }
    return previous;
}
void grove_html_linux_report_theme(void *handle, const unsigned char *bytes, size_t length, bool integrated) {
    g_main_context_wakeup(NULL);
    GroveLinuxHtml *doc = handle;
    doc->integrated = integrated;
    if (doc->disposed) return;
    gchar *script = g_strndup((const gchar *)bytes, length);
    run_script(doc, script, NULL, NULL); g_free(script);
}
static void focus_document(GroveLinuxHtml *doc) {
        if (!doc->visible) return;
        unsigned long parent = doc->parent;
        Window focus; int revert;
        XGetInputFocus(doc->display, &focus, &revert);
        if (focus == None || focus == PointerRoot) return;
        Window current = focus;
        for (int depth = 0; current && depth < 32; depth++) {
            if (current == doc->clip || current == doc->inner) {
                XSetInputFocus(doc->display, parent, RevertToParent, CurrentTime); XFlush(doc->display); break;
            }
            Window root, ancestor, *children = NULL; unsigned count;
            if (!XQueryTree(doc->display, current, &root, &ancestor, &children, &count)) break;
            if (children) XFree(children);
            if (ancestor == current || current == root) break;
            current = ancestor;
        }
}
void grove_html_linux_focus(void *handle) {
    GroveLinuxHtml *doc = handle;
    if (doc->disposed || !doc->visible) return;
    gdk_x11_display_error_trap_push(gdk_display_get_default());
    gtk_widget_grab_focus(GTK_WIDGET(doc->web));
    XSetInputFocus(doc->display, doc->inner, RevertToParent, CurrentTime);
    XFlush(doc->display);
    gdk_x11_display_error_trap_pop_ignored(gdk_display_get_default());
}
void grove_html_linux_focus_host(unsigned long parent) {
    g_main_context_wakeup(NULL);
    for (GList *item = documents; item; item = item->next) {
        GroveLinuxHtml *doc = item->data;
        if (doc->parent == parent) {
            gdk_x11_display_error_trap_push(gdk_display_get_default());
            focus_document(doc);
            gdk_x11_display_error_trap_pop_ignored(gdk_display_get_default());
        }
    }
}
void grove_html_linux_hide(void *handle) {
    g_main_context_wakeup(NULL);
    GroveLinuxHtml *doc = handle;
    if (doc->disposed) return;
    gdk_x11_display_error_trap_push(gdk_display_get_default());
    focus_document(doc);
    XUnmapWindow(doc->display, doc->clip); XFlush(doc->display); doc->visible = FALSE;
    gdk_x11_display_error_trap_pop_ignored(gdk_display_get_default());
}
typedef struct { GroveLinuxHtml *doc; uint64_t generation; } Retirement;
static gboolean retire(gpointer data) {
    Retirement *retirement = data;
    if (!retirement->doc->disposed && retirement->generation == retirement->doc->generation)
        grove_html_linux_hide(retirement->doc);
    return G_SOURCE_REMOVE;
}
static void retired(gpointer data) { Retirement *r = data; release(r->doc); g_free(r); }
void grove_html_linux_retire(void *handle) {
    g_main_context_wakeup(NULL);
    GroveLinuxHtml *doc = handle;
    Retirement *retirement = g_new(Retirement, 1);
    retirement->doc = doc; retirement->generation = doc->generation; doc->refs++;
    g_idle_add_full(G_PRIORITY_DEFAULT_IDLE, retire, retirement, retired);
}
void grove_html_linux_exclude(void *handle, double x, double y, double width, double height) {
    GroveLinuxHtml *doc = handle;
    if (doc->disposed || !doc->visible) return;
    // The clip is our own child window. Use the geometry submitted by show(),
    // avoiding a synchronous XGetWindowAttributes round trip on every paint.
    GdkRectangle hole_rect = {0};
    if (width > 0 && height > 0) {
        hole_rect = (GdkRectangle){floor(x) - doc->clip_rect.x, floor(y) - doc->clip_rect.y,
            ceil(x + width) - floor(x), ceil(y + height) - floor(y)};
    }
    if (doc->exclusion_valid && gdk_rectangle_equal(&doc->exclusion, &hole_rect)) return;
    doc->exclusion = hole_rect;
    doc->exclusion_valid = TRUE;
    Region region = XCreateRegion();
    XRectangle full = {0, 0, doc->clip_rect.width, doc->clip_rect.height};
    XUnionRectWithRegion(&full, region, region);
    if (width > 0 && height > 0) {
        Region hole = XCreateRegion();
        XRectangle rectangle = {hole_rect.x, hole_rect.y, hole_rect.width, hole_rect.height};
        XUnionRectWithRegion(&rectangle, hole, hole);
        XSubtractRegion(region, hole, region);
        XDestroyRegion(hole);
    }
    XShapeCombineRegion(doc->display, doc->clip, ShapeBounding, 0, 0, region, ShapeSet);
    if (width > 0 && height > 0) {
        Region passive = XCreateRegion();
        XShapeCombineRegion(doc->display, doc->clip, ShapeInput, 0, 0, passive, ShapeSet);
        XDestroyRegion(passive);
    } else {
        XShapeCombineRegion(doc->display, doc->clip, ShapeInput, 0, 0, region, ShapeSet);
    }
    XDestroyRegion(region);
    XFlush(doc->display);
}
void grove_html_linux_show(void *handle, unsigned long parent, double x, double y,
    double width, double height, double clip_x, double clip_y, double clip_width, double clip_height, double scale) {
    GroveLinuxHtml *doc = handle;
    if (doc->disposed || doc->status != 1 || width <= 0 || height <= 0 || clip_width <= 0 || clip_height <= 0) {
        grove_html_linux_hide(doc); return;
    }
    doc->generation++;
    if (doc->parent != parent) {
        grove_html_linux_hide(doc); XReparentWindow(doc->display, doc->clip, parent, 0, 0); doc->parent = parent;
    }
    int left = (int)ceil(clip_x), top = (int)ceil(clip_y);
    int right = (int)floor(clip_x + clip_width), bottom = (int)floor(clip_y + clip_height);
    if (right <= left || bottom <= top) { grove_html_linux_hide(doc); return; }
    int gtk_scale = gtk_widget_get_scale_factor(doc->host);
    GdkRectangle clip = {left, top, right-left, bottom-top};
    int ox = (int)round(x), oy = (int)round(y);
    int vw = MAX(1, (int)ceil(width)), vh = MAX(1, (int)ceil(height));
    double zoom = scale / gtk_scale;
    // Renew the generation above even when the previous lease is retiring.
    // GPUI repaints (including hover) need not reconfigure a stationary webview.
    if (doc->visible && doc->origin_x == ox && doc->origin_y == oy &&
        doc->viewport_width == vw && doc->viewport_height == vh &&
        doc->gtk_scale == gtk_scale && doc->zoom == zoom &&
        gdk_rectangle_equal(&doc->clip_rect, &clip)) return;
    g_main_context_wakeup(NULL);
    doc->origin_x = ox; doc->origin_y = oy;
    doc->viewport_width = vw; doc->viewport_height = vh;
    doc->gtk_scale = gtk_scale; doc->zoom = zoom;
    doc->clip_rect = clip; doc->exclusion_valid = FALSE;
    webkit_web_view_set_zoom_level(doc->web, zoom);
    gtk_window_resize(GTK_WINDOW(doc->host), MAX(1, (int)ceil(width / gtk_scale)), MAX(1, (int)ceil(height / gtk_scale)));
    XMoveResizeWindow(doc->display, doc->clip, left, top, clip.width, clip.height);
    XMoveResizeWindow(doc->display, doc->inner, ox-left, oy-top, vw, vh);
    XMapWindow(doc->display, doc->inner); XMapRaised(doc->display, doc->clip); XFlush(doc->display);
    doc->visible = TRUE;
}
void grove_html_linux_hide_all(void) {
    g_main_context_wakeup(NULL);
    for (GList *item = documents; item; item = item->next) { GroveLinuxHtml *doc = item->data; if (!doc->capture) grove_html_linux_hide(doc); }
}
/* Query GLib on its owner thread, then wait only on copied poll descriptors in
 * the worker. Source additions wake GLib's own wakeup fd. Dispatch remains on
 * the foreground, including GSettings before the first WebKit document exists. */
typedef struct { GPollFD *fds; gint count; gint timeout; } GroveEventWait;
static gboolean readiness_owned;
void *grove_html_linux_prepare_wait(void) {
    GroveEventWait *wait = g_new0(GroveEventWait, 1);
    GMainContext *context = g_main_context_default();
    if (!g_main_context_acquire(context)) { wait->timeout = 1000; return wait; }
    readiness_owned = TRUE;
    gint priority = 0;
    gboolean ready = g_main_context_prepare(context, &priority);
    gint capacity = 0;
    for (;;) {
        wait->count = g_main_context_query(context, priority, &wait->timeout, wait->fds, capacity);
        if (wait->count <= capacity) break;
        capacity = wait->count;
        wait->fds = g_renew(GPollFD, wait->fds, capacity);
    }
    if (ready) wait->timeout = 0;
    return wait;
}
void grove_html_linux_finish_wait(void) {
    if (readiness_owned) g_main_context_release(g_main_context_default());
    readiness_owned = FALSE;
}
void grove_html_linux_wait_events(void *handle) {
    GroveEventWait *wait = handle;
    g_poll(wait->fds, wait->count, wait->timeout);
    g_free(wait->fds);
    g_free(wait);
}

void grove_html_linux_pump(void) {
    /* One shared GTK/GSettings dispatch, including before the first document.
       Never wait for I/O here. Yield after a short slice even if a webview
       continuously supplies expensive callbacks. */
    gint64 deadline = g_get_monotonic_time() + 4000;
    for (int budget = 0; budget < 32; budget++) {
        if (!g_main_context_iteration(NULL, FALSE) || g_get_monotonic_time() >= deadline) break;
    }
}
void grove_html_linux_destroy(void *handle) {
    g_main_context_wakeup(NULL);
    GroveLinuxHtml *doc = handle;
    grove_html_linux_hide(doc); doc->disposed = TRUE;
    documents = g_list_remove(documents, doc);
    if (doc->cancel) g_cancellable_cancel(doc->cancel);
    webkit_web_view_stop_loading(doc->web);
    g_signal_handlers_disconnect_by_data(doc->web, doc);
    gdk_x11_display_error_trap_push(gdk_display_get_default());
    gtk_widget_destroy(doc->host);
    XDestroyWindow(doc->display, doc->clip); XFlush(doc->display);
    gdk_x11_display_error_trap_pop_ignored(gdk_display_get_default());
    g_clear_object(&doc->cancel); g_clear_object(&doc->store);
    release(doc);
}

/* Isolated offscreen capture uses the exact production document policy. */
void *grove_html_linux_capture_create(const unsigned char *bytes, size_t length, unsigned width, unsigned height) {
    g_main_context_wakeup(NULL);
    GroveLinuxHtml *doc = grove_html_linux_create(bytes, length, 0);
    if (!doc) return NULL;
    doc->capture = TRUE;
    XSetWindowAttributes capture_attributes = {0}; capture_attributes.override_redirect = True;
    XChangeWindowAttributes(doc->display, doc->clip, CWOverrideRedirect, &capture_attributes);
    gtk_window_set_accept_focus(GTK_WINDOW(doc->host), FALSE);
    gtk_window_resize(GTK_WINDOW(doc->host), width, height);
    gtk_widget_set_size_request(GTK_WIDGET(doc->web), width, height);
    gtk_widget_show_all(doc->host);
    XMoveResizeWindow(doc->display, doc->clip, -30000, -30000, width, height);
    XResizeWindow(doc->display, doc->inner, width, height);
    XMapWindow(doc->display, doc->clip); XFlush(doc->display);
    return doc;
}
static cairo_status_t capture_png_write(void *closure, const unsigned char *bytes, unsigned length) {
    GByteArray *data = closure;
    if (data->len + length > 16 * 1024 * 1024) return CAIRO_STATUS_WRITE_ERROR;
    g_byte_array_append(data, bytes, length); return CAIRO_STATUS_SUCCESS;
}
static void capture_done(GObject *web, GAsyncResult *result, gpointer data) {
    GroveLinuxHtml *doc = data; GError *error = NULL;
    cairo_surface_t *surface = webkit_web_view_get_snapshot_finish(WEBKIT_WEB_VIEW(web), result, &error);
    if (!doc->disposed) {
        if (surface && !error) {
            doc->capture_png = g_byte_array_new();
            doc->capture_state = cairo_surface_write_to_png_stream(surface, capture_png_write, doc->capture_png) == CAIRO_STATUS_SUCCESS ? 2 : -1;
        } else doc->capture_state = -1;
    }
    if (surface) cairo_surface_destroy(surface);
    g_clear_error(&error); release(doc);
}
static void capture_ready(GObject *web, GAsyncResult *result, gpointer data) {
    GroveLinuxHtml *doc = data; GError *error = NULL;
#if WEBKIT_CHECK_VERSION(2, 40, 0)
    JSCValue *value = webkit_web_view_evaluate_javascript_finish(WEBKIT_WEB_VIEW(web), result, &error);
#else
    WebKitJavascriptResult *js = webkit_web_view_run_javascript_finish(WEBKIT_WEB_VIEW(web), result, &error);
    JSCValue *value = js ? webkit_javascript_result_get_js_value(js) : NULL;
#endif
    if (!doc->disposed) {
        gchar *metadata = value && !error ? jsc_value_to_string(value) : NULL;
        gboolean ready = metadata && metadata[0] == '{' && strnlen(metadata, 65537) <= 65536;
        if (ready) doc->capture_metadata = metadata; else g_free(metadata);
        doc->capture_state = 0;
        if (ready) {
            doc->capture_state = 1; doc->refs++;
            webkit_web_view_get_snapshot(doc->web, WEBKIT_SNAPSHOT_REGION_VISIBLE, WEBKIT_SNAPSHOT_OPTIONS_NONE, doc->cancel, capture_done, doc);
        }
    }
#if WEBKIT_CHECK_VERSION(2, 40, 0)
    if (value) g_object_unref(value);
#else
    if (js) webkit_javascript_result_unref(js);
#endif
    g_clear_error(&error); release(doc);
}
int grove_html_linux_capture_poll(void *handle) {
    GroveLinuxHtml *doc = handle;
    if (doc->status == 2) return -1;
    if (doc->status == 1 && doc->capture_state == 0) {
        doc->capture_state = 1; doc->refs++;
        run_script(doc, "(()=>{if(globalThis.__groveInitialViewReady===false||document.readyState!=='complete'||document.fonts.status!=='loaded'||!Array.from(document.images).every(i=>i.complete))return false;return JSON.stringify({contentHeight:Math.ceil(document.body ? document.body.getBoundingClientRect().height : 0),consoleMessages:(globalThis.__groveCaptureConsole||[]).slice(0,32).map(m=>({level:String(m.level).slice(0,32),text:String(m.text).slice(0,512)}))})})()", capture_ready, doc);
    }
    return doc->capture_state == 2 ? (int)doc->capture_png->len : (doc->capture_state < 0 ? -1 : 0);
}
void grove_html_linux_capture_copy(void *handle, unsigned char *out, size_t length) {
    GroveLinuxHtml *doc = handle;
    if (doc->capture_png && length == doc->capture_png->len) memcpy(out, doc->capture_png->data, length);
}

const char *grove_html_linux_capture_metadata(void *handle) { return ((GroveLinuxHtml *)handle)->capture_metadata; }
