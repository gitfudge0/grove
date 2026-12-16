//! Computer management rows. Keep the activation target separate from its menu.
use super::*;
use crate::views::components;
use gpui::{SharedString, WeakEntity};
use gpui_component::{
    menu::{DropdownMenu, PopupMenuItem},
    Icon,
};

use super::pairing_ui::{group, MARK_SIDE};
const ROW_INSET_Y: f32 = 14.;
const DEVICE_NAME_SIZE: f32 = 17.;

fn device_row(first: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap(rpx(SPACE_2XL))
        .when(!first, |row| row.border_t_1().border_color(c::BORDER()))
}

fn mark(glyph: &'static str) -> Div {
    div()
        .size(rpx(MARK_SIDE))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(rpx(RADIUS_CHROME))
        .border_1()
        .border_color(c::BORDER())
        .bg(c::BG_HOVER())
        .child(icon(glyph, ICON_LG, c::MAGENTA()))
}

fn identity(name: String, detail: Div) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .line_height(rpx(SPACE_20))
        .child(heading(name).truncate())
        .child(detail.text_size(rpx(TEXT_BODY)))
}

fn activate(this: &mut Machines, action: Ui, w: &mut Window, cx: &mut Context<Machines>) {
    if let Err(error) = this.action(action, w, cx) {
        this.status = error.to_string();
    }
    cx.notify();
}

pub(super) fn destination(
    glyph: &'static str,
    title: &str,
    detail: &str,
    action: Ui,
    first: bool,
    cx: &Context<Machines>,
) -> impl IntoElement + use<> {
    let id = match &action {
        Ui::Nearby(key, _) => format!("nearby-{key}"),
        _ => format!("computer-{glyph}"),
    };
    device_row(first)
        .id(SharedString::from(id.clone()))
        .debug_selector(move || id)
        .role(gpui::Role::Button)
        .aria_label(title.to_owned())
        .aria_description(detail.to_owned())
        .tab_index(0)
        .group("neutral-control")
        .cursor_pointer()
        .px(rpx(SPACE_3XL))
        .py(rpx(ROW_INSET_Y))
        .hover(|r| r.bg(c::BG_HOVER()).text_color(c::FG()))
        .focus_visible(|r| r.bg(c::BG_HOVER()).text_color(c::FG()))
        .child(mark(glyph))
        .child(identity(title.into(), note(detail)))
        .child(icon("chev-right", ICON_LG, c::FG_DIM()))
        .on_click(cx.listener(move |this, _, w, cx| activate(this, action.clone(), w, cx)))
}

fn menu_action(item: PopupMenuItem, owner: WeakEntity<Machines>, action: Ui) -> PopupMenuItem {
    item.on_click(move |_, w, cx| {
        let _ = owner.update(cx, |this, cx| activate(this, action.clone(), w, cx));
    })
}

fn recovery_label(diagnostic: Option<&str>, elapsed: Option<u64>) -> String {
    let hint = match diagnostic.unwrap_or_default() {
        error if error.contains("SSH failed") => "Check SSH access",
        error if error.contains("reach Grove relay") => "Check internet access",
        error if error.contains("available connection capacity") => "Waiting for a free connection",
        error if error.contains("Action not sent") => "Action not sent",
        error if error.contains("Checking the last action") => "Checking the last action",
        "" => "",
        _ => "Check that Grove is open and sharing",
    };
    let mut label = match elapsed {
        Some(seconds) if seconds >= 3600 => {
            format!("Reconnecting · Offline for {}h", seconds / 3600)
        }
        Some(seconds) if seconds >= 60 => format!("Reconnecting · Offline for {}m", seconds / 60),
        _ => "Reconnecting".to_owned(),
    };
    if !hint.is_empty() {
        label.push_str(" · ");
        label.push_str(hint);
    }
    label
}

