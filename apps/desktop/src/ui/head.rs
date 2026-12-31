//! The bar above the chat or the page that is open.
use super::*;

impl Axio {
    /// The button for files has a mark.
    pub(super) fn unsaved(&self) -> bool {
        let mut files = self.project().buffers.values();
        files.any(project::Buffer::dirty)
    }

    /// The button for the terminal has a mark while its panel is hidden.
    pub(super) fn shell_runs(&self) -> bool {
        let work = self.work();
        !work.panel && work.terminals.running()
    }

    pub(super) fn head(&self, height: gpui::Pixels, cx: &mut Context<Self>) -> Div {
        row()
            .flex_shrink_0()
            .h(height)
            .border_b_1()
            .border_color(BORDER_SUBTLE)
            .px(px(11.))
            .gap(px(4.))
            .when(!self.layout.sidebar, |h| {
                let show = Command::Sidebar;
                h.pl(px(82.)).child(leaves_keyboard(named_button(
                    "reopen",
                    "",
                    "Show sidebar",
                    Icon::Sidebar,
                    show,
                    cx,
                )))
            })
    }

    pub(super) fn page_head(
        &self,
        open: &page::Open,
        height: gpui::Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let title = open.page.title();
        // No layer goes over this, for the button that shows the sidebar still
        // works. The list has the only button that closes something.
        let covered = self.picker.is_some();
        let head = self.head(height, cx).child(
            drag().pl(px(6.)).child(
                div()
                    .id("page-title")
                    .role(Role::Heading)
                    .aria_level(1)
                    .aria_label(title)
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(covered, |s| s.text_color(dimmed(TEXT_PRIMARY)))
                    .child(title),
            ),
        );
        if covered {
            return head
                .rounded_t(px(11.))
                .bg(dimmed(SURFACE_PANEL))
                .border_color(dimmed(BORDER_SUBTLE));
        }
        head.child(match &open.page {
            Page::Activity => button(
                "page-search",
                "Search…",
                Icon::Search,
                Command::Activity(crate::activity::Command::Filter(
                    crate::activity::Filter::All,
                )),
                cx,
            )
            .aria_label("Search and filter activity")
            .into_any_element(),
            Page::Settings(state) => state.search_box(window, cx).into_any_element(),
        })
        .child(named_button(
            "page-close",
            "",
            format!("Close {title}"),
            Icon::Close,
            Command::Close,
            cx,
        ))
    }
}
