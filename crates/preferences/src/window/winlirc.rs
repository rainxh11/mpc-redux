use super::*;
use crate::WinLircStatus;
use std::time::Duration;

pub(super) struct Monitor {
    status: WinLircStatus,
    // Dropping this handle cancels polling on navigation or window close.
    _poll: Task<()>,
}

impl WinLircStatus {
    fn can_reconnect(self) -> bool {
        matches!(self, Self::Disconnected | Self::Connected)
    }
}

impl Settings {
    pub(super) fn refresh_winlirc(&mut self, retry: bool, cx: &mut Context<Self>) {
        if let Some(monitor) = &mut self.winlirc
            && let Some(client) = &self.store.read(cx).winlirc
        {
            let status = (client.status)();
            if retry && status == WinLircStatus::Disconnected {
                // Show the sampled failure until the next poll. Reading again
                // here would mask every asynchronous refusal with Connecting.
                let _ = (client.reconnect)();
            }
            if status != monitor.status {
                monitor.status = status;
                cx.notify();
            }
        }
    }

    fn winlirc_page(&self, window: &Window, cx: &App) -> bool {
        self.mode == Mode::Browse
            && self.page == Page::Hotkeys
            && self.input_group == "WinLIRC"
            && !(self.menu && window.viewport_size().width < px(580.))
            && !self.searching(cx)
            && self.query.read(cx).content.trim().is_empty()
    }

    pub(super) fn watch_winlirc(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(client) = self
            .store
            .read(cx)
            .winlirc
            .as_ref()
            .filter(|_| self.winlirc_page(window, cx))
        else {
            self.winlirc = None;
            return;
        };
        if self.winlirc.is_some() {
            return;
        }
        let status = (client.status)();
        let poll = cx.spawn_in(window, async move |settings, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let result = cx.update(|window, cx| {
                    settings.update(cx, |this, cx| {
                        // Recheck before acting, even if navigation hasn't painted yet.
                        if window.is_visible() && this.winlirc_page(window, cx) {
                            this.refresh_winlirc(true, cx);
                        }
                    })
                });
                if !matches!(result, Ok(Ok(()))) {
                    break;
                }
            }
        });
        self.winlirc = Some(Monitor {
            status,
            _poll: poll,
        });
    }

    pub(super) fn winlirc_connection(&self, t: &Theme, cx: &Context<Self>) -> Option<Div> {
        let status = self.winlirc.as_ref()?.status;
        let text = match status {
            WinLircStatus::Off => "Off",
            WinLircStatus::Disconnected => "Disconnected",
            WinLircStatus::Connecting => "Connecting",
            WinLircStatus::Connected => "Connected",
        };
        let label = format!("WinLIRC · {text}");
        Some(
            row()
                .min_h(px(48.))
                .px(px(12.))
                .py(px(6.))
                .gap(px(10.))
                .child(
                    column().flex_1().min_w_0().child("Connection").child(
                        editor::support(text, t)
                            .id("winlirc-status")
                            .role(Role::Status)
                            .debug_selector(|| label.clone())
                            .aria_label(label)
                            .when(status == WinLircStatus::Connected, |d| {
                                d.text_color(rgb(t.accent))
                            }),
                    ),
                )
                .child(
                    button("winlirc-reconnect", "Reconnect to WinLIRC", t)
                        .flex_none()
                        .min_h(px(34.))
                        .px(px(10.))
                        .child("Reconnect")
                        .when(!status.can_reconnect(), |d| {
                            d.tab_stop(false)
                                .cursor_not_allowed()
                                .opacity(0.45)
                                .aria_description(format!("Unavailable while WinLIRC is {text}"))
                        })
                        .when(status.can_reconnect(), |d| {
                            d.text_color(rgb(t.accent))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    // The network can change state between paint and click.
                                    if let Some(client) = &this.store.read(cx).winlirc
                                        && (client.status)().can_reconnect()
                                    {
                                        this.error = (client.reconnect)().err();
                                    }
                                    this.refresh_winlirc(false, cx);
                                    cx.notify();
                                }))
                        }),
                ),
        )
    }
}