fn menu(
    key: &str,
    name: &str,
    grant: Option<Access>,
    w: &Window,
    cx: &Context<Machines>,
) -> impl IntoElement {
    let owner = cx.weak_entity();
    let key = key.to_owned();
    let (glyph, label, action) = if grant.is_some() {
        ("close", "Revoke access", Ui::Revoke(key.clone()))
    } else {
        ("trash", "Forget computer", Ui::Forget(key.clone()))
    };
    components::dense_action_with_colors(
        SharedString::from(format!("machine-manage-{glyph}-{key}")),
        format!("Manage {name}"),
        gpui::transparent_black(),
        c::FG_DIM(),
        c::BG_HOVER(),
        w,
        cx,
    )
    .icon_only()
    .icon(Icon::default().path("icons/more.svg"))
    .dropdown_menu_with_anchor(gpui::Anchor::BottomRight, move |menu, w, cx| {
        let mut menu = components::dropdown_menu(menu, w);
        if let Some(selected) = grant {
            let (owner, key) = (owner.clone(), key.clone());
            menu = menu.submenu_with_icon(
                Some(Icon::default().path("icons/shield.svg")),
                "Change access",
                w,
                cx,
                move |menu, w, _| {
                    let mut menu =
                        components::dropdown_menu(menu, w).check_side(gpui_component::Side::Right);
                    for (access, glyph) in [
                        (Access::View, "eye"),
                        (Access::Agents, "message-circle"),
                        (Access::Development, "terminal"),
                    ] {
                        let item = PopupMenuItem::new(access_name(access))
                            .icon(Icon::default().path(format!("icons/{glyph}.svg")));
                        menu = menu.item(if access == selected {
                            // Reapplying a grant invalidates the running connection.
                            item.checked(true).disabled(true)
                        } else {
                            menu_action(item, owner.clone(), Ui::Change(key.clone(), access))
                        });
                    }
                    menu
                },
            );
        }
        if grant.is_none() {
            menu = menu.item(menu_action(
                PopupMenuItem::new("Rename computer").icon(Icon::default().path("icons/edit.svg")),
                owner.clone(),
                Ui::Rename(key.clone()),
            ));
            let panel = fleet::fleet(cx).and_then(|f| f.read(cx).clients.get(&key).cloned());
            if let Some(panel) = panel {
                let client = panel.read(cx);
                if client.phase == LinkPhase::Denied {
                    menu = menu.item(menu_action(
                        PopupMenuItem::new("Pair again")
                            .icon(Icon::default().path("icons/connect.svg")),
                        owner.clone(),
                        Ui::Page(Page::Connect),
                    ));
                } else if client.online {
                    let panel = panel.downgrade();
                    menu = menu.item(
                        PopupMenuItem::new("Test connection")
                            .icon(Icon::default().path("icons/refresh.svg"))
                            .on_click(move |_, _, cx| {
                                let _ = panel.update(cx, |client, cx| {
                                    if !client.online || client.checking {
                                        return;
                                    }
                                    let Some(worker) = &client.worker else { return };
                                    let (tx, rx) = futures::channel::oneshot::channel();
                                    if worker
                                        .try_send((
                                            client.connection,
                                            crate::remote::client::Job::Check(tx),
                                        ))
                                        .is_err()
                                    {
                                        client.check_result = Some("Busy · Try again");
                                        cx.notify();
                                        return;
                                    }
                                    client.checking = true;
                                    let connection = client.connection;
                                    cx.notify();
                                    cx.spawn(async move |this, cx| {
                                        let ok = rx.await.is_ok();
                                        let _ = this.update(cx, |client, cx| {
                                            if client.connection == connection && client.online {
                                                client.checking = false;
                                                client.check_result = Some(if ok {
                                                    "Connection verified"
                                                } else {
                                                    "Check interrupted"
                                                });
                                                cx.notify();
                                            }
                                        });
                                    })
                                    .detach();
                                });
                            }),
                    );
                } else if client.monitor.is_some() {
                    let panel = panel.downgrade();
                    menu = menu.item(
                        PopupMenuItem::new("Reconnect now")
                            .icon(Icon::default().path("icons/refresh.svg"))
                            .on_click(move |_, w, cx| {
                                let _ = panel.update(cx, |client, cx| {
                                    if !client.online && client.monitor.is_some() {
                                        activate(client, Ui::Retry, w, cx);
                                    }
                                });
                            }),
                    );
                    let owner = owner.clone();
                    menu = menu.item(
                        PopupMenuItem::new("Search nearby")
                            .icon(Icon::default().path("icons/wifi.svg"))
                            .on_click(move |_, w, cx| {
                                let _ = owner.update(cx, |this, cx| {
                                    if this.page == Page::Hub {
                                        activate(this, Ui::Page(Page::Connect), w, cx);
                                        activate(this, Ui::Alternatives, w, cx);
                                    }
                                });
                            }),
                    );
                }
            }
        }
        let owner = owner.clone();
        let action = action.clone();
        let confirm = if grant.is_some() {
            "Confirm revocation"
        } else {
            "Confirm removal"
        };
        menu.submenu_with_icon(
            Some(
                Icon::default()
                    .path(format!("icons/{glyph}.svg"))
                    .text_color(c::RED()),
            ),
            label,
            w,
            cx,
            move |menu, w, _| {
                components::dropdown_menu(menu, w).item(menu_action(
                    PopupMenuItem::element(move |_, _| {
                        div()
                            .id(confirm)
                            .aria_label(confirm)
                            .text_color(c::RED())
                            .child(confirm)
                    })
                    .icon(
                        Icon::default()
                            .path(format!("icons/{glyph}.svg"))
                            .text_color(c::RED()),
                    ),
                    owner.clone(),
                    action.clone(),
                ))
            },
        )
    })
}

pub(super) fn hub(this: &Machines, w: &Window, cx: &Context<Machines>) -> Div {
    let service = this.service.read(cx);
    let host = &service.host;
    let share = if service.pending_request().is_some() || service.server.request.is_some() {
        "A computer is waiting for approval."
    } else if host.listener.is_some() || service.server.enabled {
        "Sharing is on. Manage who has access."
    } else {
        "Show a code and approve access here."
    };
    let mut page = div()
        .flex()
        .flex_col()
        .gap(rpx(SPACE_2XL))
        .child(
            div()
                .flex()
                .items_center()
                .gap(rpx(SPACE_XL))
                .mb(rpx(SPACE_LG))
                .child(icon("monitor", ICON_LG, c::MAGENTA()))
                .child(
                    div()
                        .min_w_0()
                        .line_height(rpx(SPACE_20))
                        .child(
                            heading(computer_name())
                                .text_size(rpx(DEVICE_NAME_SIZE))
                                .truncate(),
                        )
                        .child(note("This computer")),
                ),
        )
        .child(
            group()
                .child(destination(
                    "share",
                    "Share this computer",
                    share,
                    Ui::Page(Page::Share),
                    true,
                    cx,
                ))
                .child(destination(
                    "connect",
                    "Connect to a computer",
                    "Enter a code from your other computer.",
                    Ui::Page(Page::Connect),
                    false,
                    cx,
                )),
        );
    if host.book.hosts.is_empty() {
        return page;
    }
    page = page.child(heading("My computers").mt(rpx(SPACE_LG)));
    let fleet = if this.managed { None } else { fleet::fleet(cx) };
    let mut saved = group();
    for (index, key) in host.book.hosts.keys().enumerate() {
        let client = fleet
            .as_ref()
            .and_then(|f| f.read(cx).clients.get(key))
            .map(|panel| panel.read(cx));
        let (state, label) = match client {
            Some(m) if m.online => (
                StatusKind::Success,
                format!(
                    "{} · {} · {}",
                    if m.checking {
                        "Checking…"
                    } else {
                        m.check_result.unwrap_or("Connected")
                    },
                    route_name(&m.route),
                    access_name(m.access)
                ),
            ),
            Some(m) if m.phase == LinkPhase::Denied => {
                (StatusKind::NeedsInput, "Access removed · Pair again".into())
            }
            Some(m) if m.phase == LinkPhase::Recovering => {
                let elapsed = fleet
                    .as_ref()
                    .and_then(|f| f.read(cx).offline_since.get(key))
                    .map(|at| at.elapsed().as_secs());
                (
                    StatusKind::Disconnected,
                    recovery_label(m.diagnostic.as_deref(), elapsed),
                )
            }
            Some(m) => (StatusKind::Working, format!("{}…", m.connection_label())),
            None => (StatusKind::Idle, "Saved".into()),
        };
        let name = host
            .book
            .label(key)
            .cloned()
            .unwrap_or_else(|| format!("Computer {}", key.chars().take(6).collect::<String>()));
        let action = if client.is_some_and(|m| m.phase == LinkPhase::Denied) {
            Ui::Page(Page::Connect)
        } else {
            Ui::Open(key.clone())
        };
        saved =
            saved.child(
                device_row(index == 0)
                    .pr(rpx(SPACE_3XL))
                    .child(
                        device_row(true)
                            .id(SharedString::from(format!("machine-laptop:{key}")))
                            .when(index == 0, |row| row.rounded_tl(rpx(RADIUS_PREFERENCE)))
                            .when(index + 1 == host.book.hosts.len(), |row| {
                                row.rounded_bl(rpx(RADIUS_PREFERENCE))
                            })
                            .role(gpui::Role::Button)
                            .aria_label(name.clone())
                            .aria_description(label.clone())
                            .tab_index(0)
                            .flex_1()
                            .min_w_0()
                            .pl(rpx(SPACE_3XL))
                            .py(rpx(ROW_INSET_Y))
                            .group("neutral-control")
                            .cursor_pointer()
                            .hover(|r| r.bg(c::BG_HOVER()).text_color(c::FG()))
                            .focus_visible(|r| r.bg(c::BG_HOVER()).text_color(c::FG()))
                            .child(mark("laptop"))
                            .child(identity(
                                name.clone(),
                                status::label(format!("computer-{key}"), state, label, ICON_SM, cx),
                            ))
                            .on_click(cx.listener(move |this, _, w, cx| {
                                activate(this, action.clone(), w, cx)
                            })),
                    )
                    .child(menu(key, &name, None, w, cx)),
            );
    }
    page.child(saved)
}

pub(super) fn authorized(this: &Machines, w: &Window, cx: &Context<Machines>) -> Div {
    let book = &this.service.read(cx).host.book;
    let ws = &cx
        .global::<crate::settings::SettingsState>()
        .store
        .workspaces;
    let mut rows = group();
    for (index, (key, grant)) in book.grants.iter().enumerate() {
        let name = book
            .names
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.chars().take(8).collect::<String>());
        rows = rows.child(
            device_row(index == 0)
                .px(rpx(SPACE_3XL))
                .py(rpx(ROW_INSET_Y))
                .child(mark("laptop"))
                .child(identity(
                    name.clone(),
                    note(format!(
                        "{} · {}",
                        ws.name(grant.workspace),
                        access_name(grant.access)
                    )),
                ))
                .child(menu(key, &name, Some(grant.access), w, cx)),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap(rpx(SPACE_2XL))
        .border_t_1()
        .border_color(c::BORDER())
        .pt(rpx(SPACE_2XL))
        .child(heading("Authorized computers"))
        .child(rows)
}

#[cfg(test)]
mod tests {
    use super::recovery_label;

    #[test]
    fn recovery_labels_omit_raw_errors_and_distinguish_transport_failures() {
        let message = "SSH failed. private-host-name · retrying in 3s";
        assert_eq!(
            recovery_label(Some(message), Some(61)),
            "Reconnecting · Offline for 1m · Check SSH access"
        );
        assert_eq!(
            recovery_label(Some("Cannot reach Grove relay"), None),
            "Reconnecting · Check internet access"
        );
        assert_eq!(
            recovery_label(Some("private-host-name"), Some(3600)),
            "Reconnecting · Offline for 1h · Check that Grove is open and sharing"
        );
        assert_eq!(recovery_label(None, None), "Reconnecting");
    }
}
